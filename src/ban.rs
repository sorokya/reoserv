use chrono::{Duration, NaiveDateTime};

/// Number of leading IPv4 octets a ban covers.
///
/// The original's admin bans (`Banned::AddBan(ip, hdid, type, duration)`) leave
/// the fourth octet unset, so every ban covers the client's whole /24.
pub const BAN_IP_OCTETS: usize = 3;

/// True when `ban_ip` covers `client_ip`.
///
/// Only the first three octets are compared. A `*` in a ban octet matches
/// anything, as the original's `IsBanned` accepts wildcards.
pub fn ip_matches_ban(ban_ip: &str, client_ip: &str) -> bool {
    let ban_octets: Vec<&str> = ban_ip.trim().split('.').collect();
    let client_octets: Vec<&str> = client_ip.trim().split('.').collect();

    if ban_octets.len() < BAN_IP_OCTETS || client_octets.len() < BAN_IP_OCTETS {
        return false;
    }

    for i in 0..BAN_IP_OCTETS {
        if ban_octets[i] != "*" && ban_octets[i] != client_octets[i] {
            return false;
        }
    }

    true
}

/// True when a non-empty hardware-id ban matches the client's hardware id.
///
/// An IP-only ban stores an empty hdid in the original's ban list and must not
/// match an empty client hdid.
pub fn hdid_matches_ban(ban_hdid: &str, client_hdid: &str) -> bool {
    !ban_hdid.is_empty() && ban_hdid == client_hdid
}

/// True when a ban entry applies to a connecting client.
///
/// The original skips an entry entirely when its first IP octet is set and
/// differs from the client's, even if the hardware id matches; a `*` first
/// octet keeps the hardware-id ban applicable from any first octet.
pub fn ban_matches_connection(
    ban_ip: &str,
    ban_hdid: &str,
    client_ip: &str,
    client_hdid: &str,
) -> bool {
    let ban_first_octet = ban_ip.trim().split('.').next().unwrap_or_default();
    let client_first_octet = client_ip.trim().split('.').next().unwrap_or_default();

    if ban_first_octet.is_empty() || client_first_octet.is_empty() {
        return false;
    }

    if ban_first_octet != "*" && ban_first_octet != client_first_octet {
        return false;
    }

    hdid_matches_ban(ban_hdid, client_hdid) || ip_matches_ban(ban_ip, client_ip)
}

/// Minutes left on a ban (`0` means permanent), or `None` when it ran out.
pub fn ban_minutes_remaining(
    duration_minutes: i32,
    created_at: NaiveDateTime,
    now: NaiveDateTime,
) -> Option<i32> {
    if duration_minutes == 0 {
        return Some(0);
    }

    let expires_at = created_at + Duration::minutes(i64::from(duration_minutes.max(0)));
    let remaining = (expires_at - now).num_minutes();
    (remaining > 0).then_some(remaining as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_ban_matches_the_whole_24() {
        assert!(ip_matches_ban("1.2.3.4", "1.2.3.4"));
        assert!(ip_matches_ban("1.2.3.4", "1.2.3.99"));
        assert!(!ip_matches_ban("1.2.3.4", "1.2.4.4"));
        assert!(!ip_matches_ban("1.2.3.4", "2.2.3.4"));
    }

    #[test]
    fn ip_ban_wildcards_match_any_octet() {
        assert!(ip_matches_ban("*.2.3.*", "9.2.3.1"));
        assert!(ip_matches_ban("1.*.3.*", "1.7.3.1"));
        assert!(!ip_matches_ban("1.*.3.*", "1.7.4.1"));
    }

    #[test]
    fn malformed_ips_do_not_match() {
        assert!(!ip_matches_ban("", "1.2.3.4"));
        assert!(!ip_matches_ban("1.2", "1.2.3.4"));
        assert!(!ip_matches_ban("1.2.3.4", "1.2"));
    }

    #[test]
    fn hdid_ban_skips_an_empty_ban_hdid() {
        assert!(hdid_matches_ban("abc", "abc"));
        assert!(!hdid_matches_ban("abc", "def"));
        assert!(!hdid_matches_ban("", ""));
    }

    #[test]
    fn hdid_bans_need_the_same_first_ip_octet() {
        assert!(ban_matches_connection("1.2.3.4", "abc", "1.9.9.9", "abc"));
        // the original skips a same-hdid ban from another first octet
        assert!(!ban_matches_connection("1.2.3.4", "abc", "2.9.9.9", "abc"));
        // a wildcard first octet does not skip
        assert!(ban_matches_connection("*.2.3.4", "abc", "2.9.9.9", "abc"));
    }

    #[test]
    fn temporary_bans_expire_and_keep_their_minutes() {
        let now = NaiveDateTime::default();
        assert_eq!(ban_minutes_remaining(0, now, now), Some(0));
        assert_eq!(
            ban_minutes_remaining(5, now, now + Duration::minutes(2)),
            Some(3)
        );
        assert_eq!(
            ban_minutes_remaining(5, now, now + Duration::minutes(5)),
            None
        );
    }
}
