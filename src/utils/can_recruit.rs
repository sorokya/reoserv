/// The original lets ranks 1 (leader) and 2 (recruiter) recruit
/// (Packets.cpp:5067-5070, 5141-5144).
pub fn can_recruit(guild_rank: Option<i32>) -> bool {
    guild_rank.is_some_and(|rank| rank <= 2)
}

#[cfg(test)]
mod tests {
    use super::can_recruit;

    #[test]
    fn leaders_and_recruiters_can_recruit() {
        assert!(can_recruit(Some(1)));
        assert!(can_recruit(Some(2)));
    }

    #[test]
    fn other_ranks_cannot_recruit() {
        assert!(!can_recruit(Some(3)));
        assert!(!can_recruit(Some(9)));
        assert!(!can_recruit(None));
    }
}
