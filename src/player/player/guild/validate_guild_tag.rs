use crate::SETTINGS;

pub fn validate_guild_tag(tag: &str, name: &str) -> bool {
    let settings = SETTINGS.load();

    validate_guild_tag_with(
        tag,
        name,
        settings.guild.min_tag_length,
        settings.guild.max_tag_length,
        settings.guild.tag_matches_name,
        &settings.guild.reserved_tags,
    )
}

fn validate_guild_tag_with(
    tag: &str,
    name: &str,
    min_length: usize,
    max_length: usize,
    tag_matches_name: bool,
    reserved_tags: &[String],
) -> bool {
    if tag.len() < min_length
        || tag.len() > max_length
        || !tag.chars().all(|c| c.is_ascii_alphabetic())
    {
        return false;
    }

    if reserved_tags
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(tag))
    {
        return false;
    }

    if tag_matches_name {
        match (tag.chars().next(), name.chars().next()) {
            (Some(tag_first), Some(name_first)) => tag_first.eq_ignore_ascii_case(&name_first),
            _ => false,
        }
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::validate_guild_tag_with;

    const RESERVED: [&str; 2] = ["GM", "GOD"];

    fn reserved() -> Vec<String> {
        RESERVED.iter().map(|tag| tag.to_string()).collect()
    }

    fn validate(tag: &str, name: &str) -> bool {
        validate_guild_tag_with(tag, name, 2, 3, true, &reserved())
    }

    #[test]
    fn accepts_a_matching_tag() {
        assert!(validate("ABC", "Archers"));
    }

    #[test]
    fn matches_the_first_letter_ignoring_case() {
        assert!(validate("abc", "Archers"));
        assert!(validate("ABC", "archers"));
    }

    #[test]
    fn rejects_a_tag_that_does_not_match_the_name() {
        assert!(!validate("BCD", "Archers"));
    }

    #[test]
    fn rejects_a_tag_with_the_wrong_length() {
        assert!(!validate("A", "Archers"));
        assert!(!validate("ABCD", "Archers"));
    }

    #[test]
    fn rejects_non_alphabetic_tags() {
        assert!(!validate("A1", "Archers"));
    }

    #[test]
    fn rejects_reserved_tags_ignoring_case() {
        assert!(!validate("gm", "Guild"));
        assert!(!validate("GOD", "Guild"));
    }

    #[test]
    fn matching_can_be_disabled() {
        assert!(validate_guild_tag_with(
            "XYZ",
            "Archers",
            2,
            3,
            false,
            &reserved()
        ));
    }
}
