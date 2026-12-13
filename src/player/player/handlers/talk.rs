use eolib::{
    data::{EoReader, EoSerialize},
    protocol::{
        AdminLevel,
        net::{
            PacketAction,
            client::{
                TalkAdminClientPacket, TalkAnnounceClientPacket, TalkMsgClientPacket,
                TalkOpenClientPacket, TalkReportClientPacket, TalkRequestClientPacket,
                TalkTellClientPacket,
            },
        },
    },
};

use crate::SETTINGS;

use super::{
    super::Player,
    handle_command::handle_command,
    handle_player_command::{PlayerCommandResult, handle_player_command},
};

/// Cuts a message to `max_length` characters without splitting a UTF-8 sequence.
fn truncate_message(message: &str, max_length: usize) -> String {
    if max_length == 0 {
        return message.to_string();
    }

    match message.char_indices().nth(max_length) {
        Some((index, _)) => message[..index].to_string(),
        None => message.to_string(),
    }
}

impl Player {
    fn truncate_chat(&self, message: &str) -> String {
        truncate_message(message, SETTINGS.load().chat.max_length)
    }

    fn spend_local_chat_budget(&mut self) -> bool {
        self.local_chat_budget
            .try_spend(SETTINGS.load().chat.local_budget)
    }

    fn spend_global_chat_budget(&mut self) -> bool {
        self.global_chat_budget
            .try_spend(SETTINGS.load().chat.global_budget)
    }

    fn talk_admin(&mut self, reader: EoReader) {
        let admin = match TalkAdminClientPacket::deserialize(&reader) {
            Ok(admin) => admin,
            Err(e) => {
                tracing::error!("Error deserializing TalkAdminClientPacket {}", e);
                return;
            }
        };

        if self.map.is_none() {
            return;
        }

        let message = self.truncate_chat(&admin.message);
        self.world
            .broadcast_admin_message_from_player(self.id, message);
    }

    fn talk_announce(&mut self, reader: EoReader) {
        let announce = match TalkAnnounceClientPacket::deserialize(&reader) {
            Ok(announce) => announce,
            Err(e) => {
                tracing::error!("Error deserializing TalkAnnounceClientPacket {}", e);
                return;
            }
        };

        if self.map.is_none() {
            return;
        }

        let message = self.truncate_chat(&announce.message);
        self.world
            .broadcast_announcement_from_player(self.id, message);
    }

    fn talk_msg(&mut self, reader: EoReader) {
        let msg = match TalkMsgClientPacket::deserialize(&reader) {
            Ok(msg) => msg,
            Err(e) => {
                tracing::error!("Error deserializing TalkMsgClientPacket {}", e);
                return;
            }
        };

        let (message, ascii_only) = {
            let settings = SETTINGS.load();
            (
                truncate_message(&msg.message, settings.chat.max_length),
                settings.chat.global_ascii_only,
            )
        };

        if self.map.is_none() {
            return;
        }

        if ascii_only && !message.is_ascii() {
            return;
        }

        if !self.spend_global_chat_budget() {
            return;
        }

        self.world
            .broadcast_global_message_from_player(self.id, message);
    }

    fn talk_report(&mut self, reader: EoReader) {
        let report = match TalkReportClientPacket::deserialize(&reader) {
            Ok(report) => report,
            Err(e) => {
                tracing::error!("Error deserializing TalkReportClientPacket {}", e);
                return;
            }
        };

        let map = match &self.map {
            Some(map) => map.to_owned(),
            None => return,
        };

        let world = self.world.to_owned();

        let player_id = self.id;

        // The original cuts the text before parsing commands. Commands it runs don't
        // spend the talk budget, but anything that ends up as chat does (a player's
        // "$hi" or an unknown "#word" included). Which `$`/`#` messages are real
        // commands is only known later, so every message spends a token if one is
        // left: commands still run on an empty budget, while chat needs the token.
        let message = self.truncate_chat(&report.message);
        let is_command = message.starts_with('$') || message.starts_with('#');
        let may_chat = self.spend_local_chat_budget();
        if !is_command && !may_chat {
            return;
        }

        tokio::spawn(async move {
            // Admin commands need the full character (coords, map id, name, ...), so only
            // fetch it for `$` messages. Plain chat and `#` player commands do not.
            if let Some(command) = message.strip_prefix('$') {
                let args: Vec<&str> = command.split_whitespace().collect();
                if !args.is_empty() {
                    let character = match map.get_character(player_id).await {
                        Ok(Some(character)) => character,
                        Ok(None) => return,
                        Err(e) => {
                            tracing::warn!("Failed to get character: {}", e);
                            return;
                        }
                    };

                    if character.admin_level != AdminLevel::Player {
                        let player = match world.get_player(player_id).await {
                            Ok(Some(player)) => player,
                            Ok(None) => return,
                            Err(e) => {
                                tracing::warn!("Failed to get player: {}", e);
                                return;
                            }
                        };

                        handle_command(args.as_slice(), &character, player, world).await;
                        return;
                    }
                }
            }

            if let Some(command) = message.strip_prefix('#') {
                let args: Vec<&str> = command.split_whitespace().collect();
                if !args.is_empty() {
                    let player = match world.get_player(player_id).await {
                        Ok(Some(player)) => player,
                        Ok(None) => return,
                        Err(e) => {
                            tracing::warn!("Failed to get player: {}", e);
                            return;
                        }
                    };

                    if handle_player_command(player_id, args.as_slice(), &player, &map, &world)
                        .await
                        == PlayerCommandResult::NotFound
                        && may_chat
                    {
                        map.send_chat_message(player_id, message);
                    }
                    return;
                }
            }

            if may_chat {
                map.send_chat_message(player_id, message);
            }
        });
    }

    fn talk_tell(&mut self, reader: EoReader) {
        let tell = match TalkTellClientPacket::deserialize(&reader) {
            Ok(tell) => tell,
            Err(e) => {
                tracing::error!("Error deserializing TalkTellClientPacket {}", e);
                return;
            }
        };

        let message = self.truncate_chat(&tell.message);
        self.world.send_private_message(self.id, tell.name, message);
    }

    fn talk_open(&mut self, reader: EoReader) {
        let open = match TalkOpenClientPacket::deserialize(&reader) {
            Ok(open) => open,
            Err(e) => {
                tracing::error!("Error deserializing TalkOpenClientPacket {}", e);
                return;
            }
        };

        let message = self.truncate_chat(&open.message);
        self.world.broadcast_party_message(self.id, message);
    }

    fn talk_request(&mut self, reader: EoReader) {
        let request = match TalkRequestClientPacket::deserialize(&reader) {
            Ok(request) => request,
            Err(e) => {
                tracing::error!("Error deserializing TalkRequestClientPacket {}", e);
                return;
            }
        };

        if self.map.is_none() {
            return;
        }

        let message = self.truncate_chat(&request.message);
        self.world
            .broadcast_guild_message_from_player(self.id, message);
    }

    pub fn handle_talk(&mut self, action: PacketAction, reader: EoReader) {
        match action {
            PacketAction::Admin => self.talk_admin(reader),
            PacketAction::Announce => self.talk_announce(reader),
            PacketAction::Msg => self.talk_msg(reader),
            PacketAction::Report => self.talk_report(reader),
            PacketAction::Tell => self.talk_tell(reader),
            PacketAction::Open => self.talk_open(reader),
            PacketAction::Request => self.talk_request(reader),
            _ => tracing::error!("Unhandled packet Talk_{:?}", action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_short_message_is_unchanged() {
        assert_eq!(truncate_message("hello", 128), "hello");
    }

    #[test]
    fn truncate_cuts_to_character_count() {
        assert_eq!(truncate_message("abcdef", 3), "abc");
    }

    #[test]
    fn truncate_does_not_split_utf8() {
        assert_eq!(truncate_message("aébc", 2), "aé");
    }

    #[test]
    fn truncate_zero_disables_the_cap() {
        let message = "a".repeat(300);
        assert_eq!(truncate_message(&message, 0), message);
    }
}
