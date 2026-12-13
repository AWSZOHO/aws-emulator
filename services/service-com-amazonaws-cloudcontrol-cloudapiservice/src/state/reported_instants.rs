// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is carried at.
//!
//! A timestamp member of this API is a plain `timestamp` with no `@timestampFormat`
//! override — `ProgressEvent$EventTime`, "When the resource operation request was
//! initiated", and `ProgressEvent$RetryAfter`, "When to next request the status of this
//! resource operation request", both target `Timestamp`
//! (`smithy_query(query="shape",shape="ProgressEvent")`) — so this service's `awsJson1_0`
//! protocol carries one in the body as a JSON number of SECONDS since the epoch whose
//! fractional part is the sub-second remainder, and the finest remainder an AWS timestamp
//! states is the MILLISECOND: at most three fractional digits.
//!
//! The host clock a request record is stamped from reads far finer than that (a
//! `SystemTime` on Linux carries nanoseconds), so the remainder has to be reduced
//! somewhere, or the number on the wire carries digits no reader of this API ever sees: a
//! client that round-trips the value through a millisecond-resolution type, compares two
//! responses, keys its events by the instant or validates the response against the
//! contract matches the real service and diverges here.
//!
//! [`reported_instant`] is where it is reduced — the ONE conversion every projection of a
//! stored instant in this crate goes through, so no member and no request view can report
//! a finer remainder than another.

use std::time::SystemTime;

/// Nanoseconds in one millisecond: the unit the sub-second remainder of a reported instant
/// is a whole number of.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// The modelled timestamp for the stored instant `at`, at the millisecond resolution this
/// service reports its instants with.
///
/// The remainder is the whole millisecond the instant FALLS IN — reduced, never rounded up
/// — so a reported instant never runs ahead of the clock that stamped it, and the
/// epoch-seconds number it is serialized as carries at most three fractional digits.
pub fn reported_instant(at: SystemTime) -> ::aws_smithy_types::DateTime {
    truncated(::aws_smithy_types::DateTime::from(at))
}

/// `instant` with its sub-millisecond remainder dropped.
fn truncated(instant: ::aws_smithy_types::DateTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_secs_and_nanos(
        instant.secs(),
        instant.subsec_nanos() / NANOS_PER_MILLISECOND * NANOS_PER_MILLISECOND,
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::reported_instant;

    /// The most fractional digits an epoch-seconds number of this API may carry.
    const MAX_FRACTIONAL_DIGITS: usize = 3;

    /// How many fractional digits the rendered number `rendered` carries.
    fn fractional_digits(rendered: &str) -> usize {
        rendered
            .split_once('.')
            .map_or(0, |(_whole, fraction)| fraction.len())
    }

    /// RULE: a reported instant keeps its whole second and the whole millisecond it falls
    /// in, drops every finer digit, and never runs ahead of the instant it was taken from.
    ///
    /// The rows differ along the sub-second remainder the clock handed over — none, a whole
    /// millisecond, a microsecond remainder, a nanosecond remainder and the largest
    /// remainder a second holds — which is what the rule generalises over.
    #[test]
    fn a_reported_instant_is_truncated_to_the_millisecond_it_falls_in() {
        let rows: [(&str, Duration, u32); 5] = [
            ("an instant on the second", Duration::from_secs(1_700_000_000), 0),
            (
                "an instant on a whole millisecond",
                Duration::from_secs(1_700_000_000) + Duration::from_millis(12),
                12_000_000,
            ),
            (
                "a microsecond remainder",
                Duration::from_secs(1_700_000_000) + Duration::from_micros(12_345),
                12_000_000,
            ),
            (
                "a nanosecond remainder",
                Duration::from_secs(1_700_000_000) + Duration::from_nanos(12_345_678),
                12_000_000,
            ),
            (
                "the largest remainder a second holds",
                Duration::from_secs(1_700_000_000) + Duration::from_nanos(999_999_999),
                999_000_000,
            ),
        ];

        for (case, since_epoch, expected_nanos) in rows {
            let at = UNIX_EPOCH + since_epoch;
            let reported = reported_instant(at);
            assert_eq!(
                reported.secs(),
                1_700_000_000,
                "case {case:?}: expected the whole second to be kept, got {reported:?}"
            );
            assert_eq!(
                reported.subsec_nanos(),
                expected_nanos,
                "case {case:?}: expected the whole millisecond the instant falls in, got {}",
                reported.subsec_nanos()
            );
            assert_eq!(
                reported.subsec_nanos() % 1_000_000,
                0,
                "case {case:?}: expected a whole number of milliseconds, got {}",
                reported.subsec_nanos()
            );
        }
    }

    /// RULE: the epoch-seconds number a reported instant is serialized as carries at most
    /// three fractional digits, whatever remainder the host clock read.
    ///
    /// The rows differ along where the instant comes from: the epoch itself, a fixed
    /// instant carrying a nanosecond remainder, and the host clock this service actually
    /// stamps its records from.
    #[test]
    fn a_reported_instant_serializes_with_at_most_three_fractional_digits() {
        let rows: [(&str, SystemTime); 3] = [
            ("the epoch", UNIX_EPOCH),
            (
                "a fixed instant with a nanosecond remainder",
                UNIX_EPOCH + Duration::from_nanos(1_796_818_369_012_344_100),
            ),
            ("the host clock", SystemTime::now()),
        ];

        for (case, at) in rows {
            let reported = reported_instant(at);
            let seconds = reported.as_secs_f64();
            let rendered = ::serde_json::Number::from_f64(seconds).unwrap_or_else(|| {
                panic!("case {case:?}: expected a finite epoch-seconds number, got {seconds}")
            });
            let rendered = rendered.to_string();
            assert!(
                fractional_digits(&rendered) <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected at most millisecond resolution \
                 ({MAX_FRACTIONAL_DIGITS} fractional digits), got {rendered}"
            );
        }
    }
}
