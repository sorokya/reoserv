use super::super::Map;

impl Map {
    pub fn remove_trade_item(&mut self, player_id: i32, partner_id: i32, item_id: i32) {
        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        if !character.trade_items.iter().any(|item| item.id == item_id) {
            return;
        }

        character.trade_items.retain(|item| item.id != item_id);

        if let Some(player) = character.player.as_ref() {
            player.set_trade_accepted(false);
        }

        self.send_trade_update(player_id, partner_id);
    }
}
