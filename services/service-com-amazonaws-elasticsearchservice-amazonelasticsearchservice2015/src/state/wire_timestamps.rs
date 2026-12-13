// SPDX-License-Identifier: CC0-1.0

//! The PRECISION every instant this surface reports is kept to, and the one
//! conversion that turns a stored instant into a wire timestamp.
//!
//! WHAT THIS SURFACE REPORTS. A timestamp member of this model targets the prelude
//! `smithy.api#Timestamp` and carries no `@timestampFormat`, so `restJson1` renders
//! it in the protocol's default form: an epoch-seconds NUMBER. That rendering writes
//! out every fractional digit the value holds (trimming trailing zeros only), so the
//! precision that reaches the wire is the precision of the value handed to the
//! encoder — and the service reports an instant to at most MILLISECOND precision,
//! three fractional digits of a second.
//!
//! WHY THE CONVERSION TRUNCATES. A record keeps the instant it was written at as a
//! [`SystemTime`] read off this host's clock, which resolves to NANOSECONDS. Handed
//! to the encoder as it is, such an instant goes onto the wire with six or seven
//! fractional digits — a value a client that round-trips the number through a
//! millisecond-precision time type cannot hold without changing it, so its
//! equality-based change detection fires on a value it never altered. The
//! sub-millisecond remainder is therefore dropped HERE, at the one place a stored
//! instant becomes a reported one, rather than per operation: every timestamp member
//! of every answer of this surface is encoded from the value this module hands back,
//! so one rule covers all of them.
//!
//! Truncation and not rounding: the instant a timestamp names never moves FORWARD, so
//! a reported `CreatedAt` still precedes everything that happened after the write it
//! belongs to.
//!
//! The stored [`SystemTime`] keeps its full resolution: it is what the clock-owed
//! transitions of this service (a package's copy, a domain's provisioning) are
//! compared against, and quantising the store would blunt those comparisons for no
//! gain.

use std::time::SystemTime;

use ::aws_smithy_types::DateTime;

/// A stored instant as the wire timestamp its member renders: the same instant, with
/// its sub-millisecond remainder dropped (see the module note).
///
/// Counted in whole milliseconds rather than through a seconds-since-the-epoch FLOAT:
/// an `f64` holds about sixteen significant digits, so a present-day instant resolves
/// to a few hundred nanoseconds in that form and a value a fraction below a
/// millisecond boundary would come back one millisecond EARLIER than it was written.
pub(crate) fn datetime_of(at: SystemTime) -> DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    // `as_millis` truncates, which is the quantisation the module note calls for.
    DateTime::from_millis(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ::aws_smithy_types::date_time::Format;

    use super::*;

    /// A second whose instants are well inside the range the wire form renders.
    const BASE_SECS: u64 = 1_700_000_000;

    /// Nanoseconds in one millisecond, the quantum a reported instant is kept to.
    const NANOS_PER_MILLI: u32 = 1_000_000;

    /// The fractional-second digits a rendering carries: the digits that follow the
    /// decimal point.
    fn fractional_digits(rendered: &str) -> usize {
        rendered
            .split_once('.')
            .map(|(_, tail)| tail.chars().take_while(char::is_ascii_digit).count())
            .unwrap_or_default()
    }

    /// RULE: every instant this surface reports is rendered at millisecond precision,
    /// and the remainder is truncated rather than rounded up.
    ///
    /// The rows span the sub-second remainder a host's clock can hand over: none at
    /// all, a remainder below one millisecond (which quantises to nothing), the
    /// largest such remainder, exactly one millisecond, a remainder with digits in
    /// every decimal place, one just under a half-millisecond boundary (which rounding
    /// would carry and truncation does not), and the largest a nanosecond clock can
    /// produce.
    #[test]
    fn a_reported_instant_carries_at_most_three_fractional_digits() {
        let rows: [(&str, u32); 7] = [
            ("a whole second", 0),
            ("one nanosecond", 1),
            ("just under one millisecond", 999_999),
            ("exactly one millisecond", 1_000_000),
            ("digits in every decimal place", 123_456_789),
            ("just under a millisecond boundary", 499_999_999),
            ("the largest remainder a nanosecond clock gives", 999_999_999),
        ];

        for (case, nanos) in rows {
            let at = SystemTime::UNIX_EPOCH + Duration::new(BASE_SECS, nanos);
            let reported = datetime_of(at);

            assert_eq!(
                reported.subsec_nanos() % NANOS_PER_MILLI,
                0,
                "case {case:?}: expected a reported instant to hold whole milliseconds, got \
                 {} subsecond nanoseconds",
                reported.subsec_nanos()
            );
            assert_eq!(
                reported.secs(),
                i64::try_from(BASE_SECS).expect("a representable second"),
                "case {case:?}: expected the whole second to survive, got {}",
                reported.secs()
            );
            assert_eq!(
                reported.subsec_nanos(),
                nanos / NANOS_PER_MILLI * NANOS_PER_MILLI,
                "case {case:?}: expected the remainder truncated and never rounded up, got {}",
                reported.subsec_nanos()
            );

            let rendered = reported
                .fmt(Format::EpochSeconds)
                .unwrap_or_else(|error| panic!("case {case:?}: the epoch form renders ({error})"));
            assert!(
                fractional_digits(&rendered) <= 3,
                "case {case:?}: expected at most three fractional digits in the epoch-seconds \
                 form, got {rendered:?}"
            );
        }
    }

    /// RULE (ordering): quantising never moves an instant forward, and two instants
    /// at least a millisecond apart stay apart — so a `LastUpdatedAt` the clock set
    /// after a `CreatedAt` is still reported after it.
    #[test]
    fn a_reported_instant_never_moves_forward_and_keeps_its_order() {
        // (case, the nanoseconds the earlier instant carries, the span to the later one)
        let rows: [(&str, u32, Duration); 4] = [
            ("a whole millisecond apart", 0, Duration::from_millis(1)),
            (
                "a sub-millisecond remainder on both",
                999_999,
                Duration::from_millis(5),
            ),
            (
                "the later instant one second on",
                500_000,
                Duration::from_secs(1),
            ),
            (
                "digits in every decimal place",
                123_456_789,
                Duration::from_millis(250),
            ),
        ];

        for (case, nanos, span) in rows {
            let earlier = SystemTime::UNIX_EPOCH + Duration::new(BASE_SECS, nanos);
            let later = earlier + span;
            let (reported_earlier, reported_later) = (
                reported_nanos(&datetime_of(earlier)),
                reported_nanos(&datetime_of(later)),
            );

            let held = earlier
                .duration_since(SystemTime::UNIX_EPOCH)
                .expect("an instant after the epoch");
            let held_nanos = i128::try_from(held.as_nanos()).expect("a representable instant");
            assert!(
                reported_earlier <= held_nanos,
                "case {case:?}: expected the reported instant not to move forward of \
                 {held_nanos} nanoseconds since the epoch, got {reported_earlier}"
            );
            assert!(
                reported_earlier < reported_later,
                "case {case:?}: expected {reported_earlier} to be reported before \
                 {reported_later} nanoseconds since the epoch"
            );
        }
    }

    /// `reported` as nanoseconds since the epoch, the one scale the two instants of a
    /// row and the instant they were taken from are compared on.
    fn reported_nanos(reported: &DateTime) -> i128 {
        i128::from(reported.secs()) * 1_000_000_000 + i128::from(reported.subsec_nanos())
    }
}
