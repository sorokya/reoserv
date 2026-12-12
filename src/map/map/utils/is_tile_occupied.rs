use eolib::protocol::Coords;

use super::super::Map;

impl Map {
    pub fn is_tile_occupied(&self, coords: &Coords) -> bool {
        let mut player_ids = Vec::new();
        self.nearby_character_ids(coords, 0, &mut player_ids);

        player_ids.iter().any(|player_id| {
            self.characters
                .get(player_id)
                .is_some_and(|character| !character.hidden && character.coords == *coords)
        }) || self
            .npcs
            .iter()
            .any(|npc| npc.alive && npc.coords == *coords)
    }

    /// Whether any character (hidden ones included) stands on `coords`, looked up
    /// through the spatial grid.
    pub fn is_player_at(&self, coords: &Coords) -> bool {
        let mut player_ids = Vec::new();
        self.nearby_character_ids(coords, 0, &mut player_ids);

        player_ids.iter().any(|player_id| {
            self.characters
                .get(player_id)
                .is_some_and(|character| character.coords == *coords)
        })
    }
}
