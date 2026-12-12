use eolib::protocol::Coords;

use crate::map::registry;

use super::Player;

impl Player {
    pub async fn die(&mut self) {
        let mut character = match self
            .map
            .as_ref()
            .unwrap()
            .leave(self.id, None, self.interact_player_id)
            .await
        {
            Ok(character) => character,
            Err(e) => {
                self.close(format!("Failed to leave map: {}", e)).await;
                return;
            }
        };

        let spawn_map = character.get_spawn_map();
        let spawn_coords = character.get_spawn_coords();

        // The respawn warp leaves the death map, not the internal map 0
        // (Packets.cpp:8272-8300, 8379).
        if character.map_id != spawn_map {
            character.left_map();
        }

        character.map_id = 0;
        character.coords = Coords { x: 0, y: 0 };

        self.character = Some(character.clone());

        let nirvana = match registry::get_map(0) {
            Some(nirvana) => nirvana,
            None => {
                self.close("Failed to get nirvana map: Map not found: 0".to_string())
                    .await;
                return;
            }
        };

        if let Err(e) = nirvana.enter(Box::new(character.clone()), None).await {
            self.character = Some(character);
            self.close(format!("Failed to enter nirvana map: {}", e))
                .await;
            return;
        }

        self.map = Some(nirvana);

        self.request_warp(spawn_map, spawn_coords, false, None)
            .await;
    }
}
