# Performance & actor-decoupling refactor plan

Status: phases 0–5 done (guild get_character left for later) on `perf/actor-refactor` · Context: EO Verity re-check of master 6ab1cf7
(the branch base): issues 1–3 fixed upstream; open are 4 (shutdown hang), 5 (nearby-list
overflow) and 6 (ping-timeout stall from 3,000 to 4,000 players, chat p99 8.2 s at 2,000).

## What the 6ab1cf7 re-check changed

- **Issue 6 is CPU-bound, not only wait-bound.** Server CPU was 192 % of a 200 % cap at 3,000
  players; a 4-CPU load generator didn't help. The 2,525 "player_tick took 20.9 s" slow spans
  are the ping-timeout *closes* themselves (the span covers ping → close → map.leave → save →
  drop_player), i.e. a symptom. So CPU efficiency (new Phase 3) now comes before the remaining
  decoupling work.
- **Issue 4's hang is a deadlock on master:** `World::shutdown` waits on every player's
  `SendAwait` through the player actor, while a closing player sits in `Player::close` awaiting
  `world.drop_player`, which the shutting-down world never handles. Already broken on this
  branch (close packets go straight to the writer queue); Phase 5 removes the remaining wait.
- **Issue 5** is the nearby-list overflow fixed in Phase 0 (68,360 failed packets on 6ab1cf7).

## The problem in one paragraph

Every actor (world, map, player, db) runs one command at a time, and many handlers
`.await` a reply from *another* actor inside that loop, with no timeout. Cost becomes
proportional to player count and a single busy actor stalls everything waiting on it:

```
world ──await──▶ player ──await──▶ map ──await──▶ db (1 connection, blocking sqlite)
  ▲                                                  │
  └──────────── tick / save / shutdown queue up ◀────┘
```

Measured dependencies today:

| Direction | Count | Examples |
|---|---|---|
| world → player (await reply) | ~20 | `broadcast_global_message` (2 awaits × every player), admin/announce broadcasts, `request_player_list`, `get_character_by_name`, party/guild ops |
| player → map (`map.get_character`) | 19 | `handlers/talk.rs`, `handlers/guild.rs`, `admin_interact.rs`, and `Player::GetCharacter` itself forwarding to the map |
| player → world (`world.get_map`, etc.) | ~40 | `get_map` ×14, `get_character_by_name` ×4, `drop_player` in `close()` |
| map → player | 5 | trade (`is_trade_accepted`), boards |
| map → db (inside actor) | per character | `Map::save` saves characters one by one |
| world → map (inside actor) | per map | `World::save_async`, `shutdown` |

## Guiding rules (the target architecture)

1. **An actor never awaits another actor's reply inside its command loop.** It sends
   fire-and-forget messages. If an answer is needed, the *answer* is a message back
   (`respond_to` is a handle to send a command to, not a oneshot that is awaited).
2. **Each fact has one owner, and the actors that need it get updates pushed to them.**
   Whoever reads a fact often keeps a copy that is updated by events, instead of
   asking the owner each time.
3. **Slow I/O (DB, socket writes, disk) never runs on an actor's loop.** Actors hand off
   snapshots to dedicated workers.
4. **Request/response (`oneshot`) is allowed only from non-actor code** (spawned tasks,
   login flow, admin tools), and always with a timeout.
5. **Mailboxes have a backpressure policy.** Ticks are coalesced, and a client that
   reads too slowly gets disconnected. It must not grow memory without limit.

Ownership after the refactor:

| Data | Owner | Copies kept by |
|---|---|---|
| `Character` while in game | Map | none (map answers on behalf of character) |
| Directory entry (name, admin level, state, map id, guild, level/class/title, party flag) | World | read-only snapshot for players via `ArcSwap` if needed |
| Map handle registry | World (writes on load/reload) | everyone, via `ArcSwap<HashMap<i32, MapHandle>>` |
| Socket write side | Per-player writer task | n/a |
| Connection / session state | Player | world directory (pushed on change) |

---

## Phase 0: Measure and add guardrails (small, do first)

- [x] Add mailbox-latency metrics: stamp `Instant` on enqueue for world/map/db commands,
      log/emit histogram on dequeue; warn when a single `handle_command` takes > 50 ms
      (log the command variant). This gives the before/after numbers for every later phase.
- [x] Coalesce ticks: replace the blind `tick_world.tick()` loop in `main.rs` with an
      `AtomicBool tick_pending` (only enqueue if the previous tick was consumed) and
      `MissedTickBehavior::Skip`. Stops the ~160-tick burst after a stall that
      triggers mass ping timeouts (Issue 6 amplifier).
- [x] Wrap every `oneshot` `rx.await` in the `*_handle.rs` helpers with `tokio::time::timeout`
      (e.g. 2 s) as a stopgap so one stuck actor cannot hang a caller forever (Issue 4).
      Done as 5 s, and only on pure reads: requests that transfer state (`enter`,
      `leave`, `add_player`, `drop_player`, saves) must not time out, or the reply
      carrying the data is dropped while the target still performs the operation.
- [x] Cap `get_nearby_info` / `enter` character lists at the protocol's one-byte limit
      (nearest-first), plus the same for items/npcs (Issue 5, independent of the rest).

## Phase 1: Get I/O off the actor loops

### 1a. Saves: snapshot then write in the background
- [x] `Map::save` becomes synchronous: build `Vec<Character>` clones + `MapSaveData`,
      hand them to a save worker, return immediately. The map actor stalls for
      microseconds rather than N DB round-trips.
- [x] `World::save` sends `Save` to every map without awaiting. A single
      "save in progress" flag prevents overlapping saves.
- [x] The save worker writes characters in batched transactions (e.g. 100 per transaction)
      and logs total duration. Keep a "save and wait" path only for shutdown.

### 1b. DB layer
- [x] SQLite: run `rusqlite` on a dedicated OS thread (or `spawn_blocking`) instead of a
      tokio worker; prepared-statement cache.
- [x] MySQL: replace the single `Connection` with `mysql_async::Pool` and let the DB
      handle dispatch concurrently (the actor becomes a thin dispatcher, or is removed
      in favour of a cloneable pool handle).
- [x] Separate priority: logins/character loads must not queue behind a 3,000-character
      bulk save (separate pool slots or a separate save connection).

### 1c. Socket reads and writes
- [x] Fix `PacketBus::read`: it does one `try_read` and accepts short reads (zero-padded
      buffer), returns `None` on `WouldBlock` after the length header was consumed, and
      `recv()` is not cancel-safe while it sits in `run_player`'s `tokio::select!`: a command
      arriving between the length read and the body read drops the future and desyncs the
      stream. Move reading into a dedicated reader task per connection (owned read half,
      `read_exact`, decrypt + rate-limit there) that forwards whole packets over a channel.
- [x] Fix `PacketBus::send_buf`: `try_write` drops packets on `WouldBlock` and corrupts
      framing on partial writes, and `Command::Send` ignores the error.
- [x] Split each connection: reader stays in the player actor, writer is its own task
      fed by a **bounded** `mpsc<Bytes>` (encryption/sequence done before enqueue).
      Writer uses `write_all`. If the queue is full → close as "slow consumer".
- [x] `PlayerHandle::send/send_buf` push straight to the writer queue (no hop through
      the player command loop). Broadcasts then cost one channel push per recipient.

## Phase 2: World stops querying players (the core fix)

- [x] Introduce `PlayerDirectory` in `World`: `HashMap<i32, PlayerEntry>` plus
      `name → id` index. `PlayerEntry` holds everything world-level features read:
      account id, name, admin level, `ClientState`, map id, guild tag, level, class,
      title, icon inputs, writer handle.
- [x] Push updates into it: player state transitions (`SetState` event), map enter/leave
      (map → world `CharacterMoved { map_id }`), level up / title / admin level / guild
      changes (emitted by the map, which owns the character).
- [x] Rewrite to read only the directory (become sync, no `.await`):
  - `broadcast_global_message`, `broadcast_admin_message`, `broadcast_announcement`
  - `send_private_message`, `send_admin_message`, `report_player`
  - `request_player_list`, `request_player_name_list`
  - `get_character_by_name` (returns entry, not a cloned `Character`)
  - party: `create_party`, `join_party`, `accept_party_request`, `get_member_list`
  - `disband_guild`
- [x] Features that need the *full* character (admin `request_player_info`,
      `request_player_inventory`, `set_character_property`): world forwards the
      request to the owning map with the requester's id, and the map sends the reply
      packet to the requester directly. Nobody awaits.

## Phase 3: CPU efficiency (Issue 6)

- [x] Tracing overhead: removed `.cargo/config.toml` (`tokio_unstable`), the `console`
      feature, `console-subscriber` and tokio's `tracing` feature. `SlowSpanLayer` now has a
      per-layer filter that admits only spans up to `DEBUG` whose target starts with
      `reoserv`; tokio's spans/events and `trace!`/`debug!` callsites are therefore never
      dispatched to it, and `trace!` stays statically disabled at `RUST_LOG=info`.
- [x] Move framing + encryption from the sender into each connection's writer task. Since
      Phase 1c a broadcast on a crowded map makes the *map actor* copy and encrypt the packet
      once per recipient, serially; on master that ran in each recipient's player actor.
      Safe because nothing is sent before the init reply and eolib never encrypts init
      packets, so the writer can read the current encryption multiple at write time.
- [x] Spatial grid per map for range queries (walk/attack/emote broadcasts, nearby info):
      O(nearby) instead of O(characters on map). The benchmark packs walkers around each
      map's centre, which is the worst case for the current full scans.
- [x] Serialize each broadcast packet once and share the `Bytes`: senders now enqueue the
      shared payload; TCP writers also coalesce queued packets into one write (≤ 64 KiB).
      WebSocket keeps one packet per message.

## Phase 4: Remaining actor waits

Most player→map `map.get_character` calls (talk, guild, admin) and the map's trade checks
already run in spawned tasks, so they don't block an actor; they just push a full
`Character` clone through the map. What still blocks:

- [x] Map registry: replace every `world.get_map(...).await` (warp, death, login, character
      select, admin commands, boards, trade, divorce) with a global
      `ArcSwap<HashMap<i32, MapHandle>>` updated by `load_maps`/`reload_map`.
- [x] `Player::GetCharacter` awaits `map.get_character` inside the player actor: answer from a
      spawned task, and reply with an error instead of dropping `respond_to`.
- [x] Chat/admin handlers (`talk.rs`, `admin_interact.rs`) send the speaker's `player_id`
      to the world, which reads name/admin level from the directory, instead of cloning the
      whole `Character` through the map per message.
- [ ] Later / lower priority: guild handlers' `map.get_character` (rare, already spawned).

## Phase 5: Shutdown and accept path (Issue 4)

- [x] Player ids: `World::get_next_player_id` recurses from a fixed seed doing a linear scan
      per step (O(N²), recursion thousands deep) inside the world actor for every accepted
      connection. Replace with a shared O(1) `PlayerIdAllocator`; make `add_player`
      fire-and-forget.
- [x] `Player::close`: `world.drop_player` becomes fire-and-forget.
- [x] `World::shutdown`: save + flush, enqueue the close packet to every player, close
      them, then wait for writer tasks to drain with a 5 s deadline, so Message_Close
      actually reaches clients. Target: < 5 s with 3,000 online.

## Phase 6: Further headroom (only if benchmarks still need it)

- [ ] Optionally split NPC AI ticking from command handling for very busy maps.
- [ ] Optionally count any client packet as liveness for ping timeouts (protocol behaviour
      change; only with the maintainer's agreement).

## Enforcement

- [ ] CI grep check (or clippy-style lint script): forbid `get_character().await`,
      `get_state().await`, `get_player_id().await`, `map.get_character(` and
      `save_async().await` under `src/world/world/`, `src/map/map/`, and
      `src/player/player/handlers/`. Shrink the allowlist phase by phase.
- [ ] Remove the oneshot getters from `PlayerHandle` once unused.

## Order, risk and expected payoff

| Phase | Effort | Risk | Fixes |
|---|---|---|---|
| 0 | S | Low | Issue 5; reduces Issue 6 burst and Issue 4 hang (stopgaps) |
| 1 | M | Medium (DB layer) | Issue 6 root cause (save stall), silent packet loss |
| 2 | M–L | Medium (many features touched, mechanical) | Chat p99, world stalls |
| 3 | S–M | Low–Medium | Issue 6 (CPU saturation at 3,000+), walk p99 |
| 4 | M | Medium | Remaining cross-actor stalls (warps, logins) |
| 5 | S | Low | Issue 4 properly, accept-path stalls |
| 6 | M | Medium | Headroom beyond 4,000 |

All phases land on `perf/actor-refactor` and are benchmarked together with EO Verity at the end (same protocol as the 6ab1cf7 re-check).

## Success criteria (2,000–3,000 players, 4 CPU)

- Chat reply p99 < 250 ms; no world `handle_command` > 50 ms.
- No mailbox-latency spike > 1 s during a periodic save; zero ping-timeout disconnects
  attributable to server stalls.
- Zero nearby-list overflow / packet framing failures.
- Graceful shutdown with players online completes in < 5 s, all saves landed.
