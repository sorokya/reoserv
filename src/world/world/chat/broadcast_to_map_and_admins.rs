use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::{
        AdminLevel,
        net::{PacketAction, PacketFamily, server::TalkServerServerPacket},
    },
};

use crate::{SETTINGS, settings::NoticeScope};

use super::super::World;

impl World {
    /// Sends a moderation notice to the victim's map and to every admin anywhere,
    /// as the original's `Server_BroadcastToMapAndAdmins` does.
    pub fn broadcast_to_map_and_admins(&self, map_id: Option<i32>, message: &str) {
        let packet = TalkServerServerPacket {
            message: message.to_string(),
        };
        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Failed to serialize TalkServerServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();
        for entry in self.players.values() {
            let Some(profile) = &entry.profile else {
                continue;
            };

            let on_map = map_id.is_some_and(|map_id| profile.map_id == map_id);
            let is_admin = i32::from(profile.admin_level) > i32::from(AdminLevel::Player);

            if on_map || is_admin {
                entry
                    .handle
                    .send_buf(PacketAction::Server, PacketFamily::Talk, buf.clone());
            }
        }
    }

    /// Sends a kick, ban, freeze or unfreeze notice where `admin.notice_scope`
    /// says: the original's victim map plus admins, or the server as before.
    pub fn broadcast_moderation_notice(&self, map_id: Option<i32>, message: &str) {
        match SETTINGS.load().admin.notice_scope {
            NoticeScope::MapAndAdmins => self.broadcast_to_map_and_admins(map_id, message),
            NoticeScope::Global => self.broadcast_server_message(message),
        }
    }
}
