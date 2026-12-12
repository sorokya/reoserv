use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        AdminLevel,
        net::{PacketAction, PacketFamily, server::TalkAnnounceServerPacket},
    },
};

use super::super::World;

impl World {
    /// Broadcasts an announcement on behalf of the player with the given player id.
    pub fn broadcast_announcement_from_player(&self, player_id: i32, message: &str) {
        let profile = match self
            .players
            .get(&player_id)
            .and_then(|entry| entry.profile.as_ref())
        {
            Some(profile) => profile,
            None => return,
        };

        if !profile.has_admin_level_at_least(AdminLevel::Guardian) {
            return;
        }

        self.broadcast_announcement(&profile.name, message);
    }

    pub fn broadcast_announcement(&self, name: &str, message: &str) {
        if self.global_locked {
            return;
        }

        let packet = TalkAnnounceServerPacket {
            player_name: name.to_string(),
            message: message.to_string(),
        };
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize TalkAnnounceServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();
        for entry in self.players.values() {
            if let Some(profile) = &entry.profile
                && profile.name != name
            {
                entry
                    .handle
                    .send_buf(PacketAction::Announce, PacketFamily::Talk, buf.clone());
            }
        }
    }
}
