use eolib::protocol::{
    Coords,
    map::MapTileSpec,
    net::{
        Item, PacketAction, PacketFamily, ThreeItem,
        server::{ItemAgreeServerPacket, LockerReplyServerPacket, LockerSpecServerPacket},
    },
};

use crate::SETTINGS;

use super::super::Map;

impl Map {
    pub fn add_locker_item(&mut self, player_id: i32, item: Item) {
        let settings = SETTINGS.load();
        let bank_settings = &settings.bank;

        // No gold in the locker, and the original refuses deposits over 200.
        if !deposit_amount_allowed(
            item.id,
            item.amount,
            bank_settings.max_deposit_amount,
            bank_settings.allow_gold_deposit,
        ) {
            return;
        }

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        let bank_size = bank_settings.base_size + character.bank_level * bank_settings.size_step;
        let has_bank_item = character.bank.iter().any(|i| i.id == item.id);

        if !locker_size_allowed(
            character.bank.len() as i32,
            bank_settings.max_size,
            bank_size,
            has_bank_item,
        ) {
            if let Some(player) = character.player.as_ref() {
                player.send(
                    PacketAction::Spec,
                    PacketFamily::Locker,
                    &LockerSpecServerPacket {
                        locker_max_items: bank_size,
                    },
                );
            }
            return;
        }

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

        // The original removes the requested amount or refuses the whole deposit.
        if character.get_item_amount(item.id) < item.amount {
            if let Some(player) = character.player.as_ref() {
                player.send(
                    PacketAction::Agree,
                    PacketFamily::Item,
                    &ItemAgreeServerPacket { item_id: item.id },
                );
            }
            return;
        }

        let character = match self.characters.get_mut(&player_id) {
            Some(character) => character,
            None => return,
        };

        character.remove_item(item.id, item.amount);
        character.add_bank_item(item.id, item.amount);

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::Reply,
                PacketFamily::Locker,
                &LockerReplyServerPacket {
                    deposited_item: Item {
                        id: item.id,
                        amount: character.get_item_amount(item.id),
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

fn deposit_amount_allowed(
    item_id: i32,
    amount: i32,
    max_deposit_amount: i32,
    allow_gold_deposit: bool,
) -> bool {
    let item_allowed = if allow_gold_deposit {
        item_id >= 1
    } else {
        item_id > 1
    };
    let amount_allowed = max_deposit_amount <= 0 || amount <= max_deposit_amount;

    item_allowed && amount > 0 && amount_allowed
}

fn locker_size_allowed(
    current_len: i32,
    max_size: i32,
    bank_size: i32,
    has_bank_item: bool,
) -> bool {
    (max_size <= 0 || current_len <= max_size) && (current_len < bank_size || has_bank_item)
}

#[cfg(test)]
mod tests {
    use super::{deposit_amount_allowed, locker_size_allowed};

    #[test]
    fn locker_deposits_refuse_gold_and_amounts_over_the_limit() {
        assert!(deposit_amount_allowed(2, 200, 200, false));
        assert!(!deposit_amount_allowed(2, 201, 200, false));
        assert!(!deposit_amount_allowed(1, 10, 200, false));
        assert!(!deposit_amount_allowed(2, 0, 200, false));
    }

    #[test]
    fn gold_may_be_deposited_when_enabled() {
        assert!(deposit_amount_allowed(1, 10, 200, true));
        assert!(!deposit_amount_allowed(0, 10, 200, true));
    }

    #[test]
    fn a_zero_deposit_limit_means_no_limit() {
        assert!(deposit_amount_allowed(2, 10_000, 0, false));
    }

    #[test]
    fn a_zero_max_size_means_no_limit() {
        assert!(locker_size_allowed(1_000, 0, 25, true));
        assert!(locker_size_allowed(60, 60, 25, true));
        assert!(!locker_size_allowed(61, 60, 25, true));
    }

    #[test]
    fn existing_stacks_may_exceed_the_base_size() {
        assert!(!locker_size_allowed(25, 60, 25, false));
        assert!(locker_size_allowed(25, 60, 25, true));
        assert!(locker_size_allowed(24, 60, 25, false));
    }
}
