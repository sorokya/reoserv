use crate::LANG;

use super::super::World;

impl World {
    pub fn kick_player(&mut self, victim_name: String, admin_name: String, silent: bool) {
        let player = match self.players.handle_by_name(&victim_name) {
            Some(player) => player,
            None => return,
        };

        player.close("Player kicked".to_string());

        if !silent {
            self.broadcast_server_message(&get_lang_string!(
                &LANG.load().announce_remove,
                victim = victim_name,
                name = admin_name,
                method = "kicked"
            ));
        }
    }
}
