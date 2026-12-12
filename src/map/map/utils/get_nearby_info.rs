use eolib::protocol::net::server::NearbyInfo;
use tokio::sync::oneshot;

use crate::{
    SETTINGS,
    character::Character,
    map::QUERY_RADIUS,
    utils::{MAX_NEARBY_CHARACTERS, in_client_range, take_nearest},
};

use super::super::Map;

impl Map {
    pub fn get_nearby_info(&self, player_id: i32, respond_to: oneshot::Sender<NearbyInfo>) {
        let target = self.characters.get(&player_id).unwrap();
        let mut nearby_items = Vec::new();
        let mut nearby_npcs = Vec::new();
        let mut nearby_characters: Vec<&Character> = Vec::new();
        for item in self.items.iter() {
            if in_client_range(&target.coords, &item.coords) {
                nearby_items.push(item.to_map_info());
            }
        }
        for npc in self.npcs.iter() {
            if npc.alive && in_client_range(&target.coords, &npc.coords) {
                nearby_npcs.push(npc.to_map_info());
            }
        }
        let mut player_ids = Vec::new();
        self.nearby_character_ids(&target.coords, QUERY_RADIUS, &mut player_ids);

        let send_hidden_players = SETTINGS.load().map.send_hidden_players;

        for character in player_ids.iter().filter_map(|id| self.characters.get(id)) {
            if player_id == character.player_id.unwrap()
                || ((send_hidden_players || !character.hidden)
                    && in_client_range(&target.coords, &character.coords))
            {
                nearby_characters.push(character);
            }
        }
        let nearby_characters = take_nearest(
            &target.coords,
            nearby_characters,
            MAX_NEARBY_CHARACTERS,
            |character| character.coords,
            |character| character.player_id == Some(player_id),
        )
        .into_iter()
        .map(|character| character.to_map_info())
        .collect();
        let _ = respond_to.send(NearbyInfo {
            items: nearby_items,
            npcs: nearby_npcs,
            characters: nearby_characters,
        });
    }
}
