use std::collections::HashMap;

use crate::{character::Character, world::PlayerProfile};

use super::super::Map;

impl Map {
    pub fn timed_profile_sync(&mut self) {
        let updates = diff_profiles(&self.characters, &mut self.profile_cache, self.id);

        for (player_id, profile) in updates {
            self.world.update_player_profile(player_id, profile);
        }
    }
}

/// Compares every character currently on the map with the last profile sent to the world and
/// returns only the profiles that changed. The supplied cache is updated in place.
pub(crate) fn diff_profiles(
    characters: &HashMap<i32, Character>,
    cache: &mut HashMap<i32, PlayerProfile>,
    map_id: i32,
) -> Vec<(i32, PlayerProfile)> {
    cache.retain(|player_id, _| characters.contains_key(player_id));

    let mut updates = Vec::new();

    for (player_id, character) in characters {
        let profile = PlayerProfile::from_character(character, map_id);

        if cache.get(player_id) != Some(&profile) {
            cache.insert(*player_id, profile.clone());
            updates.push((*player_id, profile));
        }
    }

    updates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(id: i32, name: &str, hp: i32) -> Character {
        Character {
            id,
            name: name.to_string(),
            hp,
            max_hp: 100,
            ..Default::default()
        }
    }

    #[test]
    fn only_changed_profiles_are_emitted() {
        let mut characters = HashMap::new();
        characters.insert(1, character(10, "alice", 100));
        characters.insert(2, character(20, "bob", 80));

        let mut cache = HashMap::new();

        let first = diff_profiles(&characters, &mut cache, 5);
        assert_eq!(first.len(), 2);
        assert_eq!(cache.len(), 2);

        let unchanged = diff_profiles(&characters, &mut cache, 5);
        assert!(unchanged.is_empty());

        characters.get_mut(&1).unwrap().hp = 50;
        let hp_changed = diff_profiles(&characters, &mut cache, 5);
        assert_eq!(hp_changed.len(), 1);
        assert_eq!(hp_changed[0].0, 1);
        assert_eq!(hp_changed[0].1.hp, 50);

        characters.get_mut(&2).unwrap().name = "robert".to_string();
        let renamed = diff_profiles(&characters, &mut cache, 5);
        assert_eq!(renamed.len(), 1);
        assert_eq!(renamed[0].0, 2);
        assert_eq!(renamed[0].1.name, "robert");

        characters.remove(&2);
        let removed = diff_profiles(&characters, &mut cache, 5);
        assert!(removed.is_empty());
        assert!(!cache.contains_key(&2));
    }
}
