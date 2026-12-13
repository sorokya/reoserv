use eolib::protocol::Coords;

use super::super::Map;

impl Map {
    /// The original's `MapContainer::IsTileClear`: inside the map and open to a
    /// player (a warp counts as open).
    pub fn is_tile_clear(&self, coords: &Coords) -> bool {
        if coords.x < 0
            || coords.y < 0
            || coords.x >= self.file.width
            || coords.y >= self.file.height
        {
            return false;
        }

        self.is_tile_walkable(coords)
    }
}
