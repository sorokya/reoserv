use tokio::sync::oneshot;

use crate::{character::Character, errors::CharacterNotFoundError};

use super::World;

impl World {
    pub fn get_character_by_name(
        &self,
        name: &str,
        respond_to: oneshot::Sender<
            Result<Box<Character>, Box<dyn std::error::Error + Sync + Send>>,
        >,
    ) {
        let player = self.players.handle_by_name(name);
        let name = name.to_string();

        tokio::spawn(async move {
            let result = match player {
                Some(player) => player.get_character().await,
                None => Err(Box::new(CharacterNotFoundError::new(name))
                    as Box<dyn std::error::Error + Sync + Send>),
            };

            let _ = respond_to.send(result);
        });
    }
}
