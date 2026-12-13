use eolib::protocol::Coords;

use crate::character::Character;

use super::super::Map;

/// Mutators that keep `Map.characters` and the spatial index in sync.
///
/// Every code path that adds a character, removes one, or changes its coords
/// should go through these helpers instead of touching the map directly.
impl Map {
    pub(crate) fn insert_character(&mut self, player_id: i32, character: Character) {
        self.spatial_grid.insert(player_id, &character.coords);
        self.characters.insert(player_id, character);
    }

    pub(crate) fn remove_character(&mut self, player_id: i32) -> Option<Character> {
        self.spatial_grid.remove(player_id);
        self.characters.remove(&player_id)
    }

    pub(crate) fn set_character_coords(&mut self, player_id: i32, coords: Coords) {
        let Some(character) = self.characters.get_mut(&player_id) else {
            return;
        };

        character.coords = coords;

        // Re-borrow so the character mutation above is not held across the
        // grid update.
        self.spatial_grid.move_to(player_id, &coords);
    }

    /// Fills `out` with the ids of characters in cells that intersect the
    /// square of `radius` around `coords`.
    ///
    /// The result is a superset; callers must still apply the exact
    /// `in_range` / `in_client_range` predicate.
    pub(crate) fn nearby_character_ids(&self, coords: &Coords, radius: i32, out: &mut Vec<i32>) {
        self.spatial_grid.query(coords, radius, out);
    }
}
