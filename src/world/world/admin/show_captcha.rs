use super::super::World;

impl World {
    pub fn show_captcha(&mut self, victim_name: String, experience: i32) {
        let player = match self.players.handle_by_name(&victim_name) {
            Some(player) => player,
            None => return,
        };

        player.show_captcha(experience);
    }
}
