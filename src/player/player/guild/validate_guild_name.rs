use crate::SETTINGS;

pub fn validate_guild_name(name: &str) -> bool {
    let settings = SETTINGS.load();

    validate_guild_name_with(
        name,
        settings.guild.min_name_length,
        settings.guild.max_name_length,
    )
}

fn validate_guild_name_with(name: &str, min_length: usize, max_length: usize) -> bool {
    name.len() >= min_length
        && name.len() <= max_length
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
}

#[cfg(test)]
mod tests {
    use super::validate_guild_name_with;

    #[test]
    fn accepts_a_name_of_minimum_length() {
        assert!(validate_guild_name_with("abcd", 4, 24));
    }

    #[test]
    fn rejects_a_name_shorter_than_the_minimum() {
        assert!(!validate_guild_name_with("abc", 4, 24));
    }

    #[test]
    fn rejects_a_name_longer_than_the_maximum() {
        assert!(!validate_guild_name_with(&"a".repeat(25), 4, 24));
    }

    #[test]
    fn allows_spaces_and_alphanumerics() {
        assert!(validate_guild_name_with("Guild 2", 4, 24));
    }

    #[test]
    fn rejects_other_characters() {
        assert!(!validate_guild_name_with("Guild!", 4, 24));
    }
}
