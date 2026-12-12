use eolib::protocol::Coords;

use crate::{INN_DB, SETTINGS};

use super::Character;
use super::spawn::inn_spawn_location;

impl Character {
    pub fn get_spawn_coords(&self) -> Coords {
        let settings = SETTINGS.load();
        let inn_db = INN_DB.load();

        match inn_db.find_inn_or_default(&self.home, &settings.new_character.home) {
            Some((inn, alternate_spawn_level)) => {
                inn_spawn_location(self.level, inn, alternate_spawn_level).1
            }
            None => Coords {
                x: settings.rescue.x,
                y: settings.rescue.y,
            },
        }
    }
}
