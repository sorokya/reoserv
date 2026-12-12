use eolib::protocol::Coords;

use crate::{INN_DB, SETTINGS};

use super::Character;
use super::spawn::uses_alternate_spawn;

impl Character {
    pub fn get_spawn_coords(&self) -> Coords {
        match INN_DB.load().find_inn(&self.home) {
            Some((inn, alternate_spawn_level)) => {
                if uses_alternate_spawn(self.level, alternate_spawn_level) {
                    Coords {
                        x: inn.alternate_spawn_x,
                        y: inn.alternate_spawn_y,
                    }
                } else {
                    Coords {
                        x: inn.spawn_x,
                        y: inn.spawn_y,
                    }
                }
            }
            None => Coords {
                x: SETTINGS.load().rescue.x,
                y: SETTINGS.load().rescue.y,
            },
        }
    }
}
