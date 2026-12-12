use eolib::protocol::{
    Coords, Direction,
    map::MapTileSpec,
    net::{
        PacketAction, PacketFamily,
        server::{ChairPlayerServerPacket, ChairReplyServerPacket, SitState},
    },
};

use crate::utils::get_distance;

use super::super::Map;

impl Map {
    pub fn sit_chair(&mut self, player_id: i32, coords: Coords) {
        if self.is_tile_occupied(&coords) {
            return;
        }

        let tile = match self.get_tile(&coords) {
            Some(tile) => tile,
            None => return,
        };

        let (current_coords, sit_state, hidden, player) = match self.characters.get(&player_id) {
            Some(character) => (
                character.coords,
                character.sit_state,
                character.hidden,
                character.player.clone(),
            ),
            None => {
                tracing::error!("Failed to get character {}", player_id);
                return;
            }
        };

        if sit_state != SitState::Stand {
            return;
        }

        if get_distance(&current_coords, &coords) > 1 {
            return;
        }

        let direction = match tile {
            MapTileSpec::ChairDown
                if current_coords.y - 1 == coords.y && current_coords.x == coords.x =>
            {
                Direction::Down
            }
            MapTileSpec::ChairUp
                if current_coords.y + 1 == coords.y && current_coords.x == coords.x =>
            {
                Direction::Up
            }
            MapTileSpec::ChairRight
                if current_coords.y == coords.y && current_coords.x - 1 == coords.x =>
            {
                Direction::Right
            }
            MapTileSpec::ChairLeft
                if current_coords.y == coords.y && current_coords.x + 1 == coords.x =>
            {
                Direction::Left
            }
            MapTileSpec::ChairUpLeft
                if current_coords.y + 1 == coords.y && current_coords.x == coords.x =>
            {
                Direction::Up
            }
            MapTileSpec::ChairUpLeft
                if current_coords.y == coords.y && current_coords.x + 1 == coords.x =>
            {
                Direction::Left
            }
            MapTileSpec::ChairDownRight
                if current_coords.y - 1 == coords.y && current_coords.x == coords.x =>
            {
                Direction::Down
            }
            MapTileSpec::ChairDownRight
                if current_coords.y == coords.y && current_coords.x - 1 == coords.x =>
            {
                Direction::Right
            }
            MapTileSpec::ChairAll => {
                if current_coords.y - 1 == coords.y && current_coords.x == coords.x {
                    Direction::Down
                } else if current_coords.y + 1 == coords.y && current_coords.x == coords.x {
                    Direction::Up
                } else if current_coords.y == coords.y && current_coords.x - 1 == coords.x {
                    Direction::Right
                } else if current_coords.y == coords.y && current_coords.x + 1 == coords.x {
                    Direction::Left
                } else {
                    return;
                }
            }
            _ => return,
        };

        if let Some(character) = self.characters.get_mut(&player_id) {
            character.direction = direction;
            character.sit_state = SitState::Chair;
        }

        self.set_character_coords(player_id, coords);

        if let Some(player) = player.as_ref() {
            player.send(
                PacketAction::Reply,
                PacketFamily::Chair,
                &ChairReplyServerPacket {
                    player_id,
                    coords,
                    direction,
                },
            );
        }

        if !hidden {
            self.send_packet_near_player(
                player_id,
                PacketAction::Player,
                PacketFamily::Chair,
                &ChairPlayerServerPacket {
                    player_id,
                    coords,
                    direction,
                },
            );
        }
    }
}
