use chrono::Utc;

use crate::{
    ban::ban_minutes_remaining,
    db::{DbHandle, insert_params},
};

use super::normalize_account_name;

pub async fn account_banned(db: &DbHandle, name: &str) -> anyhow::Result<bool> {
    let name = normalize_account_name(name);

    let bans = db
        .query_map(
            &insert_params(
                include_str!("../../../sql/get_account_ban_duration.sql"),
                &[("name", &name)],
            ),
            |row| (row.get_int(0).unwrap_or_default(), row.get_date(1)),
        )
        .await?;

    let now = Utc::now().naive_utc();
    Ok(bans.into_iter().any(|(duration, created_at)| {
        created_at
            .and_then(|created_at| ban_minutes_remaining(duration, created_at, now))
            .is_some()
    }))
}
