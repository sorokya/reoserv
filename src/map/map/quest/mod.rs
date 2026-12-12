mod award_experience;
mod remove_experience;
mod reply_to_quest_npc;
mod talk_to_quest_npc;
mod view_quest_history;
mod view_quest_progress;

/// The original restarts a map's quest chat cooldown at ten seconds
/// (Mapcontrol.cpp:319-326), counted down once a second (Eventcontrol.cpp:38-39).
pub(super) const QUEST_COOLDOWN_SECONDS: i32 = 10;

/// True when the map's quest chat cooldown has run out; it then starts again.
pub(super) fn try_take_quest_cooldown(cooldown: &mut i32) -> bool {
    if *cooldown < 1 {
        *cooldown = QUEST_COOLDOWN_SECONDS;
        true
    } else {
        false
    }
}

/// The once-a-second decrement of the map's quest chat cooldown.
pub(super) fn tick_quest_cooldown(cooldown: &mut i32) {
    if *cooldown > 0 {
        *cooldown -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{QUEST_COOLDOWN_SECONDS, tick_quest_cooldown, try_take_quest_cooldown};

    #[test]
    fn quest_chat_cooldown_is_taken_once_then_runs_ten_seconds() {
        let mut cooldown = 0;

        assert!(try_take_quest_cooldown(&mut cooldown));
        assert_eq!(cooldown, QUEST_COOLDOWN_SECONDS);
        assert!(!try_take_quest_cooldown(&mut cooldown));

        for _ in 0..QUEST_COOLDOWN_SECONDS {
            tick_quest_cooldown(&mut cooldown);
        }

        assert_eq!(cooldown, 0);
        assert!(try_take_quest_cooldown(&mut cooldown));
    }
}
