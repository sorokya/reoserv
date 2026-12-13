use std::cmp;

use eolib::protocol::{
    Coords,
    map::MapTileSpec,
    net::{PacketAction, PacketFamily, ThreeItem, server::LockerGetServerPacket},
};

use crate::SETTINGS;

use super::super::Map;

impl Map {
    pub fn take_locker_item(&mut self, player_id: i32, item_id: i32) {
        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let adjacent_tiles = [
            self.get_tile(&Coords {
                x: character.coords.x,
                y: character.coords.y - 1,
            }),
            self.get_tile(&Coords {
                x: character.coords.x,
                y: character.coords.y + 1,
            }),
            self.get_tile(&Coords {
                x: character.coords.x - 1,
                y: character.coords.y,
            }),
            self.get_tile(&Coords {
                x: character.coords.x + 1,
                y: character.coords.y,
            }),
        ];

        if !adjacent_tiles.iter().any(|tile| match tile {
            Some(tile) => *tile == MapTileSpec::BankVault,
            None => false,
        }) {
            return;
        }

        let stack_amount = character.get_bank_item_amount(item_id);
        if stack_amount == 0 {
            return;
        }

        // The original takes the whole stack out of the locker. The previous
        // reoserv behaviour only took what the player could hold.
        let amount = if SETTINGS.load().bank.take_whole_stack {
            stack_amount
        } else {
            let amount = cmp::min(character.can_hold(item_id, stack_amount), stack_amount);
            if amount == 0 {
                return;
            }
            amount
        };

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        character.remove_bank_item(item_id, amount);
        character.add_item(item_id, amount);

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::Get,
                PacketFamily::Locker,
                &LockerGetServerPacket {
                    taken_item: ThreeItem {
                        id: item_id,
                        amount,
                    },
                    weight: character.get_weight(),
                    locker_items: character
                        .bank
                        .iter()
                        .map(|i| ThreeItem {
                            id: i.id,
                            amount: i.amount,
                        })
                        .collect(),
                },
            );
        }
    }
}
