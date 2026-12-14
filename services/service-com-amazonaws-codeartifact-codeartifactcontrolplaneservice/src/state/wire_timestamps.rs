// SPDX-License-Identifier: CC0-1.0

//! The ONE conversion of a stored instant into the timestamp a response reports.
//!
//! Every timestamp member this model declares targets the service's own `Timestamp` shape,
//! which carries no `timestampFormat`
//! (`smithy_query(query="shape",shape="PackageGroupDescription")`), so each of them travels in
//! the restJson1 protocol's default `epoch-seconds` form: a JSON number of seconds since the
//! epoch whose fractional part CodeArtifact publishes at MILLISECOND resolution — three
//! fractional digits at most — and never finer.
//!
//! The serializer writes exactly the digits the instant it is handed carries, and the host
//! clock those instants are read from is finer than a millisecond (a microsecond reading gives
//! six or seven fractional digits), so the CONVERSION — not the clock and not the serializer —
//! is where the published resolution is applied.
//!
//! Every stored [`SystemTime`] this crate projects onto the wire goes through
//! [`wire_timestamp`], so no response can carry a precision AWS never emits, and a create echo,
//! a later read, a delete's answer and a listing summary of one resource cannot disagree about
//! the instant they report.

use std::time::{SystemTime, UNIX_EPOCH};

/// `at` as the modelled timestamp a response reports: the same instant, truncated towards the
/// epoch to the millisecond it falls in.
///
/// Truncated rather than rounded, so a reported instant never names a moment that had not
/// arrived when the record was written.
///
/// Total, because every read path in this crate reaches it: an instant too far from the epoch
/// for an epoch-millisecond count to express is reported at the furthest one that can be, and
/// an instant before the epoch as many milliseconds the other side of it. Projecting a stored
/// record is not where a request fails, so nothing here can panic.
#[must_use]
pub fn wire_timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let millis = match at.duration_since(UNIX_EPOCH) {
        Ok(since_epoch) => i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX),
        Err(before_epoch) => i64::try_from(before_epoch.duration().as_millis())
            .map(i64::saturating_neg)
            .unwrap_or(i64::MIN),
    };
    ::aws_smithy_types::DateTime::from_millis(millis)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// RULE: a reported instant keeps its milliseconds and loses every finer digit, whatever
    /// the sub-second part of the stored instant is. The rows cover the whole range that part
    /// takes: a whole second, each side of a millisecond boundary, the microsecond reading a
    /// host clock gives, and the last nanosecond of a second.
    #[test]
    fn a_reported_instant_is_truncated_to_the_millisecond_it_falls_in() {
        // (case, the stored instant's nanoseconds past a whole second, the milliseconds it
        // must report)
        let rows = [
            ("a whole second", 0_u32, 0_u32),
            ("one nanosecond past the second", 1, 0),
            ("just under one millisecond", 999_999, 0),
            ("exactly one millisecond", 1_000_000, 1),
            ("the microsecond reading a host clock gives", 633_525_600, 633),
            ("one nanosecond under the next millisecond", 633_999_999, 633),
            ("the last nanosecond of the second", 999_999_999, 999),
        ];
        let whole_second = UNIX_EPOCH + Duration::from_secs(1_796_853_727);
        for (case, nanos, millis) in rows {
            let reported = wire_timestamp(whole_second + Duration::from_nanos(u64::from(nanos)));
            assert_eq!(
                (reported.secs(), reported.subsec_nanos()),
                (1_796_853_727, millis * 1_000_000),
                "case {case:?}: expected {millis} ms past the second, got {reported:?}"
            );
        }
    }

    /// RULE: the epoch-seconds number a reported instant goes on the wire as carries at most
    /// three fractional digits, over the same range of sub-second parts — which is what a
    /// client reading the JSON number sees.
    #[test]
    fn a_reported_instant_serializes_with_at_most_three_fractional_digits() {
        // (case, nanoseconds past a whole second, the epoch-seconds number that instant must
        // serialize as)
        let rows = [
            ("a whole second", 0_u32, "1796853727"),
            ("one nanosecond past the second", 1, "1796853727"),
            ("exactly one millisecond", 1_000_000, "1796853727.001"),
            (
                "the microsecond reading a host clock gives",
                633_525_600,
                "1796853727.633",
            ),
            (
                "the last nanosecond of the second",
                999_999_999,
                "1796853727.999",
            ),
        ];
        let whole_second = UNIX_EPOCH + Duration::from_secs(1_796_853_727);
        for (case, nanos, expected) in rows {
            let reported = wire_timestamp(whole_second + Duration::from_nanos(u64::from(nanos)));
            let rendered = reported
                .fmt(::aws_smithy_types::date_time::Format::EpochSeconds)
                .unwrap_or_else(|error| panic!("case {case:?}: {error}"));
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected}, got {rendered}"
            );
        }
    }

    /// The instants no request can produce answer an instant rather than panicking: one before
    /// the epoch is reported as many milliseconds the other side of it, and one no
    /// epoch-millisecond count can express at the furthest instant that can be.
    #[test]
    fn an_instant_outside_the_ordinary_range_still_answers_an_instant() {
        let before_epoch = wire_timestamp(UNIX_EPOCH - Duration::from_millis(1_500));
        assert_eq!(
            before_epoch.to_millis().ok(),
            Some(-1_500),
            "case \"before the epoch\": expected -1500 ms, got {before_epoch:?}"
        );

        let unexpressible = wire_timestamp(UNIX_EPOCH + Duration::from_secs(u64::MAX / 1_000));
        assert_eq!(
            unexpressible.to_millis().ok(),
            Some(i64::MAX),
            "case \"past every expressible instant\": expected the furthest instant, got \
             {unexpressible:?}"
        );
    }
}
