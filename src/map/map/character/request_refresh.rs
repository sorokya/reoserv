use eolib::protocol::net::{
    PacketAction, PacketFamily,
    server::{NearbyInfo, RefreshReplyServerPacket},
};

use crate::{
    SETTINGS,
    character::Character,
    deep::{BossPingServerPacket, FAMILY_BOSS},
    map::QUERY_RADIUS,
    utils::{MAX_NEARBY_CHARACTERS, in_client_range, take_nearest},
};

use super::super::Map;

impl Map {
    pub fn request_refresh(&self, player_id: i32) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let player = match character.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        let send_hidden_players = SETTINGS.load().map.send_hidden_players;

        let mut player_ids = Vec::new();
        self.nearby_character_ids(&character.coords, QUERY_RADIUS, &mut player_ids);

        let nearby_characters: Vec<&Character> = player_ids
            .iter()
            .filter_map(|id| {
                let other = self.characters.get(id)?;

                if (send_hidden_players || !other.hidden || *id == player_id)
                    && in_client_range(&character.coords, &other.coords)
                {
                    Some(other)
                } else {
                    None
                }
            })
            .collect();

        let nearby_characters = take_nearest(
            &character.coords,
            nearby_characters,
            MAX_NEARBY_CHARACTERS,
            |other| other.coords,
            |other| other.player_id == Some(player_id),
        )
        .into_iter()
        .map(|other| other.to_map_info())
        .collect();

        player.send(
            PacketAction::Reply,
            PacketFamily::Refresh,
            &RefreshReplyServerPacket {
                nearby: NearbyInfo {
                    characters: nearby_characters,
                    npcs: self
                        .npcs
                        .iter()
                        .filter_map(|npc| {
                            if npc.alive && in_client_range(&character.coords, &npc.coords) {
                                Some(npc.to_map_info())
                            } else {
                                None
                            }
                        })
                        .collect(),
                    items: self
                        .items
                        .iter()
                        .filter_map(|item| {
                            if in_client_range(&character.coords, &item.coords) {
                                Some(item.to_map_info())
                            } else {
                                None
                            }
                        })
                        .collect(),
                },
            },
        );

        if character.is_deep {
            for npc in self.npcs.iter().filter(|npc| {
                npc.alive && npc.boss && in_client_range(&character.coords, &npc.coords)
            }) {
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
