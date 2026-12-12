use eolib::protocol::net::server::PartyMember;

use crate::world::Party;

use super::super::World;

impl World {
    pub fn get_party_members(&self, party: &Party) -> Vec<PartyMember> {
        let mut members = Vec::new();
        let leader_id = party.leader;

        for member_id in &party.members {
            let profile = match self
                .players
                .get(member_id)
                .and_then(|entry| entry.profile.as_ref())
            {
                Some(profile) => profile,
                None => continue,
            };

            members.push(PartyMember {
                player_id: *member_id,
                leader: *member_id == leader_id,
                level: profile.level,
                hp_percentage: profile.get_hp_percentage(),
                name: profile.name.clone(),
            });
        }

        members
    }
}
