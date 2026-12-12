use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{PacketAction, PacketFamily, server::TalkAnnounceServerPacket},
};

use super::super::World;

impl World {
    pub fn broadcast_announcement(&self, name: &str, message: &str) {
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
