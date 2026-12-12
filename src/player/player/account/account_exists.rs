use crate::db::{DbHandle, insert_params};

/// The original lowercases account names before looking them up.
pub fn normalize_account_name(name: &str) -> String {
    name.to_lowercase()
}

pub async fn account_exists(
    db: &DbHandle,
    name: &str,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let name = normalize_account_name(name);

    match db
        .query_one(&insert_params(
            r"SELECT id FROM `accounts` WHERE LOWER(`name`) = :name",
            &[("name", &name)],
        ))
        .await?
    {
        Some(_) => Ok(true),
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_names_are_compared_case_insensitively() {
        assert_eq!(normalize_account_name("PlayerOne"), "playerone");
        assert_eq!(normalize_account_name("playerone"), "playerone");
        assert_eq!(normalize_account_name("PLAYERONE"), "playerone");
    }
}
