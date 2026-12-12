use eolib::protocol::{
    Direction,
    net::{
        PacketAction, PacketFamily,
        server::{FacePlayerServerPacket, SitState},
    },
};

use super::super::Map;

impl Map {
    pub fn face(&mut self, player_id: i32, direction: Direction) {
        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if character.sit_state != SitState::Stand {
            return;
        }

        character.direction = direction;

        if character.hidden {
            return;
        }

        self.send_packet_near_player(
            player_id,
            PacketAction::Player,
            PacketFamily::Face,
            &FacePlayerServerPacket {
                player_id,
                direction,
            },
        );
    }
}
