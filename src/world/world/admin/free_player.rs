use eolib::protocol::{Coords, net::server::WarpEffect};

use crate::{SETTINGS, db::insert_params};

use super::super::World;

impl World {
    pub fn free_player(&mut self, victim_name: String) {
        let settings = SETTINGS.load();
        let jail_map = settings.jail.map;
        let free_map = settings.jail.free_map;
        let free_x = settings.jail.free_x;
        let free_y = settings.jail.free_y;
        drop(settings);

        let mut player_online = false;
        if let Some(player_id) = self.players.player_id_by_name(&victim_name) {
            player_online = true;

            // The original only frees a player who is on the jail map.
            let on_jail_map = self
                .players
                .get(&player_id)
                .and_then(|entry| entry.profile.as_ref())
                .is_some_and(|profile| profile.map_id == jail_map);

            if on_jail_map && let Some(player) = self.players.handle_by_name(&victim_name) {
                player.request_warp(
                    free_map,
                    Coords {
                        x: free_x,
                        y: free_y,
                    },
                    false,
                    Some(WarpEffect::Admin),
                );
            }
        }

        if !player_online {
            let db = self.db.clone();
            tokio::spawn(async move {
                if let Err(e) = db
                    .execute(&insert_params(
                        include_str!("../../../sql/offline_free.sql"),
                        &[
                            ("map", &free_map),
                            ("x", &free_x),
                            ("y", &free_y),
                            ("jail_map", &jail_map),
                            ("name", &victim_name),
                        ],
                    ))
                    .await
                {
                    tracing::error!("Failed to free player: {}", e);
                }
            });
        }
    }
}
