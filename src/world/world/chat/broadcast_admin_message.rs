use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        AdminLevel,
        net::{PacketAction, PacketFamily, server::TalkAdminServerPacket},
    },
};

use super::super::World;

impl World {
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
