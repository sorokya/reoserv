use eolib::protocol::net::{
    PacketAction, PacketFamily, ThreeItem, server::AdminInteractListServerPacket,
};

use super::super::World;

impl World {
    // TODO: Work when player offline
    pub fn request_player_inventory(&mut self, player_id: i32, name: String) {
        if self.deny_admin_target_by_id(player_id, &name, true) {
            return;
        }

        let player = match self.players.get(&player_id) {
            Some(entry) => entry.handle.clone(),
            None => return,
        };

        let target = match self.players.handle_by_name(&name) {
            Some(player) => player,
            None => return,
        };

        tokio::spawn(async move {
            let character = match target.get_character().await {
                Ok(character) => character,
                Err(e) => {
                    tracing::error!("Failed to get character: {}", e);
                    return;
                }
            };

            player.send(
                PacketAction::List,
                PacketFamily::AdminInteract,
                &AdminInteractListServerPacket {
                    name,
                    usage: character.usage,
                    bank: character
                        .bank
                        .iter()
                        .map(|i| ThreeItem {
                            id: i.id,
                            amount: i.amount,
                        })
                        .collect(),
                    gold_bank: character.gold_bank,
                    inventory: character.items,
                },
            );
        });
    }
}
