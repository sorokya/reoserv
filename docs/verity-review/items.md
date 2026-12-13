# Review: reoserv items & economy vs EO Verity (0.0.28)

1. **Shop purchase/sale quantity cap (and 20-minute ban) missing — missing / inaccurate — high — high confidence**
   - Original: before pricing a buy or sell it rejects any single transaction over 100 and bans the IP/HDID for 20 minutes: `// more than 100 at once: a 20 minute ban` / `if (shop_buy_amount > 100) { ... AddBan(..., 1200); return false; }` — `.verity/src/game/Packets.cpp:3502-3507`; same for sell at `:3546-3551`.
   - reoserv: only `item.amount <= 0 || * > limits.max_item` (default 2,000,000,000) — `src/map/map/shop/buy_item.rs:14-16`, `sell_item.rs:17-19`. No cap and no ban.
   - Impact: a modified client can buy/sell arbitrary quantities; `buy_price * amount` (`buy_item.rs:65`) can overflow i32, making `price` negative, so `remove_item(1, negative)` *adds* gold while still granting the items. Original’s 100 cap makes that overflow impossible.
   - Suggested: reject/ban >100 exactly as original, and use checked 64-bit arithmetic for prices.

2. **Cursed items can be unequipped — missing — high — high confidence**
   - Original: unequip refuses cursed items: `// a cursed item does not come off` / `if (GetSpecial(paperdoll_unequip_item_id) == ItemSpecial_Cursed) return true;` — `.verity/src/game/Packets.cpp:3185-3187`.
   - reoserv: `Character::unequip` matches item id to a slot and clears it; no `ItemSpecial::Cursed` check anywhere in the unequip path — `src/character/unequip.rs:9-101`, `src/map/map/character/unequip.rs:17-28`. Grep for `Cursed` finds it only in CureCurse (`use_item.rs:221`).
   - Impact: the cursed-item mechanic (and the Cure Curse item economy) is bypassed entirely; players can unequip cursed weapon/armor/etc. normally.
   - Suggested: in `Character::unequip` (or the map handler), return false when `item_record.special == ItemSpecial::Cursed`.

3. **Teleport scrolls ignore the item level requirement — missing — medium/high — high confidence**
   - Original: after consuming, it rejects an under-levelled scroll, tells the player, and gives the scroll back: `if (GUI->item_values->GetLevelRequirement(use_item_id) > player->level) { ... Player_AddItem(player, use_item_id, 1); return true; }` — `.verity/src/game/Packets.cpp:2726-2732`.
   - reoserv: `ItemType::Teleport` goes straight to `request_warp`; `level_requirement` is loaded (`src/utils/load_item_file.rs:66`) but never checked outside equipment — `src/map/map/character/use_item.rs:96-123`.
   - Impact: low-level characters can use high-level destination scrolls if they obtain them (a common progression gate).
   - Suggested: check `item.level_requirement > character.level` before warping, send the system chat message, and do not consume the scroll.

4. **Item use does not consume the item when the effect does nothing — inaccurate — medium — high confidence**
   - Original: removes one item *first*, before any effect: `if (!Player_RemoveItem(player, use_item_id, 1)) { ... }` — `.verity/src/game/Packets.cpp:2543-2548`. So a heal potion at full HP, a Cure Curse with nothing cursed, or a teleport to a bad map still consumes the item (teleport only re-adds it for no-scroll/underlevel).
   - reoserv: checks presence, runs the effect, and removes only at the end; several paths `return` before removal — `src/map/map/character/use_item.rs:40-49` (presence), `:65-67` (heal gains 0), `:226-228` (no cursed items), `:373-375` (actual removal).
   - Impact: potions/Cure Curse are free to “test” at full HP/no cursed gear; teleport to a non-existent map still loses/retains the scroll differently from original.
   - Suggested: remove the item up-front (and emit the Item_Update reply on failure), then apply the effect, re-adding only where the original does.

5. **Ground-drop anti-spam / stacking / map-cap guards missing — missing — medium/high — high confidence**
   - Original: a per-minute token budget `#define DROP_TOKEN_BUDGET 20` (`.verity/src/game/Player.h:34`, reset `Players.cpp:1382`), checked/decremented per drop (`Packets.cpp:2789-2791`); max 9 own items per tile and no drop on another player’s protected tile (`Mapcontrol.cpp:1474-1504`, called `Packets.cpp:2809`); map rejects beyond 999 ground items (`Packets.cpp:2803`).
   - reoserv: `drop_item` only validates amount/lore/jail/distance/tile walkability — `src/map/map/character/drop_item.rs:18-70`; no token budget, no per-tile count, no protected-tile check. Its map cap is a cleanup that deletes oldest items past 250 (`src/map/map/events/timed_cleanup.rs:7-15`, `config/Config.toml:241`), vs original 1000.
   - Impact: drop-packet spam and unlimited item piles; on busy maps reoserv silently deletes legitimate ground items at 250 instead of refusing new drops at 1000.
   - Suggested: add a drop budget reset on the regen tick, enforce the 10-per-tile and protected-tile rules, and cap at 1000 by rejecting new drops.

6. **Drop protection is shorter and keyed to character, not account — inaccurate — medium — high confidence**
   - Original: player drops get `AddGroundItem(..., player->account_ident, 6)` (`// theirs alone for 6 seconds`, `.verity/src/game/Packets.cpp:2817-2819`); NPC drops use `61` seconds (`Packets.cpp:9370`); ownership compares `owner_account_ident` (`Mapcontrol.cpp:1528-1529`).
   - reoserv: defaults `drop_protect_player = 5`, `drop_protect_npc = 30` (`config/Config.toml:149-153`), owner is the character id (`drop_item.rs:82-88`, `attack_npc_replies.rs:627-628`), and pickup compares `owner != player_id` (`get_item.rs:24-26`).
   - Impact: items become free-for-all 1s/31s too early; other characters on the same account cannot pick up the drop (original allowed any account character).
   - Suggested: use 6/61 seconds and store/compare the account id.

7. **Chest open uses the wide client range instead of adjacency — inaccurate — medium — high confidence**
   - Original: `if (!Coords_IsAdjacent(chest_open_coords.x, chest_open_coords.y, player->x, player->y)) return true;` — `.verity/src/game/Packets.cpp:3373`.
   - reoserv: `if !in_client_range(&character.coords, &coords) { return; }` — `src/map/map/chest/open_chest.rs:29`; `in_client_range` is 11/14 Manhattan (`src/utils/in_range.rs:20-27`).
   - Impact: a modified client can read any chest’s contents from ~14 tiles away (take/add still check distance 1, so this is an information leak, not remote looting).
   - Suggested: require `get_distance <= 1` in `open_chest`.

8. **Shop and bank menus open without an NPC view-range check — missing — medium — high confidence**
   - Original: both require the NPC in view: `if (!Server_InViewRange(shop_coords..., player->x, player->y)) return true;` — `.verity/src/game/Packets.cpp:3590`; bank `:4072`.
   - reoserv: `open_shop` and `open_bank` only look up the NPC by index and check type — `src/map/map/shop/open_shop.rs:14-38`, `src/map/map/bank/open_bank.rs:11-25`; the handlers pass the client-supplied index with no range check (`handlers/shop.rs:70-83`, `handlers/bank.rs:40-53`).
   - Impact: a modified client can open any shop/banker on the map from anywhere, then use its session for trading/banking (original only permits opening near the NPC).
   - Suggested: verify `get_distance(character.coords, npc.coords)` is within the original 12/15 view range before opening.

9. **Locker stack sizes and withdrawal semantics differ — inaccurate — medium/low — high confidence**
   - Original: rejects deposits of more than 200 or of gold (`if (locker_amount > 200 || locker_add_item_id < 2) return true;`, `.verity/src/game/Packets.cpp:3659`), and `Player_AddBankItem` caps an existing stack at 120 (`// a stack holds 120 at most`, `Players.cpp:824-826`). Withdrawal takes the *whole* stack (`Player_RemoveBankItem`, `Players.cpp:835-849`; add at `Packets.cpp:3621-3624`) regardless of weight.
   - reoserv: `max_item_amount` defaults to 200 (`config/Config.toml:297`, `src/settings.rs:652-654`), and deposits are silently clamped rather than rejected — `src/map/map/locker/add_locker_item.rs:68-76` with `can_bank_hold` (`src/character/can_hold.rs:32-38`); withdrawal clamps to `can_hold` and returns a partial stack — `take_locker_item.rs:44-60`.
   - Impact: bank stacks can be 200 instead of the original’s 120 cap when stacking; over-200 deposits are performed partially instead of refused; withdrawals can split a locker stack (and are weight-gated).
   - Suggested: default stack cap 120 (or replicate the original’s 120-on-stack rule) and reject >200 deposits; withdraw the whole stack.

10. **Weight gates pickup/shop/locker/bank, unlike the original soft cap — inaccurate — medium/low — high confidence**
    - Original: pickup simply adds weight (`Player_AddItem` then `weight_current += amount * weight`, `.verity/src/game/Packets.cpp:2906-2907`); chest/locker/shop likewise (`:3292-3293`, `:3623-3624`, `:3518-3519`). Weight only blocks attacking when `weight_max + 2 < weight_current` (`Packets.cpp:9089-9091`).
    - reoserv: `can_hold` returns 0 when `weight > max_weight` and caps by remaining weight (`src/character/can_hold.rs:8-30`), and it is used for pickup (`get_item.rs:38-41`), buying (`buy_item.rs:57-61`), locker take (`take_locker_item.rs:49`), bank withdraw (`withdraw_gold.rs:24-27`) and chest take (`take_chest_item.rs:50-52`).
    - Impact: characters at/near max weight cannot pick up or withdraw items at all, and cannot reach the original’s overweight-but-can-still-loot state; item stacks get split on pickup.
    - Suggested: remove the weight cap from pickup/withdraw/buy (or make it optional), matching the original’s soft overweight model.

11. **Heal reply reports actual gain, original reports the item’s HP/TP value — inaccurate — low — high confidence**
    - Original: `hp = GetHP(use_item_id)` then, even when clamped, sends the raw `hp` in Item_Reply and in the Gamebar broadcast (`heal_packet.Insert(EO_EncodeNumber(hp, 4), ...)`, `.verity/src/game/Packets.cpp:2680-2696`, `:2699-2702`).
    - reoserv: sends `hp_gain` (capped to `max_hp - hp`), not the item’s value — `src/map/map/character/use_item.rs:62-93`.
    - Impact: near-full HP the client shows a different heal number from the original (and party/gamebar values differ).
    - Suggested: report `item.hp`/`item.tp` as the original does, while healing the capped amount.

### Checked and matching
- Inventory stack add/remove and weight bookkeeping (`character/add_item.rs`, `remove_item.rs`).
- Drop: lore-item refusal, jail-map refusal, amount sanity, 2-tile Manhattan range, walkable-tile check, drop/junk reply fields.
- Pickup: 2-tile range, delete broadcast, pickup reply item/amount/weight.
- Junk: min(amount, held), reply with remaining amount and weight.
- Item use: Heal/Teleport/EffectPotion/HairDye/Alcohol/ExpReward/CureCurse branches and reply types; effect/hair broadcasts.
- Equipment: level/class/stat requirement checks, class Ping on mismatch, armor gender via spec2, slot occupancy, visible-change broadcast; unequip returns item.
- Chest: add/take require distance ≤1, lore refusal, 5-kind capacity, key item check (`type Key && spec1 == key`).
- Shop: session-id check, NPC shop type, buy/sell price >0, craft ingredient existence/consumption and 4-ingredient reply.
- Locker: bank-vault adjacency, no gold deposit, 25 + 5/level capacity, 7 upgrades costing 1000 + 1000×level, full contents replies.
- Bank: banker NPC type, session check, deposit/withdraw gold and upgrade reply fields.
- Weight formula `70 + str`, capped at 250 (`formulas.rs`, `calculate_stats.rs`).
- Ground-item protection countdown runs once per second (`timed_drop_protection.rs`).
