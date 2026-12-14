// SPDX-License-Identifier: CC0-1.0

//! The instants a Flux query names and an annotated-CSV answer reports, in the one reading
//! and the one rendering both sides share.
//!
//! A Flux time literal is RFC 3339 (`2026-01-01T00:00:00Z`, with or without a fraction and
//! with any of the offsets the format admits) and an annotated-CSV `dateTime:RFC3339` cell
//! is the same form, so both go through here: the calendar arithmetic is
//! [`aws_smithy_types::DateTime`]'s — the RFC-3339 implementation the rest of this emulator
//! renders its timestamp members with — and this module only converts between it and the
//! nanosecond instants the points are stored at.

/// How many nanoseconds one second is.
pub const NANOS_PER_SECOND: i64 = 1_000_000_000;

/// The instant `text` names, in nanoseconds since the Unix epoch, or `None` when it is not
/// an RFC-3339 timestamp.
///
/// A date with no time part (`2026-01-01`, which Flux admits) is read at midnight UTC, and
/// an offset suffix is honoured, so `2026-01-01T01:00:00+01:00` is the same instant as
/// `2026-01-01T00:00:00Z`.
#[must_use]
pub fn parsed(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let dated;
    let full = if trimmed.contains('T') || trimmed.contains('t') {
        trimmed
    } else {
        dated = format!("{trimmed}T00:00:00Z");
        dated.as_str()
    };
    let (civil, offset) = ::service_common::rfc3339::split_utc_offset(full)?;
    let parsed = ::aws_smithy_types::DateTime::from_str(
        &format!("{civil}Z"),
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .ok()?;
    let secs = parsed.secs().checked_sub(offset)?;
    secs.checked_mul(NANOS_PER_SECOND)?
        .checked_add(i64::from(parsed.subsec_nanos()))
}

/// The RFC-3339 rendering of the instant `nanos` nanoseconds after the Unix epoch, with the
/// fraction carried to nanosecond precision — the precision the points are stored at, and
/// the one InfluxDB writes a `dateTime:RFC3339` cell with.
#[must_use]
pub fn rendered(nanos: i64) -> String {
    let secs = nanos.div_euclid(NANOS_PER_SECOND);
    let subsec = nanos.rem_euclid(NANOS_PER_SECOND);
    let whole = ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default();
    if subsec == 0 {
        return whole;
    }
    match whole.strip_suffix('Z') {
        Some(head) => format!("{head}.{subsec:09}Z"),
        None => whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an instant renders as RFC 3339 and reads back as the same instant, whatever
    /// its sub-second part and whichever side of the epoch it falls on.
    #[test]
    fn an_instant_round_trips_through_its_rfc3339_rendering() {
        for (case, nanos, expected) in [
            ("the epoch", 0_i64, "1970-01-01T00:00:00Z"),
            ("a whole second", 1_700_000_000_000_000_000, "2023-11-14T22:13:20Z"),
            (
                "a nanosecond past a whole second",
                1_700_000_000_000_000_001,
                "2023-11-14T22:13:20.000000001Z",
            ),
            (
                "a millisecond past a whole second",
                1_700_000_000_123_000_000,
                "2023-11-14T22:13:20.123000000Z",
            ),
            ("one nanosecond before the epoch", -1, "1969-12-31T23:59:59.999999999Z"),
            ("a whole second before the epoch", -1_000_000_000, "1969-12-31T23:59:59Z"),
        ] {
            let rendered = rendered(nanos);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
            assert_eq!(
                parsed(&rendered),
                Some(nanos),
                "case {case:?}: {rendered:?} must read back as {nanos}, got {:?}",
                parsed(&rendered)
            );
        }
    }

    /// RULE: the RFC-3339 forms a Flux time literal takes are read as the instant they
    /// name, and text that is not one of them is read as no instant at all.
    #[test]
    fn the_rfc3339_forms_a_literal_takes_are_read() {
        for (case, text, expected) in [
            ("an instant in UTC", "2026-01-01T00:00:00Z", Some(1_767_225_600_000_000_000)),
            (
                "the same instant written in an offset",
                "2026-01-01T01:00:00+01:00",
                Some(1_767_225_600_000_000_000),
            ),
            (
                "the same instant written behind UTC",
                "2025-12-31T23:00:00-01:00",
                Some(1_767_225_600_000_000_000),
            ),
            ("a date with no time part", "2026-01-01", Some(1_767_225_600_000_000_000)),
            (
                "an instant with a fraction",
                "2026-01-01T00:00:00.5Z",
                Some(1_767_225_600_500_000_000),
            ),
            ("text that is not a timestamp", "yesterday", None),
            ("an instant with no zone at all", "2026-01-01T00:00:00", None),
            ("an empty string", "", None),
        ] {
            assert_eq!(
                parsed(text),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                parsed(text)
            );
        }
    }
}
