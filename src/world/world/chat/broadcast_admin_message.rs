use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        AdminLevel,
        net::{PacketAction, PacketFamily, server::TalkAdminServerPacket},
    },
};

use super::super::World;

impl World {
    /// Broadcasts an admin chat message on behalf of the player with the given player id.
    ///
    /// The name and admin level are read from the world's player directory, so callers no
    /// longer need a full character clone from the map actor.
    pub fn broadcast_admin_message_from_player(&self, player_id: i32, message: &str) {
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

        self.broadcast_admin_message(&profile.name, message);
    }

    pub fn broadcast_admin_message(&self, name: &str, message: &str) {
        let packet = TalkAdminServerPacket {
            player_name: name.to_string(),
            message: message.to_string(),
        };
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize TalkAdminServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();
        for entry in self.players.values() {
            if let Some(profile) = &entry.profile
                && profile.name != name
                && i32::from(profile.admin_level) >= i32::from(AdminLevel::Guardian)
            {
                entry
                    .handle
                    .send_buf(PacketAction::Admin, PacketFamily::Talk, buf.clone());
            }
        }
    }
}
