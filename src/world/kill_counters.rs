/// The key the original's `KillCounters` uses: the character's name, lower-cased.
pub(crate) fn kill_count_key(name: &str) -> String {
    name.to_lowercase()
}

/// Counts one more kill for a player and returns the experience it earns.
///
/// Mirrors the original's `KillCounters::IncrementAndGet` use: with a positive
/// limit, a kill past the limit earns nothing. With the limit off (0) the
/// counter is left alone and every kill earns its experience.
pub(crate) fn count_kill(kill_count: &mut i32, max_kills: i32, experience: i32) -> i32 {
    if max_kills <= 0 {
        return experience;
    }

    *kill_count += 1;

    if *kill_count > max_kills {
        0
    } else {
        experience
    }
}

#[cfg(test)]
mod tests {
    use super::{count_kill, kill_count_key};

    #[test]
    fn zero_disables_the_limit_and_the_counter() {
        let mut count = 0;
        assert_eq!(count_kill(&mut count, 0, 10), 10);
        assert_eq!(count, 0);
    }

    #[test]
    fn kills_earn_experience_up_to_the_limit() {
        let mut count = 0;
        for _ in 0..3 {
            assert_eq!(count_kill(&mut count, 3, 10), 10);
        }
        assert_eq!(count, 3);
        assert_eq!(count_kill(&mut count, 3, 10), 0);
        assert_eq!(count, 4);
        assert_eq!(count_kill(&mut count, 3, 10), 0);
        assert_eq!(count, 5);
    }

    #[test]
    fn keys_are_lower_cased_like_the_original() {
        assert_eq!(kill_count_key("AdMiN"), "admin");
        assert_eq!(kill_count_key("player"), "player");
    }
}
