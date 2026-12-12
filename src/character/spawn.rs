use eolib::protocol::{Coords, r#pub::server::InnRecord};

use super::Character;

// The original uses an inn's alternate spawn once the player reaches its level.
pub fn uses_alternate_spawn(level: i32, alternate_spawn_level: i32) -> bool {
    alternate_spawn_level > 0 && alternate_spawn_level <= level
}

pub fn inn_spawn_location(
    level: i32,
    inn: &InnRecord,
    alternate_spawn_level: i32,
) -> (i32, Coords) {
    if uses_alternate_spawn(level, alternate_spawn_level) {
        (
            inn.alternate_spawn_map,
            Coords {
                x: inn.alternate_spawn_x,
                y: inn.alternate_spawn_y,
            },
        )
    } else {
        (
            inn.spawn_map,
            Coords {
                x: inn.spawn_x,
                y: inn.spawn_y,
            },
        )
    }
}

impl Character {
    pub fn get_respawn_location(&self) -> (i32, Coords) {
        (self.get_spawn_map(), self.get_spawn_coords())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inn() -> InnRecord {
        InnRecord {
            spawn_map: 1,
            spawn_x: 6,
            spawn_y: 6,
            alternate_spawn_map: 192,
            alternate_spawn_x: 24,
            alternate_spawn_y: 24,
            ..Default::default()
        }
    }

    #[test]
    fn alternate_spawn_requires_its_level() {
        assert!(!uses_alternate_spawn(3, 4));
        assert!(uses_alternate_spawn(4, 4));
        assert!(uses_alternate_spawn(5, 4));
        assert!(!uses_alternate_spawn(5, 0));
    }

    #[test]
    fn spawn_uses_the_alternate_point_from_the_threshold() {
        let inn = inn();

        assert_eq!(inn_spawn_location(3, &inn, 4), (1, Coords { x: 6, y: 6 }));
        assert_eq!(
            inn_spawn_location(4, &inn, 4),
            (192, Coords { x: 24, y: 24 })
        );
    }
}
