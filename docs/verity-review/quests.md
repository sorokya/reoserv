## Review: quests & skill masters — reoserv vs. EO Verity (original)

**1. Skill learning never checks the level requirement — inaccurate — impact high — confidence high**
- Original: `if (player->level < skill.level_requirement) return true;` (`.verity/src/game/Packets.cpp:5566`).
- reoserv: `learn_skill` checks gold/stats/prerequisites/class only (`src/map/map/skill_master/learn_skill.rs:61-76`); `level_requirement` is loaded (`src/utils/load_skill_master_file.rs:116`) but never compared.
- Suggested change: reject when `character.level < skill.level_requirement` before removing gold.

**2. Reset works while equipment is worn — missing — impact high — confidence high**
- Original: refuses a reset if *any* slot is equipped and sends `SkillMasterReply_RemoveItems` (`.verity/src/game/Packets.cpp:5609-5621`: `if (player->boots_graphic_id || ... player->bracer2_graphic_id) { ... RemoveItems ... }`).
- reoserv: `reset_character` validates only that the NPC is a trainer, then calls `character.reset()` (`src/map/map/skill_master/reset_character.rs:27-31`). No equipment inspection anywhere in the handler path.
- Suggested change: if any equipment slot is non-zero, send `StatSkill_Reply` with `SkillMasterReply::RemoveItems` and return.

**3. Re-learning an owned spell costs gold — inaccurate— impact medium — confidence high**
- Original: `if (this->players->Player_HasSpellId(player, learn_spell_id)) return true;` before removing gold (`.verity/src/game/Packets.cpp:5557-5558`).
- reoserv: no `has_spell` check; it removes `skill.price` then calls idempotent `add_spell` (`src/map/map/skill_master/learn_skill.rs:95-96`), so a repeated request silently burns the price.
- Suggested change: return early when `character.has_spell(spell_id)`.

**4. Learned spells start at level 1 instead of 0 — inaccurate — impact medium — confidence high**
- Original: `PlayerSkill spell(spell_id); spell.level = 0;` (`Players.cpp:898-899`).
- reoserv: `self.spells.push(Spell { id: spell_id, level: 1 })` (`src/character.rs:265-270`), used by both skill masters and item/book learning (`use_item.rs:203`).
- Suggested change: push learned spells with `level: 0`.

**5. Party members who did not land the kill get quest kill progress — inaccurate — impact medium — confidence high**
- Original: after a kill it fires triggers only for the attacker (`Player_FireQuestTriggers(attacker, QuestCondition_KilledNpcs, (*npc)->id)`, `Packets.cpp:9407/9419`; PvP `attacker`, `:9238`).
- reoserv: `for gain in &exp_gains { character.killed_npc(npc_id); }` (`src/map/map/utils/attack_npc_replies.rs:545-549`); `exp_gains` contains every party member on the map (`:206-246`).
- Suggested change: call `killed_npc` only on `killer_player_id` (and, for spells, the caster).

**6. KilledPlayers quests can never progress — missing — impact medium — confidence high**
- Original: PvP kill fires `Player_FireQuestTriggers(attacker, QuestCondition_KilledPlayers, 1)` (`.verity/src/game/Packets.cpp:9235-9238`), advanced at `:6909-6921` using `args[0]` as the goal.
- reoserv: `player_kills` is only loaded/saved (`src/character.rs:123`, `update.rs:303`); no increment exists (grep `KilledPlayers|player_kills` finds only `view_quest_progress.rs:101-112`, which also reads the goal from `args[1]`, unlike the original's `args[0]`).
- Suggested change: increment `player_kills` on player death and evaluate/go to the `KilledPlayers` rule; read the goal from `args[0]`.

**7. NPC kill counters are permanent instead of per-state — inaccurate — impact medium — confidence high**
- Original: `for (int i = 0; i < QUEST_COUNTER_SLOTS; i++) tracker->counters[i] = 0;` whenever a state is entered (`Packets.cpp:6955-6956`).
- reoserv: `npc_kills` is a per-quest map that is only appended to (`src/character.rs:129-140`) and never cleared on state change/`do_quest_actions` (`:536-627`).
- Suggested change: clear `npc_kills` (and `player_kills`) when a quest changes state, matching the original's counter reset.

**8. `RemoveExp` quest action is ignored — missing — impact medium — confidence high**
- Original: `RemoveExp` subtracts experience and replies (`Packets.cpp:32` registration; `:7089-7095`).
- reoserv: `quest_action` handles `GiveExp` but has no `RemoveExp` arm; it falls into `_ => {}` (`src/player/player/quest_action.rs:118-168`).
- Suggested change: add `"RemoveExp"` handling (subtract, send the game-bar/experience reply).

**9. Skill points can push a spell past 100 — inaccurate — impact medium — confidence high**
- Original: `if (spell_level < 0 || spell_level > 99) return true;` and `Player_LevelUpSpell` caps at 100 (`Packets.cpp:5751-5755`, `Players.cpp:911`).
- reoserv: `level_skill` increments unconditionally once the spell exists (`src/map/map/character/level_skill.rs:18-24`), so points are consumed past level 100.
- Suggested change: require `skill.level < 100` before spending a point.

**10. Class requirement uses exact equality, not the class parent chain — inaccurate — impact medium — confidence medium**
- Original: `ClassMatches` walks `parent_type` (`Classvalues.cpp:120-131`) and is called at `Packets.cpp:5560`.
- reoserv: `character.class != skill.class_requirement` (`learn_skill.rs:76`), although class parent data is loaded (`src/utils/load_class_file.rs:38`).
- Suggested change: walk the class parent chain before replying `WrongClass`. (Also note the original's reply carries `player->class_id`, `Packets.cpp:5563`, while reoserv sends the required id.)

**11. INT/WIS requirements are swapped in the original — inaccurate — impact low/medium — confidence high**
- Original: `if (player->adj_intelligence < skill.wis_requirement) ... if (player->adj_wisdom < skill.int_requirement)` (`Packets.cpp:5570-5573`).
- reoserv: checks INT against `int_requirement`, WIS against `wis_requirement` (`learn_skill.rs:63-64`), i.e. the "correct" pairing.
- Suggested change: if bug-for-bug compatibility is wanted, swap the two comparisons (or document the deliberate fix).

**12. Skill-master open lacks the view-range check — improvement/missing validation — impact medium — confidence high**
- Original: resolves the NPC coords and requires `Server_InViewRange` before opening (`Packets.cpp:5682-5690`).
- reoserv: `open_skill_master` only checks that an NPC with that index exists and is a trainer; no distance test (`src/map/map/skill_master/open_skill_master.rs:14-38`).
- Suggested change: reject unless the character is within client range of the NPC (as `talk_to_quest_npc.rs:43` already does for quests).

**13. `PlaySound` is sent as a music packet — inaccurate — impact low — confidence medium**
- Original: `PlaySound` uses `Client_SendEncoded(player, AC_SET, OP_SOUND, ...)` (`Packets.cpp:7069-7071`, family 40), distinct from `PlayMusic` (`OP_MUSIC`).
- reoserv: both arms send `PacketFamily::Music`/`MusicPlayerServerPacket` (`quest_action.rs:73-100`); no `PacketFamily::Sound` use exists in `src`.
- Suggested change: emit the Sound family for `PlaySound`.

**14. Quest NPC chat has no per-map cooldown — inaccurate — impact low — confidence high**
- Original: broadcasts the AddNpcChat line only when `TryTakeQuestCooldown` succeeds (10 ticks; `Packets.cpp:5486-5496`, `Mapcontrol.cpp:320-328`).
- reoserv: every talk sends all `AddNpcChat` messages via `send_packet_near` (`src/map/map/quest/talk_to_quest_npc.rs:190-202`). No cooldown equivalent found in `src`.
- Suggested change: rate-limit the `Quest_Report` broadcast per map/NPC (e.g. 10 ticks).

**15. No limit on concurrent quests — missing — impact low — confidence high**
- Original: starts a quest only when `player->quest_trackers.size() < 10` (`Packets.cpp:5466-5472`).
- reoserv: `talk_to_quest_npc` saves/starts progress with no cap (`talk_to_quest_npc.rs:47-73,150`).
- Suggested change: refuse to start a new quest when 10 trackers are active.

**16. `LeaveMap` can fire on login/map entry — inaccurate — impact low — confidence medium**
- Original: fires `LeaveMap` at warp with the *old* map (`Packets.cpp:8379`, `:10256`).
- reoserv: `entered_map` treats `LeaveMap` as "rule map != current map" on every entry, including the first after login (`src/character.rs:466-472`, called from `map/map/character/enter.rs:45`).
- Suggested change: evaluate `LeaveMap` at warp time with the previous map id.

### Checked and matching
- Skill-master open lists skills/level/class/cost/prerequisites/stats correctly (`open_skill_master.rs` vs `Learnvalues.cpp:155-191`).
- Learn removes gold and verifies stat/skill prerequisites (except the level, known-spell and swap issues above).
- Forget removes a known spell and replies Remove; Reset clears spells and uses 3·level stat / 4·level skill points (matching config defaults).
- Stat allocation validates a point and stat id, replies with the full stat block.
- Quest `Use` validates NPC type, view range and starts/saves a tracker; dialog entries and AddNpcChat report match the original's `GetActionData/GetActionData2`.
- Quest `Accept` validates session, resolves TalkedToNpc/InputNpc and applies actions.
- Quest list Progress/History packets and icons match the original's two list pages.
- `GotItems`/`LostItems`, `EnterMap`/`EnterCoord`, `Always` and item add/remove/equip hooks fire on the expected events.
- Kill triggers fire for both melee and spell kills (though with party/level-up differences noted above).
