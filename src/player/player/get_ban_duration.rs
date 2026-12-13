use chrono::Utc;

use crate::ban::{ban_matches_connection, ban_minutes_remaining};

use super::Player;

impl Player {
    pub async fn get_ban_duration(&mut self, hdid: &str) -> Option<i32> {
        let rows = match self
            .db
            .query_map(include_str!("../../sql/get_bans.sql"), |row| {
                (
                    row.get_int(0).unwrap_or_default(),
                    row.get_date(1),
                    row.get_string(2).unwrap_or_default(),
                    row.get_string(3).unwrap_or_default(),
                )
            })
            .await
        {
            Ok(rows) => rows,
            Err(_) => return None,
        };

        let now = Utc::now().naive_utc();
        let mut ban = None;

        // The original walks its ban list backwards (newest first) and lets the
        // last matching entry win, so older bans are checked last.
        for (duration, created_at, ban_ip, ban_hdid) in rows {
            if !ban_matches_connection(&ban_ip, &ban_hdid, &self.ip, hdid) {
                continue;
            }

            let Some(created_at) = created_at else {
                continue;
            };

            if let Some(remaining) = ban_minutes_remaining(duration, created_at, now) {
                ban = Some(remaining);
            }
        }

        ban
    }
}
