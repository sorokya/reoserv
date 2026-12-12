# Plan: bring reoserv in line with the original server

Follows [verity-comparison.md](verity-comparison.md); finding numbers (T1-#n) refer to its Tier 1 table.
The original's behaviour (EO Verity, `../eo-verity`) is the reference; where it is a bug, reoserv does not
copy it.

## Decisions so far

- **Global chat tab: not ported.** Everyone keeps receiving global chat whether the tab is open or not, as
  today. The `Global` family stays a no-op (this also leaves out the tab's history replay and the
  whisper-block toggle that share that family).
- **Rate limits and caps: ported, configurable.** Each gets a setting whose default is the original's value;
  `0` turns it off.
- **Combat and stat formulas: ported, including per-level base HP/TP/SP growth.** The original's formulas
  become the defaults in `Formulas.ron`; servers with their own `Formulas.local.ron` keep theirs.
- **Skill master reset with gear equipped: allowed** (T1-#11 dropped).
- **Original bugs are not ported** (the list at the end of the comparison).

## Assumptions (say if any is wrong)

1. **Weight stays a hard limit by default**, with a setting for the original's soft cap (over the limit
   only stops attacks; pickups, buys and withdrawals still go through).
2. **reoserv's extras stay as they are**: the login lockout after 3 wrong passwords, the client version
   window (newer clients need it) and the commands the original lacks.
3. **Long-message normalisation ports only the 128-character cap and the lower-casing past 40 capitals.**
   The original's symbol stripping also counts spaces and digits as symbols (and the letter W), so it
   deletes spaces from long messages; it is left out.
4. **Limits refuse rather than ban.** The original bans the IP for 20 minutes for a shop transaction over
   100 items, and for 4 hours for repeated trade requests. reoserv refuses the action and logs it.
5. **Maximum frame length** defaults to the original's 300 bytes only after checking that no legitimate
   0.0.28 client packet is longer (board posts and guild descriptions are the candidates); otherwise the
   default is the longest legitimate packet, rounded up.

## How the work runs

- Branch `verity/fidelity`, cut from `perf/actor-refactor` (the perf work is not on master yet). Local
  commits only.
- Each task goes to DeepSeek v4.1 flash in its own worktree. At most four run at once, and parallel tasks
  touch disjoint files. Each brief names the original's code (file and line) to port, the reoserv files,
  the setting names and defaults, and the tests to add.
- Each task is reviewed against the original's code, then must pass `cargo fmt -- --check`,
  `cargo clippy --all-targets -- -D warnings` and `cargo test`. A release-build smoke test runs after each
  phase.
- Settings go in `config/Config.toml` (and `src/settings.rs` with serde defaults, so existing config files
  keep working); formulas go in `config/Formulas.ron` (and `src/formulas.rs`).
- Gameplay-visible changes are listed in the changelog for server operators.

## Phase A: exploits and crashes (four parallel tasks)

**A1 — movement and warps** (`walk.rs`, `face.rs`, `stand.rs`, `handlers/warp.rs`, `is_tile_*`)
- Warp accept: enter the warp session's map; reject a mismatched map id (T1-#1).
- Closed doors block the step; nothing moves the player before the checks pass (T1-#3).
- Normal steps never enter a player's or NPC's tile. Walking through players uses the original's separate
  walk action, which spends one of 2 tokens refilled every ~13 s and is allowed at most once per
  7 s, never onto arena tiles; admins at Guardian and above skip the 7 s
  rule. Only the admin walk action (GameMaster and above) ignores walls (T1-#4).
- No walking or turning while seated; a step whose target is the current tile only turns the player
  (Tier 3, the same code).
- Standing up from a chair is sent to nearby players on the Chair family (Tier 3, one line).

**A2 — combat** (`attack.rs`, `cast_spell.rs`, `level_skill.rs`, `act_npcs.rs`, `attack_npc_replies.rs`)
- No attacking or casting while seated (T1-#13).
- Damage spells against players need a PK map, a target in range, not self and not a party member; damage
  spells against NPCs need range (T1-#14).
- Group heal only for group-target spells with a heal above 0 (T1-#15).
- Spell level capped at 100.
- Spawn types above 7 behave as type 7 instead of panicking (T1-#7).
- Party EXP: the formula default becomes the original's `(exp + exp/n) / n` for 3+ members, minimum 1
  (T1-#5).
- HP/TP regen: a fifth when sitting on the floor, a tenth otherwise (T1-#6).

**A3 — accounts, protocol, guilds** (`handlers/character.rs`, `packet_bus.rs`, `handlers/guild.rs`)
- Character Create re-checks the character count, replies `Full`, and consumes the session id; Character
  Request replies `FullRequest` (T1-#2).
- Maximum frame length, configurable (`server.max_packet_length`, see assumption 5); longer frames close the
  connection (T1-#19).
- Guild Take and the other guild handlers return early for guildless players instead of unwrapping (T1-#8).

**A4 — items, skills, trade, admin** (`skill_master/*`, `character/unequip.rs`, `open_*.rs`, `shop/*`,
`trade/*`, `world/world/admin/*`)
- Skill masters check the level requirement and refuse spells already known, before taking gold
  (T1-#9, #10).
- Cursed items cannot be unequipped (T1-#12).
- Opening a shop, banker or skill master needs the NPC in view range; opening a chest needs adjacency
  (T1-#17).
- Shop transactions capped at `limits.max_shop_transaction` (100); prices use checked 64-bit arithmetic
  (T1-#18).
- Trade completion re-checks both offers and closes the trade if either is short; any offer change resets
  both players' agreement (T1-#20, #21).
- Admin moderation commands refuse other admins, the admin themselves, and players under level 5
  (`admin.protected_min_level`, 5) (T1-#16).

## Phase B: rate limits and caps (configurable, original defaults)

**B1 — chat** (player-actor handlers, so no map or world load)
- Per-player budgets refilled each regen period: 30 local messages (`chat.local_budget`) and 3 global
  (`chat.global_budget`). Over budget, the message is dropped.
- Global chat refused on the jail map. Announcements honour the global lock.
- Messages capped at 128 characters (`chat.max_length`); long messages (60+) with more than 40 capitals
  lower-cased (`chat.lowercase_shouting`).

**B2 — ground items** (`drop_item.rs`, `add_item.rs`, `timed_cleanup.rs`)
- 20 drops per regen period (`limits.drop_budget`).
- At most 10 of a player's own items per tile; no dropping onto a tile holding another player's protected
  item.
- Map ground cap 1000 (`map.max_items`), refusing new drops when full; the oldest-item cleanup becomes
  optional (off by default).

**B3 — connections**
- The reconnect throttle survives the connection closing (12 s per IP, `server.reconnect_block`) and adds
  30 s after a malformed init or frame (`server.malformed_block`); localhost and reserved IPs are exempt.
- Attack budget (9 per ~4 s, 35 per ~13 s), compared against the existing `PacketRateLimits.ron` entries
  first, so that the two don't double-limit.

**B4 — other caps**
- At most 10 active quests; at most 2 posts per player per board, bodies cut to 1200 characters; guild
  name 4–24 characters, tag starting with the name's first letter, reserved tags (GM, HGM, GOD, ADM, …), and
  a word filter (`config/WordFilter.ron`) for character and guild names.

## Phase C: combat and stat formulas

**C1 — formula engine** (`src/formulas.rs`)
- Register the original's curves as formula functions: `hit_curve(accuracy, evade, factor)` (20–80) and
  `armor_pen(damage, armor, factor)` (10–90), ported exactly, with unit tests against hand-computed values.
- New formula variables: `min_damage`, `max_damage`, `spread` (rolled `0..=max-min+1`), `base_hp`,
  `base_tp`, `base_sp`, and the stat inputs. The existing variables stay, so older formula files still
  evaluate.
- New defaults:
  - player hit chance `hit_curve(accuracy, target_evade, 0.9)` (sitting targets always hit);
  - NPC hit chance `armor_pen(accuracy, target_evade, 0.9)` (a new `npc_hit_rate` key, as the original);
  - damage `max(1, spread + armor_pen((min_damage+max_damage)/2, target_armor, 0.8) × max(1, min_damage) / 100)`;
  - HP/TP/SP: `base + ((level+10)/10) × con × 1.25`; TP adds int × 1.25 and wis × 0.75;
    SP adds 2 × ((con+1)/3); each step truncates as the original's integer arithmetic does, then
    equipment HP/TP is added and each total is capped at 64000.
- Critical hits move out of the damage formula into code, after elements: half again, only from directly
  behind (or a full-HP NPC).
- **Operators who customised `hit_rate`/`damage` in a local formula file must update them; the changelog
  will say so.**

**C2 — base HP/TP/SP growth** (`character.rs`, `src/sql/*`, migration `0004`)
- New `base_hp`, `base_tp`, `base_sp` character columns (default 0 = not yet set), saved with the character.
- New characters start at 10/10/20. Each level adds HP `2 + random(0..=1) + level/10`, TP
  `2 + random(0..=1)`, SP `1 + level/20`, each capped at 64000.
- Existing characters are backfilled on load when the columns are 0, with the same deterministic replay as
  Verity's EOSERV importer (the random +1 counted on even levels). Tested against hand-computed levels
  1, 9, 10, 50 and 250.

**C3 — elements**
- Port `Combat_CalcElementMult` and `Combat_ElementScore`; player resistances from equipment (as
  `Player_ApplyEquipmentBonuses` builds them); NPC weakness table. Applied to player melee (PvE and PvP),
  spells and NPC attacks, using the original's resistance slots per element. `$p` sends real resistances.

**C4 — the rest of combat fidelity**
- Ranged reach by weapon graphic (6 for bows, crossbows, guns; 0 for instruments; arrows for every bow);
  the configured item-id list stays as an override.
- Spell cast window `30 × cast_time`; a "not enough TP" reply; PK maps prefer players over NPCs as targets.
- Learned spells start at level 0.

**C5 — NPCs and world timing**
- Drops: one cumulative roll in file order, amounts inclusive. Drop protection 61 s (NPC) and 6 s (player).
  The original's account-wide ownership is part of this change: other characters on the owner's account
  may pick the item up.
- Aggro: acquire at 11 tiles, keep to 16; a closer party member of the target is substituted; at most two
  NPCs chase one player; an aggroed NPC attacks its chase target.
- NPC HP regen every ~141 s; spawn types 6 and 7 stand at their spawn point and type 7 still acts.
- Player regen every ~61 s, per player from login (also the budget refill for Phase B).
- Pings every 20 s, closing after two unanswered; a packet with a bad sequence number is dropped, not a
  disconnect.

C1 and C2 run first (C2 needs the new variables); C3, C4 and C5 can then run in parallel.

## Phase D: remaining features and fidelity

Smaller, mostly independent tasks, batched four at a time:

- **Quests**: `RemoveExp`; `KilledPlayers` progress with the goal from the first argument; kill counters
  reset on each state change; kills credited only to the killer; `PlaySound` on the Sound family; the
  quest NPC chat cooldown; `LeaveMap` evaluated on warp with the old map.
- **Admin**: hidden admins (`$x`) also hidden from online lists and whispers, and able to chat; the
  original's command levels; quake on the admin's map at strength 1–7; moderation notices to the victim's
  map and admins only; `$free` only for jailed players; `$mute` tells only the target; `$t` uses the
  facing tile; `#kills` and the daily kill limit.
- **Login and protocol**: hardware-id bans and /24 IP bans (new ban columns); the server-full check at the
  welcome stage with the reserved-IP bypass; case-insensitive account lookup; character list by level,
  at most 3; creation validates gender, skin and minimum hair style, names 4–12; the boxed-in login rescue;
  the configured rescue map and flood rates in the welcome reply; Pub file parts.
- **Items**: an item is used up before its effect; heal replies report the item's value; teleport scrolls
  check their level requirement and are given back if too low; locker stacks of 120 and deposits over 200
  refused; whole-stack locker withdrawal; the soft weight cap setting (assumption 1).
- **Visibility and doors**: the original's view ranges (12/15 for refresh; the outer ring when stepping);
  hidden players kept in view packets with the invisible flag; doors reply with the missing key, re-opening
  resets the timer, close after 2 ticks; emotes limited to the original's ids.
- **Respawn and inns**: start map up to level 3; the inn's alternate spawn honours its level; citizenship
  answers case-insensitive.
- **Guilds and social**: new guilds start with 10,000 in the bank; ranks 1 and 2 may recruit; offline kicks
  and rank changes; instruments without the Bard spell; party invites across maps.

## Order and risk

| Phase | Risk | Why |
|---|---|---|
| A | low | small, local fixes; mostly refusing things |
| B | low–medium | new settings; refusing too much would hurt players, so defaults are the original's and each can be turned off |
| C | high | changes balance on live servers and adds a migration; C1/C2 tested numerically against the original's formulas before anything else uses them |
| D | low–medium | many small, independent changes |

Phase A can start now. Assumptions 1–5 only affect phases B–D.
