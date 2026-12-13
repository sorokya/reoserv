use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};

/// IPs that are never subject to reconnect throttling or malformed-packet blocks.
///
/// The original server's `Logins::HandleAddress` lets `127.0.0.1` through
/// unconditionally; IPv6 loopback and the IPv4-mapped form are treated the same way.
pub fn is_exempt(ip: &str) -> bool {
    matches!(ip, "127.0.0.1" | "::1" | "::ffff:127.0.0.1")
}

/// IPs that bypass a full server, like the original's reserved VIP/DEV account
/// IPs (`Logins::IsReservedIp`). Localhost is always reserved.
pub fn is_reserved_ip(ip: &str, reserved_ips: &[String]) -> bool {
    is_exempt(ip) || reserved_ips.iter().any(|reserved| reserved == ip)
}

/// Whether a new connection from `ip` that last connected at `last_connect`
/// must wait. `limit_seconds == 0` disables the throttle and exempt IPs are
/// never throttled. This mirrors the original's 12-second block: the connection
/// is allowed once that many seconds have elapsed.
pub fn is_reconnect_blocked(
    ip: &str,
    last_connect: Option<DateTime<Utc>>,
    limit_seconds: i64,
    now: DateTime<Utc>,
) -> bool {
    !is_exempt(ip)
        && limit_seconds != 0
        && last_connect
            .is_some_and(|last_connect| (now - last_connect).num_seconds() < limit_seconds)
}

#[derive(Debug)]
pub struct ConnectionLog {
    entries: HashMap<String, Entry>,
}

impl ConnectionLog {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn get_num_of_connections(&self, ip: &str) -> i32 {
        match self.entries.get(ip) {
            Some(entry) => entry.connections,
            None => 0,
        }
    }

    pub fn get_last_connect(&self, ip: &str) -> Option<DateTime<Utc>> {
        self.entries.get(ip).and_then(|entry| entry.last_connect)
    }

    pub fn len(&self) -> i32 {
        self.entries.values().map(|entry| entry.connections).sum()
    }

    pub fn add_connection(&mut self, ip: &str) {
        self.add_connection_at(ip, Utc::now());
    }

    fn add_connection_at(&mut self, ip: &str, now: DateTime<Utc>) {
        let entry = self.entries.entry(ip.to_string()).or_default();
        entry.connections += 1;
        entry.last_connect = Some(now);
    }

    pub fn remove_connection(&mut self, ip: &str) {
        if let Some(entry) = self.entries.get_mut(ip)
            && entry.connections > 0
        {
            entry.connections -= 1;
        }
        // The entry stays behind on purpose: its last-connect time keeps
        // throttling reconnects after the connection has closed.
    }

    /// Blocks an IP after malformed traffic for `seconds` seconds.
    pub fn block_malformed(&mut self, ip: &str, seconds: i64) {
        self.block_malformed_at(ip, seconds, Utc::now());
    }

    fn block_malformed_at(&mut self, ip: &str, seconds: i64, now: DateTime<Utc>) {
        if is_exempt(ip) || seconds <= 0 {
            return;
        }

        let blocked_until = now + Duration::seconds(seconds);
        let entry = self.entries.entry(ip.to_string()).or_default();
        entry.blocked_until = Some(match entry.blocked_until {
            Some(existing) if existing > blocked_until => existing,
            _ => blocked_until,
        });
    }

    pub fn is_blocked(&self, ip: &str) -> bool {
        self.is_blocked_at(ip, Utc::now())
    }

    fn is_blocked_at(&self, ip: &str, now: DateTime<Utc>) -> bool {
        !is_exempt(ip)
            && self
                .entries
                .get(ip)
                .is_some_and(|entry| entry.blocked_until.is_some_and(|until| until > now))
    }

    /// Drops entries that are no longer needed: the IP has no open connections,
    /// is not blocked, and its last connect is older than `retention_seconds`.
    /// Called lazily from `add_connection` so the map cannot grow without bound.
    pub fn prune_expired(&mut self, now: DateTime<Utc>, retention_seconds: i64) {
        let retention = Duration::seconds(retention_seconds.max(0));
        self.entries.retain(|_, entry| {
            entry.connections > 0
                || entry.blocked_until.is_some_and(|until| until > now)
                || entry
                    .last_connect
                    .is_some_and(|last_connect| now - last_connect < retention)
        });
    }
}

impl Default for ConnectionLog {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Default)]
pub struct Entry {
    pub connections: i32,
    pub last_connect: Option<DateTime<Utc>>,
    pub blocked_until: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: i64 = 12;

    #[test]
    fn reconnect_is_throttled_after_the_connection_closes() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();

        log.add_connection_at("1.2.3.4", now);
        log.remove_connection("1.2.3.4");

        // The entry and its last-connect time survive the disconnect.
        assert_eq!(log.get_num_of_connections("1.2.3.4"), 0);
        assert_eq!(log.get_last_connect("1.2.3.4"), Some(now));
        assert!(is_reconnect_blocked(
            "1.2.3.4",
            log.get_last_connect("1.2.3.4"),
            LIMIT,
            now + Duration::seconds(1)
        ));
    }

    #[test]
    fn reconnect_is_allowed_once_the_limit_expires() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();
        log.add_connection_at("1.2.3.4", now);
        log.remove_connection("1.2.3.4");

        assert!(!is_reconnect_blocked(
            "1.2.3.4",
            log.get_last_connect("1.2.3.4"),
            LIMIT,
            now + Duration::seconds(LIMIT)
        ));
        assert!(!is_reconnect_blocked("1.2.3.4", None, LIMIT, now));
        assert!(!is_reconnect_blocked("1.2.3.4", Some(now), 0, now));
    }

    #[test]
    fn malformed_packet_blocks_the_ip() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();
        log.add_connection_at("1.2.3.4", now);
        log.remove_connection("1.2.3.4");

        log.block_malformed_at("1.2.3.4", 30, now);

        assert!(log.is_blocked_at("1.2.3.4", now + Duration::seconds(29)));
        assert!(!log.is_blocked_at("1.2.3.4", now + Duration::seconds(30)));
        // An older block does not shorten a newer one.
        log.block_malformed_at("1.2.3.4", 30, now + Duration::seconds(20));
        assert!(log.is_blocked_at("1.2.3.4", now + Duration::seconds(49)));
    }

    #[test]
    fn malformed_packet_block_is_off_when_zero() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();
        log.block_malformed_at("1.2.3.4", 0, now);
        assert!(!log.is_blocked_at("1.2.3.4", now));
    }

    #[test]
    fn localhost_is_exempt() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();

        for ip in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
            assert!(is_exempt(ip));
            log.add_connection_at(ip, now);
            log.remove_connection(ip);
            log.block_malformed_at(ip, 30, now);

            assert!(!log.is_blocked_at(ip, now + Duration::seconds(1)));
            assert!(!is_reconnect_blocked(
                ip,
                log.get_last_connect(ip),
                LIMIT,
                now + Duration::seconds(1)
            ));
        }

        assert!(!is_exempt("10.0.0.1"));
    }

    #[test]
    fn expired_entries_are_pruned() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();

        log.add_connection_at("1.2.3.4", now);
        log.remove_connection("1.2.3.4");
        log.add_connection_at("5.6.7.8", now + Duration::seconds(10));

        // A closed, unblocked entry older than the retention is dropped, while
        // the open connection and the recent entry are kept.
        log.prune_expired(now + Duration::seconds(31), 30);
        assert!(log.get_last_connect("1.2.3.4").is_none());
        assert!(log.get_last_connect("5.6.7.8").is_some());
        assert_eq!(log.get_num_of_connections("5.6.7.8"), 1);
    }

    #[test]
    fn blocked_entries_are_not_pruned() {
        let now = Utc::now();
        let mut log = ConnectionLog::new();

        log.add_connection_at("1.2.3.4", now);
        log.remove_connection("1.2.3.4");
        log.block_malformed_at("1.2.3.4", 30, now);

        log.prune_expired(now + Duration::seconds(10), 5);
        assert!(log.is_blocked_at("1.2.3.4", now + Duration::seconds(10)));

        log.prune_expired(now + Duration::seconds(31), 5);
        assert!(log.get_last_connect("1.2.3.4").is_none());
    }

    #[test]
    fn reserved_ips_include_localhost_and_the_configured_list() {
        let reserved = vec!["10.0.0.5".to_string()];

        assert!(is_reserved_ip("127.0.0.1", &reserved));
        assert!(is_reserved_ip("10.0.0.5", &reserved));
        assert!(!is_reserved_ip("10.0.0.6", &reserved));
    }
}
