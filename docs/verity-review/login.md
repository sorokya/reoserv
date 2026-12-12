# reoserv vs. EO Verity — connection / protocol / login / characters / enter-game

1. **Packet-sequence failure closes the connection instead of ignoring the packet** — inaccurate — impact high — confidence high
   - Original: after deinterleaving it takes the client's sequence, subtracts the per-packet counter, and only proceeds if the result is one of the **last three ping values**; otherwise the packet is silently dropped (`return true`). `.verity/src/game/Packets.cpp:392-403` — `packet_seq -= player->sequence; ... for (int ping_index = 0; ping_index < PING_HISTORY_SIZE; ping_index++) ... if (!found) return true;`
   - reoserv: one strict sequencer comparison, and any mismatch calls `self.close(...)`. `src/player/handle_packet.rs:42-52` — `if SETTINGS.load().server.enforce_sequence && server_sequence != client_sequence { self.close(...) }`. Default is `enforce_sequence = true` (`config/Config.toml:36-38`).
   - Suggested: on mismatch, ignore the packet (as the original does) rather than disconnect; consider accepting any of the last three ping-derived values.

2. **Character creation is not capped at max characters; wrong "full" reply code** — missing/inaccurate — impact high — confidence high
   - Original: `AC_NEW` re-checks all three slots and answers `CharacterReply_Full` (2); the preceding `AC_REQUEST` answers `CharacterReply_FullRequest` (3). `.verity/src/game/Packets.cpp:1573-1577`, `1609-1615`.
   - reoserv: `character_request` checks `num_of_characters >= max_characters` but replies `CharacterReply::Full` (2) instead of `FullRequest` (`src/player/player/handlers/character.rs:261-275`). More importantly `character_create` (`character.rs:37-153`) never re-checks the character count and the session id is not consumed, so a client can get one session via Character Request and then send Create repeatedly to exceed `max_characters`.
   - Suggested: re-check the count inside `character_create`, reply `Full` there (and `FullRequest` from `character_request`), and consume the session id.

3. **HDID bans and HDID init validation are absent; IP bans are exact-match** — missing/inaccurate — impact high — confidence high
   - Original: reads the hdid, refuses a mismatched length with the ban reply, and checks `banned->IsBanned(ip, hdid)`; `IsBanned` matches the first three IP octets (wildcards allowed) **or** the hdid. `.verity/src/game/Packets.cpp:7865-7876`; `.verity/src/game/Banned.cpp:116-165` — `if (hdid == entry->hdid) match = true; ... (entry->octet[3] == octet4 || entry->octet[3] > 255)`.
   - reoserv: the init handler never reads/uses the packet's hdid (`src/player/player/handlers/init.rs:26-69`), and the ban lookup is `WHERE ip = :ip` (`src/sql/get_ban_duration.sql:1-4`), i.e. exact IP only. The bans table has no hdid column and `create_ban.sql` stores only account/ip/duration.
   - Suggested: parse and store the init hdid, check bans by IP prefix and hdid, and store hdid in bans (as the original does).

4. **Character-creation range checks are incomplete** — inaccurate — impact medium — confidence high
   - Original 0.0.28: gender 0–1, hair style 1–20, hair colour 0–9, skin `< 4`, name length **4–12**. `.verity/src/game/Packets.cpp:1604-1608` — `if (gender < 0 || gender > 1 || hair_style < ... || skin >= CreateSkins(...) || character_name.Length() < 4) return false;`
   - reoserv: checks only hair colour `0..max_hair_color` and hair style `0..max_hair_style` (`src/player/player/handlers/character.rs:50-56`); gender and skin are never validated (`Character::from_creation` copies them straight through, `src/character.rs:145-155`). Name minimum is 3 (`src/settings.rs:235-240`) and `validate_character_name` only enforces that plus lowercase letters (`src/utils/validate_character_name.rs:3-6`).
   - Suggested: validate gender, skin and hair-style minimum (1 for 0.0.28), and raise the default minimum name length to 4.

5. **Server-full handling differs and blocks login** — inaccurate — impact medium — confidence high
   - Original: login never checks player count; the only "server full" test is at Welcome Request: `if (GetOnlineCount() > GetMaxPlayers())` with a reserved-IP bypass, sending `WelcomeCode_ServerBusy`. `.verity/src/game/Packets.cpp:1646-1654`.
   - reoserv: refuses at **login** with `player_count >= max_players` and closes the socket (`src/player/player/handlers/login.rs:61-72`; `reply_busy` closes at `login.rs:582-598`), and at character select uses `>=` with no reserved-IP/VIP bypass (`src/player/player/account/select_character.rs:49-63`). Counts include characters selected but not yet in game (`src/world/world.rs:210-212` → `character_count`).
   - Suggested: drop the login-stage check, use `>` at the welcome stage, and let reserved IPs/VIP accounts bypass (original semantics).

6. **Ping cadence and disconnect threshold differ** — inaccurate — impact medium — confidence high
   - Original: a ping every 20 s (`Game_Tick`, `.verity/src/game/Packets.cpp:124-126`) and removal only when `ping_timeout > 1`, i.e. after two unanswered pings (`Packets.cpp:10293-10301`). The pong resets the timer.
   - reoserv: `ping_rate = 60` seconds (default, `config/Config.toml:31`) and closes on the **first** missed pong (`src/player/player/ping.rs:16-21`, `src/player/player/tick.rs:10-15`).
   - Suggested: send pings every 20 s and allow one missed pong before disconnecting.

7. **Pub file splitting is not implemented** — missing — impact medium — confidence high
   - Original: Welcome Agree replies with the single requested record index, after checking `Count >= index`; map requests are range-checked. `.verity/src/game/Packets.cpp:2178-2220` — `EO_EncodeNumber(item_list_index, 1) + ...Strings[item_list_index - 1]`.
   - reoserv: ignores the requested `file_id` entirely and always sends the whole file labelled `file_id: 1`. `src/player/player/get_file.rs:123-186` (`// TODO: Pub splitting`).
   - Suggested: honour the requested part index and send only that part (or implement proper pub splitting).

8. **Init version check semantics differ** — inaccurate — impact medium — confidence high
   - Original: accepts only when **each** component is `>=` the server version, the magic byte is 112, and major `< 10`, else reply code 1. `.verity/src/game/Packets.cpp:7878-7909` — `major >= version_major && minor >= version_minor && patch >= version_patch && magic == 112`.
   - reoserv: lexicographic `min_version`/`max_version` compare and no magic/`major<10` check (`src/player/player/handlers/init.rs:71-149`). Thus 0.1.0 is accepted (original rejects) and 0.4.60 rejected (original accepts, per the verity ADAPTATIONS note).
   - Suggested: compare components individually against the server version, check magic 112, and keep the existing 0.3 gating as an adaptation.

9. **Reconnect / malformed-packet throttling is ineffective** — missing — impact medium — confidence high
   - Original: every connection adds a 12 s block per IP (localhost and reserved IPs bypass), and a bad init or bad packet length adds a 30 s block. `.verity/src/game/Logins.cpp:50-96`; `Packets.cpp:330-334`, `7916`.
   - reoserv: `connection_log` deletes the IP entry as soon as its last connection drops (`src/connection_log.rs:41-49`, called from `drop_player` `src/world/world/drop_player.rs:12`), so `ip_reconnect_limit` only throttles while a connection stays open. Failed init/length checks add no block.
   - Suggested: retain an IP's last-connect/reconnect block independently of open connections, and add a block for malformed init/length.

10. **Welcome SelectCharacter data hardcodes rescue/flood settings** — inaccurate — impact medium — confidence low/medium
    - Original: sends the configured rescue map/coords and the four configured flood rates, and sets the trailing byte to 250 only when the character is on `GetStartMap()`. `.verity/src/game/Packets.cpp:1771-1787`; defaults in `Settings.cpp:29-39`.
    - reoserv: hardcodes `rescue_map: 4`, `rescue_coords: 24,24`, flood rates `10,10,10,0` (`src/player/player/get_welcome_request_data.rs:42-50`) and derives `login_message_code` from `usage == 0` (`:82-85`) rather than the start map.
    - Suggested: use `SETTINGS.rescue.*`/flood-rate settings and reproduce the start-map condition.

11. **Character list ordering/limit not reproduced** — inaccurate — impact low — confidence high
    - Original query: `ORDER BY level DESC LIMIT 3` (`.verity/src/game/Packets.cpp:6296-6297`).
    - reoserv: `get_character_list.sql` has no `ORDER BY`/`LIMIT` (`src/sql/get_character_list.sql:1-17`), so the client sees database order and any extra rows.
    - Suggested: order by level descending and limit to 3.

12. **No upper bound on packet length** — improvement/missing — impact medium — confidence high
    - Original: closes on `packet_len < 3 || packet_len > 300` and on a receive buffer over 500 bytes, adding a login block. `.verity/src/game/Packets.cpp:319-335`.
    - reoserv: only rejects negative lengths, then allocates `vec![0u8; length]` (`src/player/packet_bus.rs:522-542`); no 300-byte cap.
    - Suggested: reject frames longer than the original's 300 bytes (and enforce the buffer cap) before dispatch.

13. **Extra per-connection login lockout** — inaccurate — impact low — confidence high
    - Original: wrong user/password only sends the reply; retries are unlimited. `.verity/src/game/Packets.cpp:6225-6242`.
    - reoserv: increments `login_attempts` on every attempt and closes after `max_login_attempts` (default 3) (`src/player/player/handlers/login.rs:83-89`, `165-170`; `config/Config.toml:34`). The counter is also not reset on successful login.
    - Suggested: keep the counter only if desired as a configurable extra; otherwise remove to match the original.

14. **Login account lookup is case-sensitive** — inaccurate — impact low — confidence medium
    - Original: `Db_SanitizeString` lowercases the login/account text before the query. `.verity/src/game/Mysqlcontrols.cpp:380-394`; `Packets.cpp:1405`.
    - reoserv: passes `request.username` unchanged to `account_exists`/`get_password_hash` (`src/player/player/handlers/login.rs:74`, `134-140`; `src/player/player/account/account_exists.rs:9`), while new accounts are stored lowercased.
    - Suggested: lowercase the submitted account name before lookup.

15. **Missing access/account locks and create cooldowns** — missing — impact low — confidence high
    - Original: `GetAccessLock` rejects logins; `GetAccountLock` rejects account requests/creates; a 6-second `account_create_cooldown` throttles account and character creates. `.verity/src/game/Packets.cpp:1392-1403`, `1433-1450`, `1591-1593`.
    - reoserv: no matches after grepping `access_lock`, `account_lock`, `cooldown` in `src/`.
    - Suggested: wire these settings into the login/account/character handlers.

16. **Boxed-in login rescue missing** — missing — impact low — confidence high
    - Original: on Welcome Request, if `CountOpenNeighbors` is false the character is moved to the rescue map/coords. `.verity/src/game/Packets.cpp:1668-1675`.
    - reoserv: only rescues when `map_id == 0` or the map is missing (`src/player/player/account/select_character.rs:92-112`).
    - Suggested: add the open-neighbour check and rescue redirect.

**Checked and matching:** init challenge/hash and OK reply layout; connection-accept validation of player id and both encryption multiples; login reply codes/order (wrong user, wrong password, OK, banned, already logged in, busy); ban reply code 3/4; session-id checks on character delete/entry; deletion ownership check; max characters default 3; welcome request fields (map rid/size, pub rids/counts, character/equipment/admin); enter-game welcome contents (join message + 8 news, weight, items, spells, nearby) and avatar broadcast; character-list field encoding; shutdown broadcast; ping answer resetting the timeout.

**Unresolved / lower confidence:** the exact encoded semantics of the trailing SelectCharacter byte (250 vs `LoginMessageCode`), eolib's `generate_sequence_start`/ping payload parity, and whether the [game] 0.3-level gating legitimately justifies the lexicographic version window.
