use crate::player::PlayerHandle;

use super::World;

impl World {
    pub fn add_player(&mut self, player_id: i32, player: PlayerHandle) {
        self.players.insert(player_id, player);
    }
}
