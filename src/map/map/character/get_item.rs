use eolib::protocol::net::{
    PacketAction, PacketFamily, ThreeItem,
    server::{ItemAddServerPacket, ItemGetServerPacket, ItemRemoveServerPacket},
};

use crate::{SETTINGS, utils::get_distance};

use super::super::Map;

impl Map {
    pub fn get_item(&mut self, player_id: i32, item_index: i32) {
        let (item_id, item_amount, item_coords, owner, owner_account_id, protected_ticks) =
            match self.items.iter().find(|i| i.index == item_index) {
                Some(item) => (
                    item.id,
                    item.amount,
                    item.coords,
                    item.owner,
                    item.owner_account_id,
                    item.protected_ticks,
                ),
                None => return,
            };

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        // The original protects a drop for its owner's whole account.
        let owned_by_this_account = if owner_account_id > 0 {
            owner_account_id == character.account_id
        } else {
            owner == player_id
        };

        if protected_ticks > 0 && !owned_by_this_account {
            return;
        }

        let distance = get_distance(&item_coords, &character.coords);
        if distance > SETTINGS.load().world.drop_distance {
            return;
        }

        let amount_picked_up = character.can_hold(item_id, item_amount);
        if amount_picked_up == 0 {
            return;
        }

        character.add_item(item_id, amount_picked_up);

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::Get,
                PacketFamily::Item,
                &ItemGetServerPacket {
                    taken_item_index: item_index,
                    taken_item: ThreeItem {
                        id: item_id,
                        amount: amount_picked_up,
                    },
                    weight: character.get_weight(),
                },
            );
        }

        if amount_picked_up == item_amount {
            self.items.retain(|i| i.index != item_index);
        } else {
            match self.items.iter_mut().find(|i| i.index == item_index) {
                Some(item) => item.amount -= amount_picked_up,
                None => {
                    tracing::error!("Failed to get item {}", item_index);
                    return;
                }
            }
        }

        self.send_packet_near_player(
            player_id,
            PacketAction::Remove,
            PacketFamily::Item,
            &ItemRemoveServerPacket { item_index },
        );

        if amount_picked_up != item_amount {
            self.send_packet_near(
                &item_coords,
                PacketAction::Add,
                PacketFamily::Item,
                ItemAddServerPacket {
                    item_id,
                    item_index,
                    item_amount: item_amount - amount_picked_up,
                    coords: item_coords,
                },
            );
        }
    }
}
