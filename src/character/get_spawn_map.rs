use crate::{INN_DB, SETTINGS};

use super::Character;
use super::spawn::uses_alternate_spawn;

impl Character {
    pub fn get_spawn_map(&self) -> i32 {
        match INN_DB.load().find_inn(&self.home) {
            Some((inn, alternate_spawn_level)) => {
                if uses_alternate_spawn(self.level, alternate_spawn_level) {
                    inn.alternate_spawn_map
                } else {
                    inn.spawn_map
                }
            }
            None => SETTINGS.load().rescue.map,
        }
    }
}
