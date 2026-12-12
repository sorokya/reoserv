use eolib::{
    data::{EoSerialize, EoWriter},
    protocol::net::{
        PacketAction, PacketFamily,
        server::{PartyAddServerPacket, PartyCreateServerPacket, PartyMember},
    },
};

use super::super::World;

impl World {
    pub fn join_party(&mut self, player_id: i32, party_member_id: i32) {
        let player = match self.players.get(&player_id) {
            Some(entry) => entry.handle.clone(),
            None => return,
        };

        let party = match self
            .parties
            .iter_mut()
            .find(|p| p.members.contains(&party_member_id))
        {
            Some(party) => party,
            None => return,
        };

        party.members.push(player_id);
        self.rebuild_party_cache();

        let profile = match self
            .players
            .get(&player_id)
            .and_then(|entry| entry.profile.as_ref())
        {
            Some(profile) => profile.clone(),
            None => return,
        };

        let packet = PartyAddServerPacket {
            member: PartyMember {
                player_id,
                leader: false,
                level: profile.level,
                hp_percentage: profile.get_hp_percentage(),
                name: profile.name,
            },
        };

        let mut writer = EoWriter::new();

        if let Err(e) = packet.serialize(&mut writer) {
            tracing::error!("Error serializing PartyAddServerPacket: {}", e);
            return;
        }

        let buf = writer.to_byte_array();

        let party = match self
            .parties
            .iter()
            .find(|p| p.members.contains(&party_member_id))
        {
            Some(party) => party,
            None => return,
        };

        for member_id in &party.members {
            if *member_id == player_id {
                continue;
            }

            let member = match self.players.get(member_id) {
                Some(member) => member,
                None => continue,
            };

            member
                .handle
                .send_buf(PacketAction::Add, PacketFamily::Party, buf.clone());
        }

        player.send(
            PacketAction::Create,
            PacketFamily::Party,
            &PartyCreateServerPacket {
                members: self.get_party_members(party),
            },
        );
    }
}
