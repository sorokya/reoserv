## Findings

1. **Combat hit/damage/armour formula replaced with EOSERV's** — inaccurate — impact high — confidence high
   - Original: hit chance is `Combat_CalcHitRate(accuracy, evade, 0.9)`, an integer 20–80% (`Gamecontrol.cpp:60-90`), then damage is `Combat_CalcArmorPen((min+max)/2, armor, 0.8)` percent of min damage plus `random(max-min+2)` (`Packets.cpp:9301-9317`). Player damage uses the same armour-penetration model (`Packets.cpp:9166-9179`).
   - reoserv: uses ratio-based `hit_rate` clamped to 0.5–0.8 and an armour formula `damage * (damage / (armor*2))^2` (`config/Formulas.ron:14-15`), applied in `src/character.rs:191-211` and `src/map/npc.rs:84-104`. Accurate formula `src/character.rs:174-216`.
   - Suggested change: implement `Combat_CalcHitRate`/`Combat_CalcArmorPen` semantics (percent rolls, min/max spread) instead of the EOSERV formulas.

2. **HP/TP/SP maxima use different formula and no persisted base growth** — inaccurate — impact high — confidence high
   - Original: `max_hp = base_hp + ((level+10)/10) * adj_constitution * 1.25`; TP adds `1.25*int + 0.75*wis`; SP adds `2 * ((con+1)/3)` (`Player.cpp:171-198`). `base_hp`, `base_tp`, `base_sp` grow on every level-up by `2+random(2)+level/10`, `2+random(2)`, `1+level/20` (`Players.cpp:1456-1477`).
   - reoserv: `10+2.5*level+2.5*con`, `10+2.5*level+2.5*int+1.5*wis`, `20+2*level` (`config/Formulas.ron:10-12`, `src/character/calculate_stats.rs:108-130`). `add_experience` only adds stat/skill points and recalculates (`src/character.rs:325-334`); there are no `base_hp/base_tp/base_sp` counters.
   - Suggested change: add persisted base HP/TP/SP and replicate `CalculateHP_TP_SP` including level-up increments.

3. **Elemental damage/resistance is entirely missing** — missing — impact high — confidence high
   - Original: weapon/spell element is multiplied by attacker resistance and target weakness/resistance for both NPCs and PvP (`Packets.cpp:9183-9205`, `9318-9346`, `9778-9805`), with `Combat_CalcElementMult` (`Gamecontrol.cpp:93-117`).
   - reoserv: no element use in attack or cast code (`src/map/map/character/attack.rs:189-205`, `cast_spell.rs:409-426`); grepping `element` under `src/map` finds nothing. Elements are only loaded (`src/utils/load_item_file.rs:74`).
   - Suggested change: apply element multipliers after base damage and add equipment/weapon resistances to `calculate_stats`.

4. **Damage spells on players bypass PK-map, self, party and range checks** — inaccurate — impact high — confidence high
   - Original: player-targeted offensive magic requires `MAP_TYPE_PK`, rejects self, rejects party members, and requires the target in view range (`Packets.cpp:9632-9641`), as does NPC targeting (`9730-9735`).
   - reoserv: `cast_damage_player` only checks the target exists, is not hidden and has no captcha (`src/map/map/character/cast_spell.rs:483-524`); no map type, party or range checks. `cast_damage_npc` likewise has no range check (`353-435`).
   - Suggested change: gate player-damage spells on `MapType::Pk`, exclude self/party, and validate `in_client_range` for player/NPC targets.

5. **Critical/backstab is awarded from the side, not only the back** — inaccurate — impact med — confidence high
   - Original: extra 50% only when `npc->facing == attacker->direction` (directly behind) or NPC at full HP (`Packets.cpp:9348`); PvP similarly `target->direction == attacker->direction` (`9207`).
   - reoserv: `critical = npc.hp == npc.max_hp || attacking_back_or_side`, where `abs(npc.dir - attacker.dir) != 2` also includes perpendicular/side attacks (`src/map/map/character/attack.rs:194-197`, `369-372`).
   - Suggested change: use exact direction equality for back attacks; side attacks should not be critical.

6. **Ranged weapon rules differ (range, arrows, instruments)** — inaccurate — impact med — confidence high
   - Original: any weapon with graphic bow/crossbow/harp/guitar/gun/scavbow gets reach 6, except harp/guitar which get reach 0; bows additionally require arrow subtype in the shield slot (`Packets.cpp:9135-9146`, `Weaponmap.h:16-24`).
   - reoserv: range/arrow behaviour comes only from four configured item IDs (`config/Config.toml:216-221`); unconfigured bows melee at range 1 and need no arrows, while the gun reaches 10 instead of 6 (`src/map/map/character/attack.rs:411-463`). Instruments can attack adjacent targets.
   - Suggested change: classify by weapon graphic and apply the original 6/0 reach, with the subtype-1→subtype-2 arrow rule for all bows.

7. **Spell cast-time validation window is much longer** — inaccurate — impact med — confidence high
   - Original: expected completion is `30 * cast_time + request_tick - 1`, and the target tick must be at least that (`Packets.cpp:9520-9522`, `9571-9573`).
   - reoserv: requires `diff >= (cast_time - 1) * 47 + 35` (`src/player/player/handlers/spell.rs:151`), i.e. ~35 ticks for cast time 1 and ~82 for cast time 2 vs the original's ~29 and ~59.
   - Suggested change: use the original 30-hundredths-per-cast-unit threshold.

8. **No "not enough TP" reply is sent** — missing — impact med — confidence high
   - Original: when TP is below the spell cost, the server replies `AC_RESULT, OP_MAGIC` with spell id, HP and TP (`Packets.cpp:9581-9587`, also `9927-9933`, `9985-9991`).
   - reoserv: all spell paths silently return (`src/map/map/character/cast_spell.rs:80-82`, `135-137`, `261-263`, `365-367`, `502-504`).
   - Suggested change: send the result packet with current HP/TP before returning.

9. **Group heal does not require a group-target spell** — inaccurate — impact med — confidence high
   - Original: `group_target_type = GetTargetType(...)`; rejects unless `== 3`, and requires `hp_heal >= 1` (`Packets.cpp:9913-9938`).
   - reoserv: any friendly heal sent as `TargetGroup` heals every party member on the map (`src/map/map/character/cast_spell.rs:129-152`); only the heal type/restrict is checked, not `target_type == GROUP`.
   - Suggested change: reject group heal unless the spell's `target_type` is group and heal > 0.

10. **Attack/cast while sitting or on a chair is allowed** — inaccurate — impact med — confidence high
    - Original: melee and every spell action return early when `sitting || on_chair` (`Packets.cpp:9096-9097`, `9532-9533`, `9907-9908`, `9965-9966`).
    - reoserv: `can_attack` checks only weight and weapon/arrows (`src/map/map/character/attack.rs:411-444`); spell handlers have no sit-state check.
    - Suggested change: reject attack/spell actions when `sit_state != Stand`.

11. **Party experience sharing formula/rounding differs** — inaccurate — impact low — confidence high
    - Original: bonus only when `exp > 3 && members > 2`: `exp += exp/members`, then integer `exp /= members`, minimum 1 (`Packets.cpp:8904-8909`).
    - reoserv: `floor(exp * ((1+members)/members))` or `floor(exp/2)` (`config/Formulas.ron:16`, `src/map/map/utils/attack_npc_replies.rs:213-234`); can award 0 for low-exp kills and differs at integer rounding boundaries.
    - Suggested change: use the original integer sequence and the minimum-1 clamp.

12. **Spell levels can exceed 100** — improvement — impact low — confidence high
    - Original: rejects a skill-point spend when the spell is already level 100 (`Packets.cpp:5749-5755`).
    - reoserv: only checks `skill_points == 0` and increments without a cap (`src/map/map/character/level_skill.rs:14-24`).
    - Suggested change: refuse to level a spell at 100.

13. **Level ≤3 characters do not respawn at the start map** — inaccurate — impact low — confidence high
    - Original: after choosing the inn/rescue spot, `if (player->level <= 3)` overrides to start map/coords (`Packets.cpp:8287-8292`).
    - reoserv: `get_spawn_map` uses only the inn's alternate-spawn rule and rescue fallback (`src/character/get_spawn_map.rs:6-17`); no level-3 start override exists.
    - Suggested change: apply the start-map override when the respawning character's level is ≤3.

14. **On PK maps players are lower priority than NPCs** — inaccurate — impact low — confidence high
    - Original: the PK pass scans all reachable tiles for a player first and returns before the NPC loop (`Packets.cpp:9148-9246`).
    - reoserv: iterates each tile and checks NPCs before players (`src/map/map/character/attack.rs:116-146`), so a nearer NPC can absorb an attack even with a player in range.
    - Suggested change: on PK maps resolve player targets across the whole reach before falling back to NPCs.

## Checked and matching
- Required EXP: `level*1.1` cubed ×100 (`Gamecontrol.cpp:22`) equals reoserv's `level^3 * 133.1` (`src/main.rs:630-638`) — apart from `<=` vs `>` at exact equality (`Players.cpp:1448`, `character.rs:327`).
- Level-up stat/skill points: +3 and +4 (`Players.cpp:1460-1461`; `Config.toml:167-168`).
- Class stat-group contributions (str/agi/con divisors) match (`Packets.cpp:8431-8462`; `Formulas.ron:17-53`).
- `max_weight = adj_strength + 70`, capped 250 (`Player.cpp:189-191`; `Formulas.ron:13`, `character.rs:220`).
- Heals cap at max HP and SP/TP use the spell's ESF costs (`Packets.cpp:9606-9610`; `cast_spell.rs:86`).
- Weapon/shield arrow subtype requirement exists for configured bows (`Packets.cpp:9144-9146`; `attack.rs:423-441`).
- Party gains require at least two members on the same map and only share with those present (`Packets.cpp:8891-8903`; `attack_npc_replies.rs:206-211`).
- Death causes respawn with no EXP loss (`Packets.cpp:8272-8294`; `src/player/player/die.rs:8-50`).
- Overweight melee prevention exists (`Packets.cpp:9090`; `attack.rs:411-414`), though thresholds differ (`+2` allowance, spells not checked).
