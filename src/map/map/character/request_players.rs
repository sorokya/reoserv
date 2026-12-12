use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{NearbyInfo, RangeReplyServerPacket},
};

use crate::{
    character::Character,
    utils::{MAX_NEARBY_CHARACTERS, take_nearest},
};

use super::super::Map;

impl Map {
    pub fn request_players(&self, player_id: i32, player_ids: Vec<i32>) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let player = match character.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        let nearby_characters: Vec<&Character> = self
            .characters
            .iter()
            .filter_map(|(index, character)| {
                if !character.hidden && player_ids.contains(index) {
                    Some(character)
                } else {
                    None
                }
            })
            .collect();

        let nearby_characters = take_nearest(
            &character.coords,
            nearby_characters,
            MAX_NEARBY_CHARACTERS,
            |character| character.coords,
            |character| character.player_id == Some(player_id),
        )
        .into_iter()
        .map(|character| character.to_map_info())
        .collect();

        player.send(
            PacketAction::Reply,
            PacketFamily::Range,
            &RangeReplyServerPacket {
                nearby: NearbyInfo {
                    characters: nearby_characters,
                    ..Default::default()
                },
            },
        );
    }
}
