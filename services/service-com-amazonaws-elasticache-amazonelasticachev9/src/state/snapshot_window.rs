// SPDX-License-Identifier: CC0-1.0

//! The daily backup window a backup-capable cache carries.
//!
//! `SnapshotWindow` is "the daily time range (in UTC) during which ElastiCache begins
//! taking a daily snapshot" of a cluster or of a replication group's node group, and it
//! is a member ElastiCache RESOLVES when it creates one: "If you do not specify this
//! parameter, ElastiCache automatically chooses an appropriate time range". So the
//! window lives on the record the create writes — resolved once, here — rather than only
//! where a request named one, and every projection of that record reports it.

use super::*;

/// The `SnapshotWindow` a backup-capable cache is created with when the request
/// names none.
///
/// ElastiCache "automatically chooses an appropriate time range"
/// (`CreateReplicationGroupMessage$SnapshotWindow`) — a window per resource. The
/// emulator assigns one FIXED window instead of inventing a per-resource random
/// one, the same way [`DEFAULT_MAINTENANCE_WINDOW`] and
/// [`DEFAULT_DAILY_SNAPSHOT_TIME`] are chosen, and this is that member's own
/// example (`Example: 05:00-09:00`).
pub const DEFAULT_SNAPSHOT_WINDOW: &str = "05:00-09:00";

/// Whether a cache running `engine` takes backups at all.
///
/// `SnapshotRetentionLimit` and `SnapshotWindow` are "only valid if the `Engine`
/// parameter is `redis`", which across the engine tokens a cluster may run
/// ([`ENGINES`]) means: every engine but Memcached, since Valkey is the same
/// backup-capable family.
pub fn supports_backups(engine: &str) -> bool {
    engine != "memcached"
}

/// The `SnapshotWindow` a cache running `engine` is created with, given the
/// window the request named (`requested`).
///
/// `None` only for an engine that takes no backups at all
/// ([`supports_backups`]), which is the reading
/// [`DEFAULT_SNAPSHOT_RETENTION_LIMIT`] is applied under as well. Every other
/// cache carries the window the request named, or the service's own
/// ([`DEFAULT_SNAPSHOT_WINDOW`]).
pub fn resolved_snapshot_window(engine: &str, requested: Option<String>) -> Option<String> {
    if !supports_backups(engine) {
        return None;
    }
    Some(requested.unwrap_or_else(|| DEFAULT_SNAPSHOT_WINDOW.to_string()))
}

/// True when `value` is a daily snapshot window: two UTC wall-clock times
/// separated by `-`, the form `SnapshotWindow` documents ("Example:
/// `05:00-09:00`"), each side being the same `HH:MM` point
/// [`is_daily_snapshot_time`] takes.
pub fn is_snapshot_window(value: &str) -> bool {
    value
        .split_once('-')
        .is_some_and(|(start, end)| is_daily_snapshot_time(start) && is_daily_snapshot_time(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window a create resolves, over the axis the rule generalises on: the
    /// engine (every token [`ENGINES`] holds) and whether the request named a
    /// window.
    #[test]
    fn a_backup_capable_engine_always_resolves_a_window() {
        for engine in ENGINES {
            let backs_up = engine != "memcached";
            let named = resolved_snapshot_window(engine, Some("12:00-13:00".to_string()));
            let omitted = resolved_snapshot_window(engine, None);
            assert_eq!(
                named.as_deref(),
                backs_up.then_some("12:00-13:00"),
                "case {engine} (window named): got {named:?}"
            );
            assert_eq!(
                omitted.as_deref(),
                backs_up.then_some(DEFAULT_SNAPSHOT_WINDOW),
                "case {engine} (window omitted): got {omitted:?}"
            );
        }
    }

    /// What a daily snapshot window is: the service's own choice is one, and the
    /// forms around it are not.
    #[test]
    fn a_snapshot_window_is_two_utc_clock_points() {
        for (case, value, expected) in [
            ("the service's own choice", DEFAULT_SNAPSHOT_WINDOW, true),
            ("midnight to midnight", "00:00-00:00", true),
            ("the last minute of the day", "23:59-23:59", true),
            ("an hour past the clock", "24:00-01:00", false),
            ("a minute past the clock", "05:00-05:60", false),
            ("one point only", "05:00", false),
            ("a single-digit hour", "5:00-9:00", false),
            ("a maintenance window", "sun:23:00-mon:01:30", false),
            ("nothing at all", "", false),
        ] {
            assert_eq!(
                is_snapshot_window(value),
                expected,
                "case {case:?}: expected is_snapshot_window({value:?}) = {expected}"
            );
        }
    }
}
