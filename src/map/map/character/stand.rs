use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{ChairCloseServerPacket, ChairRemoveServerPacket, SitCloseServerPacket, SitState},
};

use crate::utils::get_next_coords;

use super::super::Map;

impl Map {
    pub fn stand(&mut self, player_id: i32) {
        let (sit_state, coords, direction, hidden, player) = match self.characters.get(&player_id) {
            Some(character) => (
                character.sit_state,
                character.coords,
                character.direction,
                character.hidden,
                character.player.clone(),
            ),
            None => {
                tracing::error!("Failed to get character {}", player_id);
                return;
            }
        };

        match sit_state {
            SitState::Floor => {
                if let Some(character) = self.characters.get_mut(&player_id) {
                    character.sit_state = SitState::Stand;
                }

                let reply = SitCloseServerPacket { player_id, coords };

                if let Some(player) = player.as_ref() {
                    player.send(PacketAction::Close, PacketFamily::Sit, &reply);
                }

                if !hidden {
                    self.send_packet_near_player(
                        player_id,
                        PacketAction::Remove,
                        PacketFamily::Sit,
                        &reply,
                    );
                }
            }
            SitState::Chair => {
                if let Some(character) = self.characters.get_mut(&player_id) {
                    character.sit_state = SitState::Stand;
                }

                let coords = get_next_coords(&coords, direction, self.file.width, self.file.height);
                self.set_character_coords(player_id, coords);

                let packet = ChairCloseServerPacket { player_id, coords };

                if let Some(player) = player.as_ref() {
                    player.send(PacketAction::Close, PacketFamily::Chair, &packet);
                }

                if !hidden {
                    self.send_packet_near_player(
                        player_id,
                        PacketAction::Remove,
                        PacketFamily::Chair,
                        &ChairRemoveServerPacket { player_id, coords },
                    );
                }
            }
            _ => {}
        }
    }
}
