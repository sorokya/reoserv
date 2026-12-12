use super::super::World;

impl World {
    /// Shakes one map, or every map when `map_id` is `None` (the quest action's
    /// special strength 8), with the given strength.
    pub fn quake(&mut self, map_id: Option<i32>, magnitude: i32) {
        let maps = match self.maps {
            Some(ref maps) => maps,
            None => return,
        };

        match map_id {
            Some(map_id) => {
                if let Some(map) = maps.get(&map_id) {
                    map.quake(magnitude);
                }
            }
            None => {
                for map in maps.values() {
                    map.quake(magnitude);
                }
            }
        }
    }
}
