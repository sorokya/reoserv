# reoserv vs EO Verity: what to bring over

EO Verity (`../eo-verity`, 1.3.2) is the original Endless Online 0.0.28 server, recovered by reverse
engineering and ported to modern compilers. It is treated here as the source of truth for server behaviour.

Eight reviewers each compared one area of Verity's game code against reoserv: movement, combat, NPCs and
ticks, chat and admin, login and protocol, items, social systems, quests and skills. Each finding cites
both codebases; the raw reports are in [`verity-review/`](verity-review/). Findings marked **✓** were
re-checked by hand against both trees; the rest are the reviewers' cited claims, not yet re-checked.

Verity keeps the original's bugs on purpose (its `docs/QUIRKS.md`). "The original did it" is therefore not
always a reason to copy it, and the findings are sorted by what to do with them.

## Tier 1: bugs and exploits — fix regardless of fidelity

| # | Problem | Where in reoserv | Original |
|---|---|---|---|
| 1 ✓ | **Warp accept trusts the client's map id.** The session id is checked, but the player enters `registry::get_map(accept.map_id)` while `character.map_id` is set to the session's map: any valid warp token lets a client enter any map (bypassing level/door warps), and the two ids disagree. | `src/player/player/handlers/warp.rs` | rejects `warp_map != player->warp_map` (`Packets.cpp:2990-2995`) |
| 2 ✓ | **Character creation ignores the character limit.** Only Character Request checks `max_characters`; Create neither re-checks nor consumes the session id, so repeated Creates exceed the limit. Request also replies `Full` where it should reply `FullRequest`. | `handlers/character.rs` | re-checks in Create, replies `Full`; Request replies `FullRequest` (`Packets.cpp:1573-1615`) |
| 3 ✓ | **Closed doors.** `walk` moves the player onto a door warp tile, then returns without warping if the door is closed: the player stands in the doorway. | `map/map/character/walk.rs` | a closed door blocks the step (`Mapcontrol.cpp:596-627`) |
| 4 ✓ | **Normal walks pass through players and NPCs** once the walker's own ghost timer has run out (and every admin level ignores all walls). | `walk.rs` | a normal step never enters an NPC or player tile; walking through players is a separate action limited to once per 7 s, never onto arena tiles; only GM+ with the admin walk ignores walls (`Packets.cpp:10033-10162`) |
| 5 ✓ | **Party EXP is over-awarded.** With 3+ members on the map, each member gets `exp × (1+n)/n` (133% each for 3, 125% for 4). | `config/Formulas.ron` `party_exp_share`, `attack_npc_replies.rs` | each gets `(exp + exp/n) / n`, minimum 1 (`Packets.cpp:8904-8909`) |
| 6 ✓ | **HP/TP regen is reversed**: a fifth of the maximum while standing, a tenth while seated. | `map/map/events/recover_players.rs` | a fifth only when sitting on the floor; a tenth otherwise, chairs included (`Players.cpp:1377-1410`) |
| 7 ✓ | **Map actor panics** on an NPC spawn type above 7. | `act_npcs.rs` (`unreachable!`) | `spawn_type >= 7` is the slowest rate (`Npc.cpp:12-14`) |
| 8 ✓ | **Guild Take panics** (`guild_tag.as_ref().unwrap()`) when a guildless player sends it. | `handlers/guild.rs:530,539` | ignored without a guild (`Packets.cpp:4919`) |
| 9 ✓ | **Skill masters skip the level requirement**; the loaded `level_requirement` is never compared. | `skill_master/learn_skill.rs` | `if (player->level < skill.level_requirement)` (`Packets.cpp:5566`) |
| 10 | Learning a spell the player already knows still takes the gold. | `learn_skill.rs` | refused first (`Packets.cpp:5557`) |
| 11 ✓ | **Stat/skill reset works with gear equipped.** | `skill_master/reset_character.rs` | refused with `RemoveItems` (`Packets.cpp:5609-5621`) |
| 12 ✓ | **Cursed items can be unequipped**; the curse only matters to Cure Curse. | `character/unequip.rs` | a cursed item does not come off (`Packets.cpp:3185-3187`) |
| 13 ✓ | **Attacking, casting, walking and turning while seated.** None of them look at `sit_state`. | `attack.rs`, `cast_spell.rs`, `walk.rs`, `face.rs` | all refused while sitting or on a chair |
| 14 | Damage spells against players skip the PK-map, self, party and range checks; NPC damage spells skip range. | `cast_spell.rs` | `Packets.cpp:9632-9641`, `9730-9735` |
| 15 | Group heal is accepted for any heal spell, not only group-target ones. | `cast_spell.rs` | requires target type 3 and heal ≥ 1 (`Packets.cpp:9913-9938`) |
| 16 | Admin moderation commands (jail, mute, kick, ban, freeze, info) can target other admins, themselves, and players under level 5. | `world/world/admin/*` | every one refuses these (`Packets.cpp:481-489`, `640`, `789`, `1032`, `907`) |
| 17 | Opening a shop, banker or skill master has no range check (a modified client can use any one on the map); opening a chest uses view range instead of adjacency, revealing its contents from afar. | `open_shop.rs`, `open_bank.rs`, `open_skill_master.rs`, `open_chest.rs` | view range for NPCs (`Packets.cpp:3590`, `4072`, `5682`), adjacency for chests (`3373`) |
| 18 ✓ | Shop prices are `price × amount` in plain `i32`, bounded only by the shop file's `max_amount`: shop data with large prices can overflow and hand out gold. | `shop/buy_item.rs`, `sell_item.rs` | caps each transaction at 100 (and bans the IP for 20 minutes) |
| 19 ✓ | No upper bound on a client frame's length: the reader allocates whatever length the client claims (up to 64,008). | `player/packet_bus.rs` | closes on length > 300 (`Packets.cpp:319-335`) |
| 20 | Trade completion does not re-check that each side still holds its offer. Every item-removing handler already refuses while trading, so this is defence in depth, not a known dupe. | `trade/complete_trade.rs` | re-checks and closes the trade (`Packets.cpp:4337-4377`) |
| 21 | Trade item changes reset only the partner's agreement, not the acting player's. | `trade/add_trade_item.rs`, `remove_trade_item.rs` | both reset (`Packets.cpp:4186-4190`) |

## Tier 2: missing features

- **✓ Global chat tab (family `Global`)** is a no-op. The original tracks who has the tab open, sends global
  chat only to them, replays the last 7 lines when it opens, and lets a player block whispers (blocked
  whispers get "Sorry, X cannot hear any whispers at the moment"). Without it, global chat reaches
  everyone. (`Packets.cpp:6175-6204`, `1188-1204`)
- **Chat budgets**: 30 local and 3 global messages a minute, refilled on the regen tick; global chat refused
  on the jail map. Message text truncated to 128 characters and normalised (`NormalizePlayerText`).
- **Ground-item limits**: 20 drops a minute, at most 10 of a player's own items per tile, no dropping onto
  another player's protected item, and a 1000-item map cap that refuses drops. reoserv instead silently
  deletes the oldest items once a map passes 250.
- **Elements**: weapon/spell element against target weakness and resistance (players and NPCs). reoserv
  loads elements but never uses them. Admin `$p` should send real resistances.
- **Quests**: `RemoveExp` action; `KilledPlayers` progress (never incremented; the goal is also read from
  the wrong argument); kill counters reset on each state change; kills credited only to the killer, not the
  whole party; at most 10 active quests; `PlaySound` on the Sound family, not Music; a per-NPC cooldown on
  quest NPC chat; `LeaveMap` evaluated on warp with the old map.
- **Hidden admins (`$x`)**: a separate "hidden from online lists and whispers" flag; hidden admins can still
  chat.
- **Login and protocol**: hardware-id (HDID) bans and /24 IP bans; reconnect throttle that outlives the
  connection (12 s; 30 s after a malformed init); the rescue move when a character logs in boxed in;
  configured rescue map and flood rates in the welcome reply (currently hard-coded).
- **Guilds**: name/tag rules (name 4–24 characters, tag starts with the name's first letter, reserved tags,
  word filter); new guilds start with 10,000 in the bank; ranks 1–2 may recruit; offline kicks and rank
  changes.
- **Teleport scrolls** check the item's level requirement and give the scroll back if too low.
- **Word filter** for character and guild names.
- **`#kills`** and the daily kill limit.

## Tier 3: fidelity — the original's rules where reoserv uses EOSERV's

These are deliberate design choices in reoserv (mostly EOSERV-derived and configurable). With Verity as the
source of truth, the original's rules should become the defaults, ideally as values in `Formulas.ron` /
`Config.toml` so EOSERV-style servers can keep theirs.

- **Combat**: hit chance (`Combat_CalcHitRate`, 20–80%) and armour penetration (`Combat_CalcArmorPen`) for
  players and NPCs; critical hits only from directly behind (reoserv also counts the side); ranged reach by
  weapon graphic (6 for bows/guns, 0 for instruments; arrows for all bows) instead of four configured item
  ids; spell cast-time window `30 × cast_time` (reoserv waits ~47 per unit); "not enough TP" reply; spell
  level cap 100; on PK maps players are preferred over NPCs as targets.
- **Stats**: max HP/TP/SP formulas, plus per-level growth of base HP/TP/SP that the original stores. This
  one needs new character columns and a migration, so it is the largest change on this list.
- **Spells learned at level 0**, not 1.
- **NPCs**: drop table is one cumulative roll in file order (reoserv rolls each drop separately,
  rarest first) with an inclusive amount range; drop protection 61 s for NPC drops and 6 s for player drops,
  keyed to the account (reoserv: 30 s / 5 s, keyed to the character); aggro acquired at 11 tiles and kept
  to 16, closer party members substituted, at most two NPCs chasing one player; NPCs attack their chase
  target; NPC HP regen every ~141 s (reoserv 105 s); spawn types 6 and 7 stand at their spawn point and
  type 7 still acts.
- **Connection**: a ping every 20 s, closing after two unanswered (reoserv: 60 s, first miss); a packet with
  a bad sequence is dropped, not a disconnect; init accepts each version component ≥ the server's (reoserv
  compares lexicographically against a min/max window).
- **Server full**: checked at the welcome stage only (`online > max`, with reserved-IP bypass), not at login.
- **Items**: an item is consumed before its effect runs (a potion at full HP is still used); heal replies
  report the item's value; weight is a soft cap that only stops attacking (reoserv refuses pickups, buys and
  withdrawals); locker stacks capped at 120 and deposits over 200 refused; whole-stack locker withdrawal.
- **Chat and admin**: required levels (global toggle and quake GameMaster; remap and permanent bans
  HighGameMaster; admin chat LightGuide); quake only on the admin's map at a random strength 1–7;
  announcements honour the global lock; moderation notices go to the victim's map and admins, not the whole
  world; `$free` only frees jailed players; `$mute` tells only the target; `$t` warps to the tile the admin
  faces.
- **Movement and visibility**: turning in place when the client's target is the current tile; view range
  12/15 for refresh and the outer ring when stepping (reoserv uses 11/14, so players at the edge appear one
  step late); hidden players stay in view packets with the invisible flag; doors reply with the missing key,
  re-opening resets the timer, close after 2 ticks; respawn at the start map up to level 3; inn spawn honours
  its level threshold; emotes limited to the original's ids; chair stand-up sent on the Chair family to
  nearby players (reoserv sends it on Sit, so others still see the player seated).
- **Social**: inn answers compared case-insensitively; instruments without the Bard spell; party invites
  across maps; board limit of two posts per player per board, 1200-character bodies.
- **Login**: account lookup case-insensitive; character list ordered by level, at most 3; character
  creation validates gender, skin and minimum hair style, names 4–12; Pub file parts honoured (reoserv
  always sends part 1).

## Do not copy: original bugs Verity keeps on purpose

From Verity's `QUIRKS.md` and the reports. Each is a bug, not a rule, and Verity itself offers a switch to
fix most of them.

- Respawning with 0 HP.
- A trade packet arriving after the trade closed disconnects the sender.
- The action timer counts time of day only, so actions stall after midnight.
- The kill that levels a player up does not count toward a quest.
- Guild creation adds only one of the players who accepted.
- Skill masters compare INT against the WIS requirement and vice versa.
- The bank deposit limit can never trigger.
- The last item-file record reads as type 0.
- Hard-coded bot-advert filters (`elebot`) and the multi-hour bans for repeated trade requests or large shop
  transactions: keep the limits (Tier 1 #18), not the automatic bans.

## Needs a decision

- reoserv extras that contradict the original but may be wanted: the login lockout after 3 wrong
  passwords, the configurable client version window (needed for newer clients), commands the original
  lacks. Keep them as options, off by default where they change original behaviour?
- Tier 3 changes alter game balance on running servers (EXP, damage, regen, drops). They could become the
  defaults, or ship as an "original" preset alongside today's values.
- Weight as a soft cap is a noticeable gameplay change for existing players.

## Suggested order

1. Tier 1 (exploits and panics), as one batch of small, test-backed fixes.
2. The global chat tab and chat budgets (Tier 2), which also cut load in the busy-server benchmark.
3. Tier 3 formulas behind configuration, once the defaults question above is decided.
4. The rest of Tier 2.
