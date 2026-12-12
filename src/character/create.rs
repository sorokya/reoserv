use crate::{
    SETTINGS,
    db::{DbHandle, insert_params},
};

use eolib::protocol::AdminLevel;

use super::Character;

impl Character {
    pub async fn create(
        &mut self,
        db: &DbHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let admin_level = if SETTINGS.load().server.auto_admin {
            match db.query_int("SELECT COUNT(1) FROM characters").await? {
                Some(0) => AdminLevel::HighGameMaster,
                _ => AdminLevel::Player,
            }
        } else {
            AdminLevel::Player
        };

        let id = db
            .execute_returning_id(&insert_params(
                include_str!("../sql/create_character.sql"),
                &[
                    ("account_id", &self.account_id),
                    ("name", &self.name),
                    ("home", &SETTINGS.load().new_character.home),
                    ("gender", &(i32::from(self.gender))),
                    ("race", &self.skin),
                    ("hair_style", &(self.hair_style as u32)),
                    ("hair_color", &(self.hair_color as u32)),
                    ("map", &SETTINGS.load().new_character.spawn_map),
                    ("x", &SETTINGS.load().new_character.spawn_x),
                    ("y", &SETTINGS.load().new_character.spawn_y),
                    ("direction", &SETTINGS.load().new_character.spawn_direction),
                    ("admin_level", &i32::from(admin_level)),
                    ("base_hp", &self.base_hp),
                    ("base_tp", &self.base_tp),
                    ("base_sp", &self.base_sp),
                ],
            ))
            .await?
            .ok_or_else(|| -> Box<dyn std::error::Error + Send + Sync> {
                "Failed to get new character id".into()
            })?;

        if id > i32::MAX as u64 {
            return Err("Character ID overflow".into());
        }

        self.id = id as i32;

        Ok(())
    }
}
