use super::super::World;
use crate::{LANG, db::insert_params};

impl World {
    pub fn ban_player(
        &mut self,
        victim_name: String,
        admin_name: String,
        duration: String,
        silent: bool,
    ) {
        if self.deny_admin_target(&admin_name, &victim_name, false) {
            return;
        }

        let map_id = self.players.player_id_by_name(&victim_name).and_then(|id| {
            self.players
                .get(&id)
                .and_then(|entry| entry.profile.as_ref())
                .map(|profile| profile.map_id)
        });

        if let Some(player) = self.players.handle_by_name(&victim_name) {
            player.close("Player banned".to_string());
        }

        let live_hdid = self.players.hdid_by_name(&victim_name);

        if !silent {
            self.broadcast_moderation_notice(
                map_id,
                &get_lang_string!(
                    &LANG.load().announce_remove,
                    victim = victim_name,
                    name = admin_name,
                    method = "banned"
                ),
            );
        }

        let db = self.db.clone();
        tokio::spawn(async move {
            let row = match db
                .query_one(&insert_params(
                    include_str!("../../../sql/get_character_account.sql"),
                    &[("character_name", &victim_name)],
                ))
                .await
            {
                Ok(Some(row)) => row,
                Err(err) => {
                    tracing::error!("Failed to get account from database: {}", err);
                    return;
                }
                _ => return,
            };

            let account_id = match row.get_int(0) {
                Some(account_id) => account_id,
                None => return,
            };

            let ip = match row.get_string(1) {
                Some(ip) => ip,
                None => return,
            };

            let hdid = if live_hdid.is_empty() {
                row.get_string(2).unwrap_or_default()
            } else {
                live_hdid
            };

            let duration = duration_str::parse(&duration);

            match db
                .execute(&insert_params(
                    include_str!("../../../sql/create_ban.sql"),
                    &[
                        ("account_id", &account_id),
                        ("ip", &ip),
                        ("hdid", &hdid),
                        (
                            "duration",
                            &match duration {
                                Ok(duration) => Some(format!("{}", duration.as_secs() / 60)),
                                Err(_) => None,
                            },
                        ),
                    ],
                ))
                .await
            {
                Ok(_) => {}
                Err(err) => {
                    tracing::error!("Failed to ban player: {}", err);
                }
            }
        });
    }
}
