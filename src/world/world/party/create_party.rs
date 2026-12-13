use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{
        PacketAction, PacketFamily,
        server::{PartyCreateServerPacket, PartyMember},
    },
};

use crate::world::Party;

use super::super::World;

impl World {
    pub fn create_party(&mut self, leader_id: i32, member_id: i32) {
        let (leader, leader_profile) = match self.players.get(&leader_id) {
            Some(entry) => match &entry.profile {
                Some(profile) => (entry.handle.clone(), profile.clone()),
                None => return,
            },
            None => return,
        };

        let (member, member_profile) = match self.players.get(&member_id) {
            Some(entry) => match &entry.profile {
                Some(profile) => (entry.handle.clone(), profile.clone()),
                None => return,
            },
            None => return,
        };

        self.parties.push(Party::new(leader_id, member_id));
        self.rebuild_party_cache();

        let packet = PartyCreateServerPacket {
            members: vec![
                PartyMember {
                    player_id: leader_id,
                    leader: true,
                    level: leader_profile.level,
                    hp_percentage: leader_profile.get_hp_percentage(),
                    name: leader_profile.name,
                },
                PartyMember {
                    player_id: member_id,
                    leader: false,
                    level: member_profile.level,
                    hp_percentage: member_profile.get_hp_percentage(),
                    name: member_profile.name,
                },
            ],
        };

        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Error serializing PartyCreateServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();

        leader.send_buf(PacketAction::Create, PacketFamily::Party, buf.clone());
        member.send_buf(PacketAction::Create, PacketFamily::Party, buf);
    }
}
