use eolib::protocol::Coords;

use super::super::Map;

impl Map {
    /// The original's `MapContainer::CountOpenNeighbors`: how many of the four
    /// tiles around a character are open. Warps (including closed doors) are
    /// not open; an open door is. Only used for the login rescue check.
    pub fn count_open_neighbors(&self, coords: &Coords) -> i32 {
        let neighbors = [
            Coords {
                x: coords.x - 1,
                y: coords.y,
            },
            Coords {
                x: coords.x,
                y: coords.y - 1,
            },
            Coords {
                x: coords.x + 1,
                y: coords.y,
            },
            Coords {
                x: coords.x,
                y: coords.y + 1,
            },
        ];

        neighbors
            .iter()
            .filter(|neighbor| self.is_open_neighbor(neighbor))
            .count() as i32
    }

    fn is_open_neighbor(&self, coords: &Coords) -> bool {
        if coords.x < 0
            || coords.y < 0
            || coords.x >= self.file.width
            || coords.y >= self.file.height
        {
            return false;
        }

        if let Some(warp) = self.get_warp(coords) {
            return warp.door > 0
                && self
                    .doors
                    .iter()
                    .any(|door| door.coords == *coords && door.open);
        }

        self.is_tile_walkable(coords)
    }
}
