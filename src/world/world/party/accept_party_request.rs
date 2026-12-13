use eolib::protocol::net::PartyRequestType;

use crate::player::PartyRequest;

use super::super::World;

impl World {
    pub fn accept_party_request(
        &mut self,
        player_id: i32,
        target_player_id: i32,
        request_type: PartyRequestType,
    ) {
        let party_request = match self.players.get(&player_id) {
            Some(entry) => entry.party_request,
            None => return,
        };

        match party_request {
            PartyRequest::Invite(actual_player_id) => {
                if request_type != PartyRequestType::Invite || actual_player_id != target_player_id
                {
                    return;
                }

                if self.player_in_party(actual_player_id) {
                    self.join_party(player_id, actual_player_id);
                } else {
                    self.create_party(actual_player_id, player_id);
                }
            }
            PartyRequest::Join(actual_player_id) => {
                if request_type != PartyRequestType::Join || actual_player_id != target_player_id {
                    return;
                }

                if self.player_in_party(player_id) {
                    self.join_party(actual_player_id, player_id);
                } else {
                    self.create_party(player_id, actual_player_id);
                }
            }
            _ => {}
        }
    }
}
