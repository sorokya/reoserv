use std::{collections::HashMap, sync::Arc};

use arc_swap::ArcSwap;
use once_cell::sync::Lazy;

use super::MapHandle;

pub static MAPS: Lazy<ArcSwap<HashMap<i32, MapHandle>>> =
    Lazy::new(|| ArcSwap::from_pointee(HashMap::new()));

pub fn get_map(map_id: i32) -> Option<MapHandle> {
    all_maps().get(&map_id).cloned()
}

pub fn all_maps() -> Arc<HashMap<i32, MapHandle>> {
    MAPS.load_full()
}

pub fn set_maps(maps: HashMap<i32, MapHandle>) {
    MAPS.store(Arc::new(maps));
}

pub fn replace_map(map_id: i32, map: MapHandle) {
    MAPS.rcu(|maps| {
        let mut maps = (**maps).clone();
        maps.insert(map_id, map.clone());
        Arc::new(maps)
    });
}
