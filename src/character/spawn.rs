use eolib::protocol::Coords;

use crate::SETTINGS;

use super::Character;

const START_MAP_MAX_LEVEL: i32 = 3;

// The original respawns anyone up to level 3 on the start map.
pub fn respawns_at_start(level: i32) -> bool {
    level <= START_MAP_MAX_LEVEL
}

// The original uses an inn's alternate spawn once the player reaches its level.
pub fn uses_alternate_spawn(level: i32, alternate_spawn_level: i32) -> bool {
    alternate_spawn_level > 0 && alternate_spawn_level <= level
}

pub fn select_respawn_location(
    level: i32,
    start_map: i32,
    start_coords: Coords,
    inn_map: i32,
    inn_coords: Coords,
) -> (i32, Coords) {
    if respawns_at_start(level) {
        (start_map, start_coords)
    } else {
        (inn_map, inn_coords)
    }
}

impl Character {
    pub fn get_respawn_location(&self) -> (i32, Coords) {
        let settings = SETTINGS.load();
        select_respawn_location(
            self.level,
            settings.new_character.spawn_map,
            Coords {
                x: settings.new_character.spawn_x,
                y: settings.new_character.spawn_y,
            },
            self.get_spawn_map(),
            self.get_spawn_coords(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Coords = Coords { x: 6, y: 6 };
    const INN: Coords = Coords { x: 24, y: 24 };

    #[test]
    fn levels_up_to_three_respawn_at_start() {
        for level in 0..=3 {
            assert_eq!(
                select_respawn_location(level, 192, START, 4, INN),
                (192, START)
            );
        }
    }

    #[test]
    fn level_four_respawns_at_the_inn() {
        assert_eq!(select_respawn_location(4, 192, START, 4, INN), (4, INN));
    }

    #[test]
    fn alternate_spawn_requires_its_level() {
        assert!(!uses_alternate_spawn(3, 4));
        assert!(uses_alternate_spawn(4, 4));
        assert!(uses_alternate_spawn(5, 4));
        assert!(!uses_alternate_spawn(5, 0));
    }
}
