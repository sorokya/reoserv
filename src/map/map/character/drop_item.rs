use std::cmp;

use eolib::protocol::{
    Coords,
    net::{
        PacketAction, PacketFamily, ThreeItem,
        client::ByteCoords,
        server::{ItemAddServerPacket, ItemDropServerPacket},
    },
    r#pub::ItemSpecial,
};

use crate::{ITEM_DB, SETTINGS, map::Item, utils::get_distance};

use super::super::Map;

fn has_ground_item_capacity(item_count: usize, max_items: i32) -> bool {
    max_items <= 0 || item_count < max_items as usize
}

fn can_drop_item_at(
    items: &[Item],
    player_id: i32,
    coords: Coords,
    max_items: i32,
    max_own_per_tile: i32,
    refuse_on_protected_tile: bool,
) -> bool {
    if !has_ground_item_capacity(items.len(), max_items) {
        return false;
    }

    let mut own_on_tile = 0;
    for item in items.iter().filter(|item| item.coords == coords) {
        if item.owner == player_id {
            own_on_tile += 1;
            if max_own_per_tile > 0 && own_on_tile >= max_own_per_tile {
                return false;
            }
        } else if refuse_on_protected_tile && item.protected_ticks > 0 {
            return false;
        }
    }

    true
}

impl Map {
    pub fn drop_item(&mut self, player_id: i32, item: ThreeItem, coords: ByteCoords) {
        if item.amount <= 0
            || item.amount > SETTINGS.load().limits.max_item
            || SETTINGS.load().items.protected_items.contains(&item.id)
        {
            return;
        }

        let item_db = ITEM_DB.load();
        let item_record = match item_db.items.get(item.id as usize - 1) {
            Some(item) => item,
            None => return,
        };

        if item_record.special == ItemSpecial::Lore {
            return;
        }

        let (amount_to_drop, coords) = {
            let character = match self.characters.get(&player_id) {
                Some(character) => character,
                None => return,
            };

            if character.map_id == SETTINGS.load().jail.map {
                return;
            }

            let coords = match coords {
                ByteCoords { x: 0xFF, y: 0xFF } => character.coords,
                coords => Coords {
                    x: coords.x as i32 - 1,
                    y: coords.y as i32 - 1,
                },
            };

            let distance = get_distance(&coords, &character.coords);
            if distance > SETTINGS.load().world.drop_distance {
                return;
            }

            let actual_item = match character.items.iter().find(|i| i.id == item.id) {
                Some(item) => item,
                None => return,
            };

            let amount_to_drop = cmp::min(item.amount, actual_item.amount);

            if !self.is_tile_walkable(&coords) {
                return;
            }

            (amount_to_drop, coords)
        };

        let settings = SETTINGS.load();
        if !can_drop_item_at(
            &self.items,
            player_id,
            coords,
            settings.map.max_items,
            settings.ground_items.max_own_per_tile,
            settings.ground_items.refuse_on_protected_tile,
        ) {
            return;
        }

        {
            let character = match self.characters.get_mut(&player_id) {
                Some(character) => character,
                None => return,
            };

            character.remove_item(item.id, amount_to_drop);
        }

        let item_index = match self.add_item(
            item.id,
            amount_to_drop,
            coords,
            player_id,
            SETTINGS.load().world.drop_protect_player,
        ) {
            Ok(index) => index,
            Err(e) => {
                tracing::error!("Failed to add dropped item to map: {}", e);
                return;
            }
        };

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if let Some(player) = character.player.as_ref() {
            player.send(
                PacketAction::Drop,
                PacketFamily::Item,
                &ItemDropServerPacket {
                    dropped_item: ThreeItem {
                        id: item.id,
                        amount: amount_to_drop,
                    },
                    item_index,
                    remaining_amount: match character.items.iter().find(|i| i.id == item.id) {
                        Some(item) => item.amount,
                        None => 0,
                    },
                    coords,
                    weight: character.get_weight(),
                },
            );
        }

        self.send_packet_near_exclude_player(
            &coords,
            player_id,
            PacketAction::Add,
            PacketFamily::Item,
            &ItemAddServerPacket {
                item_id: item.id,
                item_index,
                item_amount: amount_to_drop,
                coords,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{can_drop_item_at, has_ground_item_capacity};
    use crate::map::Item;
    use eolib::protocol::Coords;

    fn item(owner: i32, coords: Coords, protected_ticks: i32) -> Item {
        Item {
            index: 1,
            id: 1,
            amount: 1,
            coords,
            owner,
            owner_account_id: 0,
            protected_ticks,
        }
    }

    #[test]
    fn ground_item_capacity_respects_zero_and_limit() {
        assert!(has_ground_item_capacity(999, 1000));
        assert!(!has_ground_item_capacity(1000, 1000));
        assert!(has_ground_item_capacity(usize::MAX, 0));
    }

    #[test]
    fn own_items_on_tile_are_limited() {
        let coords = Coords { x: 1, y: 1 };
        let nine = (0..9).map(|_| item(7, coords, 0)).collect::<Vec<_>>();
        let ten = (0..10).map(|_| item(7, coords, 0)).collect::<Vec<_>>();

        assert!(can_drop_item_at(&nine, 7, coords, 1000, 10, true));
        assert!(!can_drop_item_at(&ten, 7, coords, 1000, 10, true));
        assert!(can_drop_item_at(&ten, 7, coords, 1000, 0, true));
    }

    #[test]
    fn protected_items_from_other_players_block_tile() {
        let coords = Coords { x: 1, y: 1 };
        let other_tile = Coords { x: 2, y: 2 };
        let protected = vec![item(8, coords, 1)];
        let unprotected = vec![item(8, coords, 0)];

        assert!(!can_drop_item_at(&protected, 7, coords, 1000, 10, true));
        assert!(can_drop_item_at(&protected, 7, coords, 1000, 10, false));
        assert!(can_drop_item_at(&protected, 8, coords, 1000, 10, true));
        assert!(can_drop_item_at(&protected, 7, other_tile, 1000, 10, true));
        assert!(can_drop_item_at(&unprotected, 7, coords, 1000, 10, true));
    }

    #[test]
    fn map_at_capacity_blocks_drops() {
        let coords = Coords { x: 1, y: 1 };
        let far_away = Coords { x: 9, y: 9 };
        let full = (0..1000).map(|_| item(1, far_away, 0)).collect::<Vec<_>>();

        assert!(!can_drop_item_at(&full, 7, coords, 1000, 10, true));
        assert!(can_drop_item_at(&full, 7, coords, 0, 10, true));
    }
}
