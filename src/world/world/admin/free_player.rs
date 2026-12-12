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
        let jailed_only = settings.admin.free_jailed_only;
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

            if frees_on_map(jailed_only, on_jail_map)
                && let Some(player) = self.players.handle_by_name(&victim_name)
            {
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
                let result = if jailed_only {
                    db.execute(&insert_params(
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
                } else {
                    db.execute(&insert_params(
                        include_str!("../../../sql/offline_jail.sql"),
                        &[
                            ("map", &free_map),
                            ("x", &free_x),
                            ("y", &free_y),
                            ("name", &victim_name),
                        ],
                    ))
                    .await
                };

                if let Err(e) = result {
                    tracing::error!("Failed to free player: {}", e);
                }
            });
        }
    }
}

/// Whether `$free` moves a player: on any map as reoserv did before, or only
/// from the jail map as the original does.
fn frees_on_map(jailed_only: bool, on_jail_map: bool) -> bool {
    !jailed_only || on_jail_map
}

#[cfg(test)]
mod tests {
    use super::frees_on_map;

    #[test]
    fn freeing_only_from_jail_needs_the_jail_map() {
        assert!(frees_on_map(true, true));
        assert!(!frees_on_map(true, false));
    }

    #[test]
    fn freeing_anywhere_ignores_the_map() {
        assert!(frees_on_map(false, true));
        assert!(frees_on_map(false, false));
    }
}
