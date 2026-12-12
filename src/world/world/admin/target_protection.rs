use eolib::protocol::AdminLevel;

use crate::SETTINGS;

use super::super::World;

/// Message shown to an admin whose moderation command targets a protected player.
///
/// Ports the original's checks: an admin may not target themself, a player below
/// `protected_min_level`, or another admin above the original's `LightGuide`
/// (eolib's `Spy`).
pub(super) fn target_refusal_message(
    admin_id: i32,
    target_id: i32,
    target_name: &str,
    target_level: i32,
    target_admin_level: AdminLevel,
    protected_min_level: i32,
    allow_self: bool,
) -> Option<String> {
    if target_id == admin_id {
        if allow_self {
            return None;
        }

        return Some("Action denied: you cannot use this command on yourself.".to_string());
    }

    if protected_min_level > 0 && target_level < protected_min_level {
        return Some(format!(
            "Action denied: {} is not level {}, and is protected against admin actions.",
            target_name, protected_min_level
        ));
    }

    if i32::from(target_admin_level) > i32::from(AdminLevel::Spy) {
        return Some(format!(
            "Action denied: {} is an admin, and is protected against admin actions.",
            target_name
        ));
    }

    None
}

impl World {
    /// Refuses (and explains to the admin) when the named target is protected.
    ///
    /// Returns true when the command must not continue.
    pub(super) fn deny_admin_target(
        &self,
        admin_name: &str,
        target_name: &str,
        allow_self: bool,
    ) -> bool {
        let Some(admin_id) = self.players.player_id_by_name(admin_name) else {
            return false;
        };

        self.deny_admin_target_by_id(admin_id, target_name, allow_self)
    }

    /// Refuses (and explains to the admin) when the named target is protected.
    ///
    /// Returns true when the command must not continue.
    pub(super) fn deny_admin_target_by_id(
        &self,
        admin_id: i32,
        target_name: &str,
        allow_self: bool,
    ) -> bool {
        let Some(message) = self.target_refusal_message(admin_id, target_name, allow_self) else {
            return false;
        };

        if let Some(admin) = self.players.get(&admin_id) {
            admin.handle.send_server_message(&message);
        }

        true
    }

    fn target_refusal_message(
        &self,
        admin_id: i32,
        target_name: &str,
        allow_self: bool,
    ) -> Option<String> {
        let target_id = self.players.player_id_by_name(target_name)?;
        let target = self.players.get(&target_id)?.profile.as_ref()?;

        target_refusal_message(
            admin_id,
            target_id,
            &target.name,
            target.level,
            target.admin_level,
            SETTINGS.load().moderation.protected_min_level,
            allow_self,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::target_refusal_message;
    use eolib::protocol::AdminLevel;

    #[test]
    fn denies_acting_on_self() {
        assert_eq!(
            target_refusal_message(1, 1, "admin", 10, AdminLevel::Guardian, 5, false).as_deref(),
            Some("Action denied: you cannot use this command on yourself.")
        );
    }

    #[test]
    fn allows_self_lookup_when_requested() {
        assert_eq!(
            target_refusal_message(1, 1, "admin", 10, AdminLevel::Guardian, 5, true),
            None
        );
    }

    #[test]
    fn denies_targets_below_the_protected_level() {
        assert_eq!(
            target_refusal_message(1, 2, "bob", 4, AdminLevel::Player, 5, false).as_deref(),
            Some("Action denied: bob is not level 5, and is protected against admin actions.")
        );
    }

    #[test]
    fn protected_level_zero_disables_the_level_check() {
        assert_eq!(
            target_refusal_message(1, 2, "bob", 1, AdminLevel::Player, 0, false),
            None
        );
    }

    #[test]
    fn denies_targets_that_are_admins_above_spy() {
        assert_eq!(
            target_refusal_message(1, 2, "bob", 10, AdminLevel::LightGuide, 5, false).as_deref(),
            Some("Action denied: bob is an admin, and is protected against admin actions.")
        );
    }

    #[test]
    fn allows_regular_targets_and_spies() {
        assert_eq!(
            target_refusal_message(1, 2, "bob", 5, AdminLevel::Player, 5, false),
            None
        );
        assert_eq!(
            target_refusal_message(1, 2, "bob", 5, AdminLevel::Spy, 5, false),
            None
        );
    }
}
