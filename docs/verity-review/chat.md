# Review: chat, player/admin commands, admin tools & moderation

Path note: original cited as `.verity/src/...`, reoserv as `src/...`.

## Findings (most important first)

**1. Global (world) chat has no budget, no jail/ASCII/bot checks, and is sent to everyone — inaccurate/missing — impact high — confidence high**
- Original: plain local chat has a 30/min budget and world chat 3/min (`talk_tokens`, `global_tokens`), refilled on the regen tick; world chat is refused from the jail map, must be ASCII, flags known bot adverts, decrements the token and is stored in a 7-line history. `.verity/src/game/Packets.cpp:1125` `if (player->talk_tokens < 1 ...) return true;` and `:1228` `if (GetJailMap() == player->map_id) return false;`, `:1230-1247` (tokens/ASCII/bot), `:1254-1259` (token--, history); budgets refilled in `.verity/src/game/Players.cpp:1381-1383`.
- reoserv: `talk_msg` forwards straight to `broadcast_global_message`, which only checks `global_locked`; it sends to every `InGame` player and has no jail/token/ASCII/history logic. `src/player/player/handlers/talk.rs:57-72`, `src/world/world/chat/broadcast_global_message.rs:25-63`. No Talk entry in `config/PacketRateLimits.ron`, and no chat counters in `src/world/world/tick.rs`.
- Suggested: add per-player 30/3-per-minute budgets, reject global chat on the jail map, reject non-ASCII, and drop/flag bot advert strings.

**2. OP_PCHAT (family "Global") is completely ignored — missing — impact high — confidence high**
- Original: `AC_OPEN`/`AC_CLOSE` set `player->global_chat` and replay the stored history via `AC_LIST OP_CHAT`; `AC_SET`/`AC_DELETE` toggle `whispers_disabled`. `.verity/src/game/Packets.cpp:6179-6204` (`player->global_chat = true; ... global_history`).
- reoserv: `PacketFamily::Global => {} // no-op` (`src/player/handle_packet.rs:74`); `global.rs` only logs unhandled, and grep for `whisper`/`whispers_disabled` finds nothing in `src/`. There is no notion of "has global chat open" (see finding 3), and no history.
- Suggested: implement Global Open/Close/Set/Delete, track a per-player global-open flag and whisper-block, and store/replay the last 7 global lines.

**3. Whispers don't honour hidden targets or the whisper block — inaccurate — impact high — confidence high**
- Original: a tell to an online target that is `hide_online` returns the "hidden" reply, and a target with `whispers_disabled` receives a fake message "Sorry, X cannot hear any whispers at the moment." `.verity/src/game/Packets.cpp:1188-1204`.
- reoserv: only distinguishes "handle_by_name found" vs "not found"; `send_private_message` has no hidden/whisper-block branch. `src/world/world/chat/send_private_message.rs:20-24`.
- Suggested: add hidden → Reply(NotFound) and whisper-block → fake `TalkTell` from the target, per original.

**4. Admin commands lack target protection (level <5 / other admins / self) — improvement — impact high — confidence high**
- Original: every moderation op refuses a target with `level < PROTECTED_MIN_LEVEL` (5) or `admin_level > LightGuide`, and refuses self, with an explicit denial. e.g. jail `.verity/src/game/Packets.cpp:481-489`, mute `:640-641`, kick/ban `:789-790`, freeze `:1032-1033`, info/inventory `:907-911`.
- reoserv: `handle_command` only checks the *caller's* level (`src/player/player/handlers/handle_command.rs:371`); `jail_player`, `kick_player`, `ban_player`, `mute_player`, `freeze_player`, `request_player_info/inventory` never inspect the victim. (`src/world/world/admin/*.rs`; no `PROTECTED_MIN_LEVEL` equivalent anywhere in `src/`.)
- Suggested: add level-5 and admin-level guards (and self-target rejection) before all moderation actions.

**5. Admin command set and required levels diverge — inaccurate/missing — impact high — confidence med/high**
- Original levels/commands: `$g` world toggle *GameMaster* (`.verity/src/game/Packets.cpp:669`), `$q` quake *GameMaster* (`:651`), `$b` 2 h ban *GameMaster* but `$<`/`$>` permanent account/IP bans *HighGameMaster* (`:811`, `:828`, `:860`), `$r map` *HighGameMaster* (`:1056`), admin chat `AC_CAST` *LightGuide* (`:1265`). Also present: `$s` 20-min ban (`:800-808`), `$a`/`$h` bot flag/check (`:1001-1015`), `$c stats|config` (`:712-747`), `$d` dev-tell (`:686-711`), `$v` music (`:1076-1093`), `$r guilds` (`:1069-1074`).
- reoserv: `global` and `quake` require only **Guardian** (`config/Commands.ron:181-186`, `:188-200`); `ban` (permanent when no duration) is **GameMaster** (`:202-220`, `src/world/world/admin/ban_player.rs:52-65`); `remap` is GameMaster (`:240-247`); admin chat requires **Guardian** (`src/world/world/chat/broadcast_admin_message.rs:26`). `$s`/`$a`/`$h`/`$c stats|config`/`$d`/`$v`/`$r guilds` are absent. `$s` also collides with reoserv's `set` alias (`Commands.ron:340-342`).
- Suggested: align levels (global/quake → GameMaster, remap/perma-bans → HighGameMaster, admin chat → LightGuide) and add the missing commands (or document deliberate omissions).

**6. Quake affects all maps and takes a magnitude — inaccurate — impact med — confidence high**
- Original: `$q` ignores its argument, picks `random(7)+1`, and broadcasts the effect only on the issuing admin's map. `.verity/src/game/Packets.cpp:655-658`.
- reoserv: `$quake` accepts a magnitude and iterates every map. `src/world/world/admin/quake.rs:4-12`.
- Suggested: quake only the caller's map with a random 1–7 strength; ignore arguments.

**7. Announcements ignore the global-communication lock and "elebot" filter — inaccurate — impact med — confidence high**
- Original: `AC_GLOBAL` returns early if world communication is off, and drops any text containing `elebot`. `.verity/src/game/Packets.cpp:1286-1289`.
- reoserv: `broadcast_announcement_from_player` only checks Guardian and broadcasts; `global_locked` is not consulted. `src/world/world/chat/broadcast_announcement.rs:23-27`.
- Suggested: gate announcements on the same global toggle and apply the `elebot` filter.

**8. Moderation notices go to all players instead of map + admins — inaccurate — impact med — confidence high**
- Original: kick/ban/freeze messages use `Server_BroadcastToMapAndAdmins` — only the victim's map plus admins anywhere. `.verity/src/game/Packets.cpp:797-798`, `:806-807`, `:816-817`; helper `.verity/src/game/Packets.cpp:8095-8108`.
- reoserv: `broadcast_server_message` sends to every player in the world. `src/world/world/chat/broadcast_server_message.rs:21-25` (used by kick/ban/freeze/unfreeze/mute).
- Suggested: broadcast moderation messages to the victim's map + admins only.

**9. Chat text is neither truncated nor normalized — missing — impact med — confidence med**
- Original: `NormalizePlayerText` (applied to all chat, `Packets.cpp:447,1138,1153,1169,1219,1269,1285`) truncates to 128 chars, strips symbols past 20, and lower-cases when >40 capitals (for messages ≥60 chars). `.verity/src/game/Mysqlcontrols.cpp:396-423`.
- reoserv: no equivalent; `talk.rs`/`handle_command.rs` pass the message through unchanged, and grep finds no truncation/lower-casing. `src/player/player/handlers/talk.rs:135-145`.
- Suggested: port `NormalizePlayerText` and apply it before command/chat dispatch.

**10. `$x` hide is incomplete: no `hide_online`; hidden admins remain listed/whisperable and cannot chat — inaccurate — impact med — confidence med/high**
- Original: `$x` sets both `hide_online` and `hidden`; `hide_online` removes the player from online name/list builders and from whispers. `.verity/src/game/Packets.cpp:753-770`, `:7696/7724/7753`, `:1188`.
- reoserv: `toggle_hidden` only sets the map `hidden` flag (`src/map/map/utils/toggle_hidden.rs:25-65`); the online lists include every profile (`src/world/world/request_player_list.rs:22-41`, `request_player_name_list.rs:20-24`), and `send_chat_message` refuses to broadcast while hidden (`src/map/map/character/send_chat_message.rs:12-14`).
- Suggested: add a separate `hide_online` profile flag and use it in player lists/whispers; allow hidden players to chat.

**11. `#kills` player command and daily kill limit are absent — missing — impact med — confidence high**
- Original: `#kills`/`#kill` reports the counter against `maxkills`, and kill counters reset daily. `.verity/src/game/Packets.cpp:451-464`, `:216-232`.
- reoserv: `config/PlayerCommands.ron` defines only `autopickup` and `uptime`; `handle_player_command` implements only those (`src/player/player/handlers/handle_player_command.rs:190-196`); no kill-counter state.
- Suggested: implement the kill counter/limit and the `#kills` command.

**12. Word filter not applied to names/guilds — missing — impact med — confidence med**
- Original: `PassesWordFilter` checks names against `endl_wordfilter`, used for character creation and guild names. `.verity/src/game/Packets.cpp:10744-10760`, calls at `:1616,5115,5224`.
- reoserv: `validate_character_name` only checks length + ASCII. `src/utils/validate_character_name.rs:3-7`; no word-filter table.
- Suggested: load a word list and reject names/guild names containing filtered words.

**13. `$t`/`$w` warps ignore facing/wall rules — inaccurate — impact low/med — confidence med**
- Original: `$t` warps the target onto the admin's facing tile, falling back to the admin's tile, and bans the admin for a wall attempt if no open neighbour exists; LightGuides cannot warp next to a target via `$w`. `.verity/src/game/Packets.cpp:531-558`, `:596-620`.
- reoserv: `warptome` puts the target on the admin's own coords (no facing/wall logic; the source itself notes `// TODO: warp player to where you're facing`), and `warpmeto` always uses Admin effect to the exact target coords for LightGuide. `src/player/player/handlers/handle_command.rs:45-76`.
- Suggested: compute the facing tile, verify walkability, and use the scroll/mid-map warp for LightGuides.

**14. Smaller gaps — low**
- No chat logging: original writes `[GRP]/[GUI]/[PRV]/[GLB]/[ADM]/[GLB2]` lines when `chatlog` is on (`Packets.cpp:1143-1144,1208-1210,1251-1252,1273-1274,1293-1294`; `Server_AppendChatLog` `:10923`); reoserv has none.
- `$free` unjails anyone: original only warps if the target is on the jail map (`Packets.cpp:502-508`); reoserv always warps to `free_map` (`src/world/world/admin/free_player.rs:10-20`).
- `$p` omits elemental resistances: original sends them (`Packets.cpp:949-960`); reoserv sends `CharacterElementalStats::default()` (`src/world/world/admin/request_player_info.rs:66`).
- `$mute` announces to all: original only sends the `AC_HIT` to the target (`Packets.cpp:642`); reoserv also broadcasts `announce_mute` (`src/world/world/admin/mute_player.rs:24-28`).
- Global-locked text differs: original "This channel is temporary disabled" vs reoserv's configurable "temporarily disabled" (`src/lang.rs:60-62`); minor.

## Checked and matching
- Local/party/guild broadcast audiences (nearby / party-except-self / guild-except-self). `Packets.cpp:1127,1145,1161` vs `src/map/map/character/send_chat_message.rs`, `chat/broadcast_party_message.rs`, `chat/broadcast_guild_message.rs`.
- Admin chat is sent only to other admins, excluding the sender (`Packets.cpp:8138-8151` vs `chat/broadcast_admin_message.rs:46-55`).
- Admin help messages and player reports go to level ≥1 admins via AdminInteract; reply codes/fields match (`Packets.cpp:6045-6079` vs `admin_interact.rs` + `admin/send_admin_message.rs`/`report_player.rs`).
- Tell reply packet on unknown name uses `AC_RESULT`/`TalkReply::NotFound` (`Packets.cpp:1174-1179` vs `send_private_message.rs:38-46`).
- Party chat requires party membership; guild chat gives up when no guild (`Packets.cpp:1139,1154` vs `broadcast_party_message.rs`/`broadcast_guild_message.rs`).
- `$k`/`$j`/`$f`/`$m`/`$l`/`$u`/`$p`/`$i`/`$x` command names/aliases and Guardian/LightGuide entry levels exist (`Commands.ron`).
- `$j`/`$b`/`$l`/`$u` use the same core packets (warp to jail, WalkClose/WalkOpen, `AC_HIT` mute) as the original.
- `$warp <map>` lands at map centre, matching `$y`.
