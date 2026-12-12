I read the brief and both codebases. (Note: `verity_brief.txt` is not on disk; I followed the brief pasted in the task.) Findings, most important first.

---

**1. Warp Accept does not bind the destination map — security — high — high**
- Original: `OP_MAP`/`AC_CONFIRM` reads the client's map and rejects any mismatch with the warp the server chose: `if (player->session_id != warp_token) return false; if (player->warp_map != warp_map) return false;` (`Packets.cpp:2990-2995`).
- reoserv: `warp_accept` checks only the session id (`handlers/warp.rs:42-48`), then sets `character.map_id = warp_session.map_id` (79-80) but enters **`registry::get_map(accept.map_id)`** (118-126). A client that has any valid warp token can therefore accept into any registered map id, bypassing the warp's real destination/level, and character.map_id disagrees with the map actually entered.
- Suggested: compare `accept.map_id` with `warp_session.map_id` (both `WarpTake`/`WarpAccept`), and use the session's coords/map only.

**2. Walk speed/anti-cheat weakened — inaccurate — high — high**
- Original: steps arriving < 350 ms are queued (`Packets.cpp:411-438`), drained 300 ms apart (`Players.cpp:69-101`); `Walk_Execute` requires a client tick delta ≥ 44 hundredths (440 ms) and rejects a drift > 800 from the learned clock, and a too-fast step returns false → the socket is closed (`Packets.cpp:10045-10072`, `357-361`).
- reoserv: `if timestamp_diff(packet.walk_action.timestamp, self.timestamp) < 36 { return; }` — 360 ms (`handlers/walk.rs:25-29`); no action queue, no clock-drift/sync-base checks, no disconnect.
- Suggested: use 44, add the action queue/drain, and the drift bands (or at least reject rather than ignore).

**3. Closed/locked doors are walkable and can be bypassed — missing validation — high — high**
- Original: a door tile is a blocking special tile until opened (`Mapcontrol.cpp:986-992` sets code-8 doors blocked; `GetTileBlock` returns 1 for closed `TileSpec_Door`/`PassableDoor`, `596-627`), and movement is applied only when `tile_kind == 0` (`Packets.cpp:10159-10162`).
- reoserv: `is_tile_walkable` has no door case (`utils/is_tile_walkable.rs:6-33`; eolib `Reserved8` is walkable), and `walk` writes the coords/grid **before** checking the door (`walk.rs:52,69-78`). Stepping on a closed door leaves the player standing on it without any packet, and the next step can leave on the far side without the key.
- Suggested: make door tiles unwalkable unless `door.open`, and validate before `set_character_coords`.

**4. Ghosting/collision is wrong — inaccurate/improvement — high — high**
- Original: a normal step (`AC_SET`) never enters a living-NPC tile (`Packets.cpp:10123-10133`) or a player tile (10135-10142); ghost steps use `AC_HIT` only, with `ghost_walk_tokens` (2 per ~13 s, 157-162) and a 7 s per-target cooldown, never onto arena tiles (10143-10158).
- reoserv: `(!self.is_tile_occupied(&coords) || ghost_ticks == 0)` lets a walker enter any occupied tile (players **and** NPCs) once their own `ghost_ticks` reaches 0 (5 s idle; `walk.rs:35-37,49`, `timed_ghost.rs`), with no arena check; the action is ignored so `AC_HIT`/`AC_CAST` are just walks.
- Suggested: block occupied tiles for normal walks and implement ghosting as the token/cooldown action.

**5. Any admin can walk through walls — inaccurate — medium — high**
- Original: blocked tiles are enterable only with `AC_CAST` and `admin_level >= GameMaster` (`Packets.cpp:10033-10036`, `10161`); a `AC_SET` walk is still blocked, and warps are never bypassed.
- reoserv: `let is_tile_walkable = i32::from(admin_level) >= 1 || (...)` skips all tile checks for every admin level (`walk.rs:35-36`).
- Suggested: don't bypass walkability for normal steps; gate an explicit GM action instead.

**6. Chair stand-up is broadcast on the wrong family — inaccurate — medium — high**
- Original: leaving a chair sends self `AC_CLOSE` and nearby `AC_DELETE` on `OP_SIT` = eolib **Chair** (8) (`Packets.cpp:9075-9076`).
- reoserv: self is `Close/Chair` but the nearby packet is `PacketAction::Remove, PacketFamily::Sit` with a `ChairCloseServerPacket` (`map/character/stand.rs:55-68`) — i.e. the floor-sit family (41). Other clients don't run the chair-close handler, so the avatar stays seated for them.
- Suggested: send `PacketFamily::Chair` + `Remove` to nearby.

**7. Sitting does not stop walking or turning — inaccurate/improvement — medium — high**
- Original: any walk while `on_chair || sitting` is refused with a refresh (`Packets.cpp:10096-10101`); `Face_Execute` ignores turns while seated (8958-8959) and faces/sits are rate-limited like steps (2318-2340, 2475-2497).
- reoserv: `walk` and `map.face` never look at `sit_state` (`walk.rs`, `face.rs:9-19`), so a client can walk/rotate while seated (sit state persists) and spam turns with no 350 ms gate.
- Suggested: reject walk/face while seated and add the action delay to face/sit/chair.

**8. Same-tile turns are not implemented — inaccurate — medium-low — high**
- Original: when the client's target equals the server position, the player only turns and the direction is broadcast (unless seated) (`Packets.cpp:10078-10091`).
- reoserv: the client-provided coords are ignored for movement; `get_next_coords` is always used (`walk.rs:34`), so a same-tile packet becomes a step attempt, and when the step is blocked the direction is never stored/broadcast (bump-to-turn is lost).
- Suggested: add the `coords == character.coords` turn path (store direction, broadcast) before the step logic.

**9. Respawn rules differ — missing/inaccurate — medium — high**
- Original: level ≤ 3 always respawns at `StartMap/StartX/Y` (`Packets.cpp:8287-8292`); the inn alternate spawn applies only when `alternate_spawn_level > 0 && <= level` (`Innvalues.cpp:113-121`).
- reoserv: `get_spawn_map`/`get_spawn_coords` use `inn.alternate_spawn_enabled && self.level > 0` and have no level-3 start-map rule (`character/get_spawn_map.rs:9-12`); `die` also detours through map 0 (`player/player/die.rs:26-49`).
- Suggested: add the ≤3 start-map override and honour the level threshold.

**10. Hidden players are removed from visibility/occupancy, but not from listings — inaccurate — medium-low — high**
- Original: refresh/range include hidden players with the invisible flag (`Packets.cpp:7387-7393`, `7540-7543`); only `hide_online` removes them from the online lists and `Players Accept` (`7696-7697`, `2369-2373`).
- reoserv: hidden is filtered out of refresh/range/nearby (`request_refresh.rs:35-36`, `request_players.rs:29`, `request_players_and_npcs.rs:35`, `get_nearby_info.rs:33`) and out of occupancy (`is_tile_occupied.rs:13`), yet online lists and `find_player` do not filter it (`request_player_name_list.rs:20-24`, `world/find_player.rs:15-27`).
- Suggested: keep the avatar in lists with `invisible`, and add a separate online-hide flag.

**11. View rings are off by one — inaccurate — medium-low — high**
- Original: Refresh uses `Server_InViewRange` 12/15 (`Packets.cpp:7391,7448,7479`); a step announces new players in `Server_InViewRing` 11–12/14–15 and items in `Server_InItemViewRing` 12–13 (`7341,7350,7361`, `10806-10873`).
- reoserv: refresh uses `in_client_range` 11/14 (`request_refresh.rs:36`) and walk compares `in_client_range(new) && !in_client_range(old)` (`walk.rs:103-122`), so a player/item at exactly the outer tile (12, or 15 lower-right) is never announced until it moves closer.
- Suggested: port the three original range predicates and use them for refresh and step replies.

**12. Door open details — inaccurate — low — high**
- Original: missing key replies `AC_CLOSE OP_DOOR` with the key id (`Packets.cpp:2522-2523`); requires `Server_InViewRange(coord→player)` 12/15 (2508); re-opening resets the 2-tick close timer (`Mapcontrol.cpp:236-247`, `Doorcontrol.cpp:42-55`); audience is `Server_BroadcastNearTile` (forward, 2518/2527).
- reoserv: silently returns with no key (`map/character/open_door.rs:23-40`), uses `in_client_range(character,coords)` 11/14 with the expanded quadrant reversed (23), ignores opens of an already-open door (23-25), closes after 3 s (`Config.toml:238`), and broadcasts with `send_packet_near` (reverse semantics vs `NearTile`, `Packets.cpp:8125-8135`).
- Suggested: add the locked reply, use the correct view/audience predicate, reset the timer, close in 2 ticks.

**13. Smaller walk/visibility gaps — inaccurate/missing — low — medium**
- Emotes: original only allows 1–10 or 14 (`Packets.cpp:2404`); reoserv forwards 11/12/13/15 and also drops hidden players' emotes (`map/character/emote.rs:15,19`).
- Empty replies: original suppresses empty `Range`/`NpcRange` replies (`Packets.cpp:2263-2265`, `2311-2314`); reoserv always sends.
- Quest hook: original fires `QuestCondition_EnterCoord` after every step (`Packets.cpp:10210`); reoserv never evaluates `EnterCoord` from walking (only displays it, `view_quest_progress.rs:116`).

---

**Checked and matching:** walk uses server coords/refresh on desync and spike damage tiles (`walk.rs:90-151` vs `Packets.cpp:10094-10211`); warp-tile level check (`walk.rs:65` vs `10120`); door key item test (Key type + spec, `open_door.rs:28-37` vs `Players.cpp:437-446`); warp session-id validation on Take (`get_file.rs:39-54`); chair adjacency/facing rules (`sit_chair.rs:46-101` vs `8951-9054`); floor sit/stand packet actions (`sit.rs`, `stand.rs:26-45` vs `2421-2473`); door/emote/refresh action ids; `Server_BroadcastNearby` range matches `in_range(other, subject)` (`send_packet_near_player.rs:53` vs `Packets.cpp:8209-8225`); map bounds are correct because eolib's `file.width` is the un-incremented EMF byte (`Mapcontrol.cpp:879`).
