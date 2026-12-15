// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is reported at.
//!
//! Each of this service's timestamp members targets `DateType`
//! (`smithy_query(query="shape",shape="DateType")`), and this service answers over a JSON
//! protocol whose default timestamp form is the epoch-seconds NUMBER
//! (`smithy_query(query="service_info")`). AWS writes that number at MILLISECOND
//! precision — at most three fractional digits — while the host clock this emulator reads
//! resolves to nanoseconds, so a timestamp built straight from a stored `SystemTime` goes on
//! the wire with six or seven fractional digits: a width AWS never emits, which a client
//! parsing the value with a millisecond-precision date type either truncates or fails on.
//!
//! So every instant reported by this service passes through [`reported_instant`], which is
//! the one place that resolution is stated. The instant itself is the stored one — nothing
//! here invents or re-reads a clock.

use super::*;

/// The modelled timestamp for the stored instant `at`, at the millisecond resolution this
/// service reports an instant at.
///
/// Built from whole epoch MILLISECONDS, so the epoch-seconds number every `DateType` member
/// of this service travels as carries at most three fractional digits. A finer instant is
/// carried down to the millisecond it falls IN rather than rounded to the nearest one: that
/// millisecond is never after the instant itself ([`epoch_millis`] states it for both sides of
/// the epoch), so an instant reported twice — on a create echo and on the read that follows it
/// — is reported as the same value, and a reported instant never runs ahead of the clock the
/// call was served under.
pub fn reported_instant(at: SystemTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(epoch_millis(at))
}

/// The whole epoch millisecond `at` falls IN, saturating at the ends of the range a
/// millisecond count can be held in rather than wrapping.
///
/// The millisecond an instant falls in is the one at or BELOW it on both sides of the epoch,
/// so an instant before the epoch is carried down to the millisecond below it rather than up
/// toward zero: the duration back to the epoch is rounded UP before it is negated.
fn epoch_millis(at: SystemTime) -> i64 {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        Err(before) => {
            let back = before.duration();
            let whole = i64::try_from(back.as_millis()).unwrap_or(i64::MAX);
            let rounded_up = if back.subsec_nanos() % 1_000_000 == 0 {
                whole
            } else {
                whole.saturating_add(1)
            };
            rounded_up.checked_neg().unwrap_or(i64::MIN)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a reported instant carries at most three fractional digits of a second,
    /// whatever sub-second part the stored instant holds.
    ///
    /// The rows span what the rule generalises over: the sub-second part of the instant
    /// (none at all, whole milliseconds, a microsecond part, a nanosecond part, and a part
    /// one nanosecond short of the next second) and the epoch itself.
    #[test]
    fn a_reported_instant_is_truncated_to_the_millisecond_it_falls_in() {
        // (case, the nanoseconds past 1 700 000 000 the stored instant holds, the
        // milliseconds the reported instant is owed)
        let rows: [(&str, u32, i64); 6] = [
            ("an instant on the second", 0, 1_700_000_000_000),
            ("whole milliseconds", 161_000_000, 1_700_000_000_161),
            ("a microsecond part", 675_881_000, 1_700_000_000_675),
            ("a nanosecond part", 760_649_412, 1_700_000_000_760),
            ("a nanosecond short of the next second", 999_999_999, 1_700_000_000_999),
            ("under a millisecond", 999_999, 1_700_000_000_000),
        ];
        for (case, nanos, owed) in rows {
            let at = SystemTime::UNIX_EPOCH
                + Duration::from_secs(1_700_000_000)
                + Duration::from_nanos(u64::from(nanos));
            let reported = reported_instant(at);
            let millis = reported
                .to_millis()
                .unwrap_or_else(|error| panic!("case {case:?}: a reported instant is a number of milliseconds: {error}"));
            assert_eq!(
                millis, owed,
                "case {case:?}: expected {owed} epoch milliseconds, got {millis}"
            );
            assert_eq!(
                reported.subsec_nanos() % 1_000_000,
                0,
                "case {case:?}: a reported instant holds whole milliseconds, got {} nanoseconds",
                reported.subsec_nanos()
            );
        }
    }

    /// RULE: the epoch itself is reported as the epoch, and an instant BEFORE it is carried
    /// down to the millisecond below it, so the truncation is of the sub-second part alone
    /// and a reported instant never runs ahead of the one it stands for.
    #[test]
    fn the_epoch_is_reported_as_the_epoch() {
        let reported = reported_instant(SystemTime::UNIX_EPOCH);
        assert_eq!(
            reported.to_millis().ok(),
            Some(0),
            "case \"the epoch\": expected 0 epoch milliseconds, got {reported:?}"
        );

        // (case, the nanoseconds BEFORE the epoch the instant stands at, the milliseconds it
        // is owed)
        let before: [(&str, u64, i64); 3] = [
            ("a whole millisecond before the epoch", 1_000_000, -1),
            ("a microsecond before the epoch", 1_000, -1),
            ("two and a half milliseconds before the epoch", 2_500_000, -3),
        ];
        for (case, nanos, owed) in before {
            let at = SystemTime::UNIX_EPOCH - Duration::from_nanos(nanos);
            let millis = reported_instant(at).to_millis().ok();
            assert_eq!(
                millis,
                Some(owed),
                "case {case:?}: expected {owed} epoch milliseconds, got {millis:?}"
            );
        }
    }
}
