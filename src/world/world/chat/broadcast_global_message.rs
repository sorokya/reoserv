use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{PacketAction, PacketFamily, server::TalkMsgServerPacket},
};

use crate::{LANG, SETTINGS, player::ClientState};

use super::super::World;

impl World {
    /// Broadcasts a global chat message on behalf of the player with the given player id.
    pub fn broadcast_global_message_from_player(&self, player_id: i32, message: &str) {
        let profile = match self
            .players
            .get(&player_id)
            .and_then(|entry| entry.profile.as_ref())
        {
            Some(profile) => profile,
            None => return,
        };

        if SETTINGS.load().jail.map == profile.map_id {
            return;
        }

        self.broadcast_global_message(player_id, &profile.name, message);
    }

    pub fn broadcast_global_message(&self, player_id: i32, name: &str, message: &str) {
        let player = match self.players.get(&player_id) {
            Some(entry) => &entry.handle,
            None => return,
        };

        if self.global_locked {
            player.send(
                PacketAction::Msg,
                PacketFamily::Talk,
                &TalkMsgServerPacket {
                    player_name: "Server".to_string(),
                    message: LANG.load().global_locked.to_owned(),
                },
            );
            return;
        }

        let packet = TalkMsgServerPacket {
            player_name: name.to_string(),
            message: message.to_string(),
        };

        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize TalkMsgServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();
        for (other_player_id, entry) in self.players.iter() {
            if entry.state == ClientState::InGame && player_id != *other_player_id {
                entry
                    .handle
                    .send_buf(PacketAction::Msg, PacketFamily::Talk, buf.clone());
            }
        }
    }
}
