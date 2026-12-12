use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{NearbyInfo, RangeReplyServerPacket},
};

use crate::{
    SETTINGS,
    character::Character,
    deep::{BossPingServerPacket, FAMILY_BOSS},
    map::QUERY_RADIUS,
    utils::{MAX_NEARBY_CHARACTERS, take_nearest},
};

use super::super::Map;

impl Map {
    pub fn request_players_and_npcs(
        &self,
        player_id: i32,
        player_ids: Vec<i32>,
        npc_indexes: Vec<i32>,
    ) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let player = match character.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        let send_hidden_players = SETTINGS.load().map.send_hidden_players;

        let mut nearby_ids = Vec::new();
        self.nearby_character_ids(&character.coords, QUERY_RADIUS, &mut nearby_ids);

        let nearby_characters: Vec<&Character> = nearby_ids
            .iter()
            .filter_map(|index| {
                let character = self.characters.get(index)?;

                if (send_hidden_players || !character.hidden) && player_ids.contains(index) {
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
                    npcs: self
                        .npcs
                        .iter()
                        .filter_map(|npc| {
                            if npc.alive && npc_indexes.contains(&npc.index) {
                                Some(npc.to_map_info())
                            } else {
                                None
                            }
                        })
                        .collect(),
                    ..Default::default()
                },
            },
        );

        if character.is_deep {
            for npc in self
                .npcs
                .iter()
                .filter(|npc| npc.alive && npc.boss && npc_indexes.contains(&npc.index))
            {
                player.send(
                    PacketAction::Ping,
                    PacketFamily::Unrecognized(FAMILY_BOSS),
                    &BossPingServerPacket {
                        npc_index: npc.index,
                        npc_id: npc.id,
                        hp: npc.hp,
                        hp_percentage: npc.get_hp_percentage(),
                        killed: false,
                    },
                );
            }
        }
    }
}
