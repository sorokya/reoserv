# Social Systems Review — reoserv vs EO Verity (original)

## Findings

**1. Party EXP share is too large by a factor of `members` — inaccurate — high impact — high confidence**
- Original: the pool gets a `1 + 1/members` bonus, then is divided by `members`: `exp += exp / members;` then `exp = exp / members;` (`.verity/src/game/Packets.cpp:8904-8907`). For 3 members and 900 exp each gets 400 (total 1200).
- reoserv: `party_exp_share: "if(members > 2, floor(exp * ((1 + members) / members)), floor(exp / 2))"` (`config/Formulas.ron:16`), applied as each member's gain in `src/map/map/utils/attack_npc_replies.rs:213-238` via `give_experience` (`give_experience.rs:9`). For 3 members, 900 exp → 1200 **each** (3600 total).
- Change: formula should be `floor((exp + floor(exp/members)) / members)` for `members>2`, keeping the 3-member integer semantics.

**2. New guild bank starts at 0 instead of 10000 — inaccurate — high impact — high confidence**
- Original: creation inserts `money = 10000` (`.verity/src/game/Packets.cpp:6737-6745`, `...10000,`).
- reoserv: `INSERT INTO guilds (tag,name,description)` (`src/sql/create_guild.sql:1-2`); the `bank` column defaults to 0 (`data/migrations/0001-bootstrap.mysql.sql:44`) and `finish_guild_creation` never sets it (`src/map/map/guild/finish_guild_creation.rs:26-30`).
- Change: seed `bank = 10000` when the guild row is created.

**3. Only rank 1 (Leader) can recruit; original allows rank 1 and 2 — inaccurate — med impact — high confidence**
- Original: `if (guild_join_target->guild_rank_id > 2) ... NotRecruiter` (`.verity/src/game/Packets.cpp:5067-5072`) and accept `if (player->guild_rank_id > 2) return;` (`:5143`).
- reoserv: recruiter lookup/reject at rank `> 1` (`src/player/player/handlers/guild.rs:333`, `src/map/map/guild/request_to_join_guild.rs:68`), and join accept also `> 1` (`guild.rs:689`).
- Change: allow ranks `<= 2` in both places.

**4. Trade item changes do not clear the acting player's “accepted” flag — inaccurate — med impact — high confidence**
- Original: add/remove reset both sides: `player->trade_accepted = false; ... trade_add_target->trade_accepted = false;` (`.verity/src/game/Packets.cpp:4186-4190`, likewise `:4233-4236`).
- reoserv: `add_trade_item`/`remove_trade_item` leave the local player's flag untouched; `send_trade_update` clears only the partner (`src/map/map/trade/add_trade_item.rs:43-55`, `send_trade_update.rs:34-64`).
- Change: clear both characters' `trade_accepted` when an offer changes.

**5. Guild creation validates name/tag far less than the original — inaccurate/improvement — med impact — high confidence**
- Original: name 4–24 chars (`:5101`), tag must start with the name's first letter (`:5117-5123`), reserved tags `GM/HGM/GOD/ADM/...` rejected (`:5109-5114`), plus word filter (`:5115`); same rules on request (`:5210-5243`).
- reoserv: `validate_guild_name` only checks non-empty, ≤24, alnum/space (`src/player/player/guild/validate_guild_name.rs:3-6`); `validate_guild_tag` only length 2–3 and alphabetic (`validate_guild_tag.rs:3-6`). No first-letter match, no reserved list.
- Change: enforce min length 4, first-letter match, reserved tag list and word filter.

**6. Inn citizenship answers are compared case-sensitively — inaccurate — med impact — high confidence**
- Original: `if (LowerCase(answer1) != LowerCase(...GetAnswer(...)))` (`.verity/src/game/Packets.cpp:3971-3975`).
- reoserv: `if answers[0] != inn_data.questions[0].answer` etc. (`src/map/map/inn/request_citizenship.rs:43-53`).
- Change: compare with `eq_ignore_ascii_case`.

**7. Instrument playing requires a Bard spell in reoserv; original does not — inaccurate — med impact — high confidence**
- Original: only checks instrument id 49/50, note 1–36, and `weapon_graphic_id == instrument_id` (`.verity/src/game/Packets.cpp:4134-4139`).
- reoserv: additionally rejects unless the player has a bard-type spell (`src/map/map/jukebox/play_instrument.rs:47-57`).
- Change: drop the Bard-skill gate to match the original.

**8. Trade completion does not re-validate that each side still holds its offered items — improvement — med impact — med confidence**
- Original: before transferring, loops both offers and on shortage clears and closes the trade (`.verity/src/game/Packets.cpp:4337-4377`).
- reoserv: `complete_trade` removes/adds and only clamps the received amount to `max_item`; it never checks the giver still has the items (`src/map/map/trade/complete_trade.rs:46-75`), so a stale/removed item is effectively duplicated.
- Change: re-check `get_item_amount` for both offers and abort/close if short.

**9. Trade requests ignore target trade state and the original anti-spam ban — improvement — med impact — med confidence**
- Original: if target `trade_accepted`, reject; if target is already partnered with the requester, ban 14400s (`.verity/src/game/Packets.cpp:4484-4493`).
- reoserv: `request_trade` only checks jail map, hidden/captcha and range; never checks `trading`/`trade_accepted` or rate-limits (`src/map/map/trade/request_trade.rs:8-49`).
- Change: reject when the target is trading/accepted and add the repeat-request protection.

**10. Party invites are restricted to same-map/client-range; original is global — inaccurate — med impact — high confidence**
- Original: target by global `players->GetById(party_request_id)` with no map/range check (`...:4569`, branches `:4573-4617`).
- reoserv: requires `self.characters.get` and `in_client_range` (`src/map/map/character/party_request.rs:22-37`).
- Change: resolve the target via the world directory and drop the range requirement (or make it configurable) to allow cross-map invitations.

**11. `GuildTake` panics for guildless players; original safely ignores — improvement — med impact — high confidence**
- Original: `if (player->guild_tag.Length() < GUILD_TAG_MIN_LENGTH) return true;` (`.verity/src/game/Packets.cpp:4919`).
- reoserv: `guild_take` reaches `character.guild_tag.as_ref().unwrap()` (`src/player/player/handlers/guild.rs:530,539,561`), and `open_guild_master` does not require guild membership (`src/map/map/guild/open_guild_master.rs:11-58`), so a guildless player can trigger the panic.
- Change: return early when `guild_tag` is `None`.

**12. Board posting limits/length differ — inaccurate — low impact — high confidence**
- Original: at most two posts per player per board (`CountPosts(...) > 1`), body truncated to 1200 (`.verity/src/game/Packets.cpp:3783-3787`).
- reoserv: `max_recent_posts = 2` per 30 min and `max_user_posts = 6` total, body 2048 (`config/Config.toml:338-352`, `src/map/map/board/create_board_post.rs:44-48,71-75`).
- Change: cap at two permanent posts per board and 1200-char bodies to match.

**13. Offline guild kick/rank updates not implemented — missing — low/med impact — high confidence**
- Original: offline kick and rank changes go through the database (`.verity/src/game/Packets.cpp:4816-4824`, `:4791-4793`).
- reoserv: only looks in `world.get_character_by_name` and replies “Offline ... not currently supported” (`src/player/player/handlers/guild.rs:427-457`, `:807-817`).
- Change: implement DB-side updates for offline members.

## Checked and matching
- Trade request requires the 138 subtype, both on same map, jail block, and item 1 is excluded by lore check.
- Trade open broadcasts identical Open packet to both players; Close clears both offers/partner ids.
- Party join/invite/accept flow, same-party “already in party” replies, and disband-on-2/leader-leave semantics match.
- Guild creation cost 50000 and 10-guildless-on-map requirement match (`create_cost`, `min_players`).
- Guild report wealth thresholds (2000/10000/50000/100000) match.
- Guild kick refuses to remove the leader and refuses non-members.
- Barber cost `200 * level` and hair/colour maxima (20/9) match.
- Jukebox cost 25, 90 s per-map cooldown, and track-id bounds match.
- Inn sleep cost = missing HP+TP, heals to max and warps to the inn, and broadcasts party HP.
- Marriage/divorce costs (500/10000), priest level 5, wedding armour checks, ring 374, music 40 and 20 s ceremony delay match.
