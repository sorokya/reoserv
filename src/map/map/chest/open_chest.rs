use eolib::protocol::{
    Coords,
    net::{PacketAction, PacketFamily, ThreeItem, server::ChestOpenServerPacket},
    r#pub::ItemType,
};

use crate::ITEM_DB;

use super::super::Map;

impl Map {
    pub fn open_chest(&self, player_id: i32, coords: Coords) {
        let chest = match self.chests.iter().find(|chest| chest.coords == coords) {
            Some(chest) => chest,
            None => return,
        };

        let chest_index = self
            .chests
            .iter()
            .position(|chest| chest.coords == coords)
            .unwrap();

        let character = match self.characters.get(&player_id) {
            Some(character) => character,
            None => return,
        };

        if !is_adjacent(&character.coords, &coords) {
            return;
        }

        if let Some(key) = chest.key
            && !character.items.iter().any(|item| {
                let item_db = ITEM_DB.load();
                let item_data = match item_db.items.get(item.id as usize - 1) {
                    Some(item_data) => item_data,
                    None => return false,
                };

                item_data.r#type == ItemType::Key && item_data.spec1 == key
            })
        {
            return;
        }

        let player = match character.player.as_ref() {
            Some(player) => player,
            None => return,
        };

        player.set_chest_index(chest_index);

        player.send(
            PacketAction::Open,
            PacketFamily::Chest,
            &ChestOpenServerPacket {
                coords,
                items: chest
                    .items
                    .iter()
                    .map(|item| ThreeItem {
                        id: item.item_id,
                        amount: item.amount,
                    })
                    .collect(),
            },
        );
    }
}

/// True when the two spots are the same or side by side.
///
/// Port of the original `Packets::Coords_IsAdjacent`.
fn is_adjacent(from: &Coords, to: &Coords) -> bool {
    (from.x - to.x).abs() + (from.y - to.y).abs() <= 1
}

#[cfg(test)]
mod tests {
    use super::is_adjacent;
    use eolib::protocol::Coords;

    fn coords(x: i32, y: i32) -> Coords {
        Coords { x, y }
    }

    #[test]
    fn is_adjacent_accepts_the_same_tile() {
        assert!(is_adjacent(&coords(5, 5), &coords(5, 5)));
    }

    #[test]
    fn is_adjacent_accepts_orthogonal_neighbours() {
        assert!(is_adjacent(&coords(5, 5), &coords(6, 5)));
        assert!(is_adjacent(&coords(5, 5), &coords(4, 5)));
        assert!(is_adjacent(&coords(5, 5), &coords(5, 6)));
        assert!(is_adjacent(&coords(5, 5), &coords(5, 4)));
    }

    #[test]
    fn is_adjacent_rejects_diagonals_and_further_tiles() {
        assert!(!is_adjacent(&coords(5, 5), &coords(6, 6)));
        assert!(!is_adjacent(&coords(5, 5), &coords(7, 5)));
        assert!(!is_adjacent(&coords(5, 5), &coords(5, 7)));
    }
}
