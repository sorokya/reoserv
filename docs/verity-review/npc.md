# reoserv vs EO Verity — NPCs, world tick, map timers/effects

1. **NPC attack hit‑chance and damage use the wrong formula — inaccurate — high — high**
   - Original: hit chance is `Combat_CalcArmorPen(npc->accuracy, player->evasion, 0.9)` (a 10–90% scale), and damage is `random(max-min+2) + (min_damage*0.01) * Combat_CalcArmorPen(avg_dmg, armor, 0.8)` (min 1). `.verity/src/game/Npccontrol.cpp:407-424`, e.g. `int accuracy = GUI->game_control->Combat_CalcArmorPen(npc->accuracy, player->evasion, 0.9);` and `scaled_damage = 0.01L * scaled_damage; ... random(npc->max_damage - npc->min_damage + 2)`.
   - reoserv: uses the EOServ player formula `hit_rate = clamp(accuracy/(evade*2), .5, .8)` and `damage = critical?1.5:1 * max(1, damage<armor*2 ? damage*(damage/(armor*2))² : damage)` with `damage = rand(min..max)`. `src/map/map/events/act_npcs.rs:578-620`, `config/Formulas.ron:14-15`. Also no NPC element‑weakness/resistance step (original `Npccontrol.cpp:426-449`).
   - Suggested: reimplement the original NPC hit/armor‑penetration/damage math, and apply `npc.element_weakness` vs the player's resistances.

2. **Player HP/TP recovery bonus is reversed (standing regenerates faster than sitting) — inaccurate — high — high**
   - Original: `if (player->sitting) regen = max_hp/5; else regen = max_hp/10;` (sitting = 20%, standing/chair = 10%). `.verity/src/game/Players.cpp:1377-1410`.
   - reoserv: `let divisor = match character.sit_state { SitState::Stand => 5, _ => 10 };`, i.e. standing = max/5 (20%), seated = max/10 (10%). `src/map/map/events/recover_players.rs:11-31`.
   - Suggested: stand should use 10 and floor‑sitting 5 (chairs match the original's non‑sitting 10).

3. **NPC drop roll is not the original single cumulative roll — inaccurate — high — high**
   - Original: one `random(64000)` roll, then walk the drops adding `rate` to a running `sum` and drop the first where `sum >= roll`; max one item, file order. `.verity/src/game/Npcvalues.cpp:256-287`, `int roll = random(64000); ... sum += drop->rate; if (sum >= roll) {...}`.
   - reoserv: sorts drops ascending by rate and rolls independently per drop (`rand_range(0..64000); if roll <= drop.rate { return }`), so probabilities are per‑item and rarest‑first. `src/map/map/utils/attack_npc_replies.rs:601-636`. The `rand_range(min..max)` also excludes `max_amount` (original `random(range+1)` is inclusive), `attack_npc_replies.rs:620`.
   - Suggested: implement the single `random(64000)` cumulative selection in file order, and make the amount range inclusive.

4. **Drop‑protection defaults differ from the original — inaccurate — medium — high**
   - Original: NPC drops are protected 61 s, player drops 6 s. `.verity/src/game/Packets.cpp:9361-9370` (`AddGroundItem(..., attacker->account_ident, 61)`) and `Packets.cpp:2817-2819` (`..., player->account_ident, 6)`).
   - reoserv: defaults `drop_protect_npc = 30`, `drop_protect_player = 5` (`src/settings.rs:392-397`, `config/Config.toml:150-153`), applied at `src/map/map/utils/attack_npc_replies.rs:628` and `src/map/map/character/drop_item.rs:82-88`. Owner is `player_id`, not the account id (`get_item.rs:24`).
   - Suggested: default to 61/6 seconds (and consider storing account identity so alts on one account match the original).

5. **Ground‑item cap/despawn and drop placement rules differ — inaccurate/missing — medium — medium**
   - Original: maps keep up to ~1000 items and only purge in 0–15000/…/45000–60000 index quarters when the ground index wraps; a drop is refused over 999 items, if another player's protected item lies on the tile, or if the player already has >9 items there. `.verity/src/game/Mapcontrol.cpp:1374-1405`, `1473-1504`; `Packets.cpp:2802-2810`.
   - reoserv: every second `timed_cleanup` deletes the oldest items above `map.max_items` (default 250). `src/map/map/events/timed_cleanup.rs:5-16`, `src/settings.rs:912`; `add_item.rs:8-38` has no per‑tile/1000 check.
   - Suggested: raise the cap to the original's ~1000 and restrict trimming to index‑wrap purges; add the 10‑per‑tile/protected‑tile checks to `drop_item`.

6. **Aggro/chase range and target selection differ — inaccurate/missing — medium — medium**
   - Original: acquire a new target within 11 tiles, keep chasing to 16; when the target is in a party, a closer party member is substituted; at most two NPCs chase one player. `.verity/src/game/Npccontrol.cpp:245-258`, `176-213`; `Packets.cpp:9353-9357`.
   - reoserv: a single `chase_distance` (default 10) is used both to acquire and keep, with `// TODO: Party stuff` and no 2‑NPC limit. `src/map/map/events/act_npcs.rs:161-202`, `config/Config.toml:271-275`.
   - Suggested: use 11/16 acquire/keep radii, add party‑member substitution, and cap chasers at two.

7. **NPC HP regen interval is too short — inaccurate — low/medium — medium**
   - Original: heals `max_hp/10+1` every 451st 312.5 ms NPC step (~141 s). `.verity/src/game/Npccontrol.cpp:118-124`, `315-316`.
   - reoserv: `npc_recover_rate = 840` ticks × 125 ms = 105 s. `src/map/map/events/recover_npcs.rs:4-12`, `src/world/world/tick.rs:69`, `src/settings.rs:401`.
   - Suggested: raise `npc_recover_rate` to ~1125 ticks to match (~141 s); the amount itself (`max/10+1`) matches.

8. **Chest respawn timer unit/tick differs — inaccurate — medium — low/medium**
   - Original: chest tick every 5000 timer firings (≈78 s real at 15.625 ms), each empty slot's countdown decremented by one, so `spawn_time` counts those ticks. `.verity/src/game/MainForm.cpp:238-239`, `Chestcontrol.cpp:40-52`; `Mapcontrol.cpp:697-758`.
   - reoserv: `chest_spawn_rate = 480` ticks (60 s) and `spawn_time` is treated as real minutes (`now - last_taken >= Duration::minutes(spawn_time)`). `src/world/world/tick.rs:61-63`, `src/map/map/events/spawn_items.rs:29-49`, `src/map/map/utils/create_chests.rs:41-47`.
   - Suggested: treat `spawn_time` in the original's chest‑tick units (or convert), so refill happens ~23% earlier than the original.

9. **Spawn type 7 is frozen and type 6 gets random spawn offset — inaccurate — low — medium**
   - Original: `spawn_type >= 7 => act_ticks = 48` (still acts, ~30 s real), and any `act_ticks >= 24` (types 6/7) stands at its spawn point with `direction = base_spawn_time % 4`. `.verity/src/game/Npc.cpp:12-28`; `Npccontrol.cpp:88-94`.
   - reoserv: `7 => 0` in the speed table, so type‑7 NPCs never move (`src/map/map/events/act_npcs.rs:421-431`), and only type 7 is excluded from the ±2 spawn offset (`spawn_npcs.rs:107-130`).
   - Suggested: give type 7 a slow non‑zero-arrival rate and exclude type 6 from the offset too.

10. **NPC attack "behind" bonus and target choice differ — inaccurate — low/medium — medium**
    - Original: +50% only when `npc->facing == player->direction` (directly behind), and an aggroed NPC attacks its chosen chase target. `.verity/src/game/Npccontrol.cpp:450-452`, `270-280`.
    - reoserv: `(character.direction - npc.direction).abs() != 2` (back *or* side), and an aggressive NPC picks a random adjacent player even if chasing someone else. `src/map/map/events/act_npcs.rs:584-585`, `204-241`.
    - Suggested: restrict the critical to same‑direction, and attack the current chase target.

11. **Invalid spawn type > 7 panics the map actor — improvement — medium — medium**
    - Original: `if (spawn_type >= 7) act_ticks = 48` handles all high values. `.verity/src/game/Npc.cpp:12-14`.
    - reoserv: `_ => unreachable!("Invalid act rate ...")` in the act‑rate match (`src/map/map/events/act_npcs.rs:421-431`), reachable from a malformed EMF spawn type.
    - Suggested: treat `>= 7` as the slowest rate instead of panicking.

Also low: NPC talk line selection uses `rand_range(0..len-1)` (last line never chosen) and roll `<= rate` (one extra percent) — `act_npcs.rs:40-44` vs `Npcvalues.cpp:244-249`.

### Checked and matching
- NPC HP regen amount `max_hp/10 + 1` — `recover_npcs.rs:7` vs `Npccontrol.cpp:102-103`.
- Spawn‑type speeds 0–6 map to the original's real intervals at 125 ms tick — `act_npcs.rs:421-431` vs `Npc.cpp:12-28`.
- NPC that dies respawns after `spawn_time` seconds and child waits for boss — `spawn_npcs.rs:96-105` vs `Npccontrol.cpp:60-75`.
- Boss death kills children and sends the NPC JUNK packet — `attack_npc_replies.rs:484-506` vs `Mapcontrol.cpp:378-397`.
- Sitting/chair players are always hit by NPCs — `act_npcs.rs:591` (formula `target_sitting`) vs `Npccontrol.cpp:410-411`.
- NPC attack packet fields (result 1/2, facing, player id, damage, hp%) — `act_npcs.rs:385-392` vs `Npccontrol.cpp:476-485`.
- Spike damage default 20% of max HP and drain 10% — `spike_damage.rs:22`, `timed_drain.rs:48-51` vs `Effectcontrol.cpp:59-60`, `104`.
- Quake strength ranges 0–2 / 0–2 / 4–6 / 6–8 — `config/Config.toml:230-235` vs `Effectcontrol.cpp:166-168`.
- NPC talk file rates and per‑NPC lines implemented — `act_npcs.rs:28-52` vs `Npcvalues.cpp:231-254`.
- Empty‑map NPC freeze approximates the original's post‑player idle window — `act_npcs.rs:461-465` vs `Npccontrol.cpp:135-142`.
- Drop protection is ownership‑ and time‑based (only units/defaults differ) — `get_item.rs:24-26` vs `Mapcontrol.cpp:1509-1542`.
