// SPDX-License-Identifier: CC0-1.0

//! The off-peak window a domain comes up with when its create named no start time.
//!
//! `OffPeakWindow` is "a custom 10-hour, low-traffic window during which OpenSearch Service
//! can perform mandatory configuration changes on the domain", and states the rule for a
//! domain that asked for none: "If you don't specify a window start time, it defaults to
//! 10:00 P.M. local time" (`smithy_query(query="doc",shape="OffPeakWindow")`). The window is
//! REPORTED as a time of the UTC day — `WindowStartTime$Hours` is "the start hour of the
//! window in Coordinated Universal Time (UTC), using 24-hour time" and `$Minutes` "the start
//! minute of the window, in UTC" (`smithy_query(query="shape",shape="WindowStartTime")`) —
//! so the hour a domain reports is ten at night of the Region the domain lives in, read as a
//! UTC time of day.
//!
//! That is one derivation, not one number: the same rule gives three in the morning for a
//! Region whose standard time is five hours behind UTC, half past four in the afternoon for
//! one five and a half hours ahead, and nine in the evening for one an hour ahead. It is
//! derived here, in ONE place, from the Region the domain's record carries, so every read of
//! every domain reports the window its own Region's rule gives rather than the hour of any
//! one Region.
//!
//! The local time each Region is read at is its STANDARD time, deliberately: a Region that
//! shifts its clocks for part of the year is still read at the offset below, so the window a
//! domain reports is stable for the life of that domain rather than moving twice a year
//! under a caller that scheduled its own work around it.

use crate::ops::types::WindowStartTime;

/// The hour of the DOMAIN'S OWN Region's day the service opens an off-peak window it chose
/// itself: "it defaults to 10:00 P.M. local time", which on the 24-hour clock
/// `WindowStartTime` is read in is this hour.
const DEFAULT_LOCAL_START_HOUR: i64 = 22;

const MINUTES_PER_HOUR: i64 = 60;

const MINUTES_PER_DAY: i64 = 24 * MINUTES_PER_HOUR;

/// Each Region's own standard time, as the minutes it is AHEAD of UTC (negative for a
/// Region behind UTC).
///
/// The rule above is stated in the Region's local time, so reading it as a UTC time of day
/// needs that Region's offset and nothing else. The offset is the STANDARD-time one of the
/// place the Region is in — the Region's published location, named beside each entry — and
/// the offsets with a half hour in them are the reason the rule is carried in minutes
/// rather than whole hours.
const REGION_STANDARD_OFFSET_MINUTES: &[(&str, i64)] = &[
    // North America
    ("us-east-1", -5 * MINUTES_PER_HOUR),      // N. Virginia
    ("us-east-2", -5 * MINUTES_PER_HOUR),      // Ohio
    ("us-west-1", -8 * MINUTES_PER_HOUR),      // N. California
    ("us-west-2", -8 * MINUTES_PER_HOUR),      // Oregon
    ("us-gov-east-1", -5 * MINUTES_PER_HOUR),  // Virginia
    ("us-gov-west-1", -8 * MINUTES_PER_HOUR),  // Oregon
    ("ca-central-1", -5 * MINUTES_PER_HOUR),   // Montreal
    ("ca-west-1", -7 * MINUTES_PER_HOUR),      // Calgary
    ("mx-central-1", -6 * MINUTES_PER_HOUR),   // Queretaro
    // South America
    ("sa-east-1", -3 * MINUTES_PER_HOUR), // Sao Paulo
    // Europe
    ("eu-west-1", 0),                      // Ireland
    ("eu-west-2", 0),                      // London
    ("eu-west-3", MINUTES_PER_HOUR),       // Paris
    ("eu-central-1", MINUTES_PER_HOUR),    // Frankfurt
    ("eu-central-2", MINUTES_PER_HOUR),    // Zurich
    ("eu-south-1", MINUTES_PER_HOUR),      // Milan
    ("eu-south-2", MINUTES_PER_HOUR),      // Spain
    ("eu-north-1", MINUTES_PER_HOUR),      // Stockholm
    // Middle East and Africa
    ("af-south-1", 2 * MINUTES_PER_HOUR),  // Cape Town
    ("il-central-1", 2 * MINUTES_PER_HOUR), // Tel Aviv
    ("me-south-1", 3 * MINUTES_PER_HOUR),  // Bahrain
    ("me-central-1", 4 * MINUTES_PER_HOUR), // UAE
    // Asia Pacific
    ("ap-south-1", 5 * MINUTES_PER_HOUR + 30), // Mumbai
    ("ap-south-2", 5 * MINUTES_PER_HOUR + 30), // Hyderabad
    ("ap-southeast-3", 7 * MINUTES_PER_HOUR),  // Jakarta
    ("ap-southeast-7", 7 * MINUTES_PER_HOUR),  // Thailand
    ("ap-east-1", 8 * MINUTES_PER_HOUR),       // Hong Kong
    ("ap-east-2", 8 * MINUTES_PER_HOUR),       // Taipei
    ("ap-southeast-1", 8 * MINUTES_PER_HOUR),  // Singapore
    ("ap-southeast-5", 8 * MINUTES_PER_HOUR),  // Malaysia
    ("cn-north-1", 8 * MINUTES_PER_HOUR),      // Beijing
    ("cn-northwest-1", 8 * MINUTES_PER_HOUR),  // Ningxia
    ("ap-northeast-1", 9 * MINUTES_PER_HOUR),  // Tokyo
    ("ap-northeast-2", 9 * MINUTES_PER_HOUR),  // Seoul
    ("ap-northeast-3", 9 * MINUTES_PER_HOUR),  // Osaka
    ("ap-southeast-2", 10 * MINUTES_PER_HOUR), // Sydney
    ("ap-southeast-4", 10 * MINUTES_PER_HOUR), // Melbourne
];

/// How far ahead of UTC `region`'s own standard time runs, in minutes.
///
/// A Region this catalog does not name is read at UTC itself: the local time the rule is
/// stated in is the only thing an unnamed Region withholds, and reading it at UTC still
/// gives a window on the documented hour rather than no window at all.
fn standard_offset_minutes(region: &str) -> i64 {
    REGION_STANDARD_OFFSET_MINUTES
        .iter()
        .find(|(named, _)| *named == region)
        .map_or(0, |(_, offset)| *offset)
}

/// The start time the service assigns a domain in `region` that named none: ten at night of
/// that Region's own day, as a time of the UTC day.
pub fn default_window_start_time(region: &str) -> WindowStartTime {
    let into_utc_day =
        (DEFAULT_LOCAL_START_HOUR * MINUTES_PER_HOUR - standard_offset_minutes(region))
            .rem_euclid(MINUTES_PER_DAY);
    WindowStartTime {
        hours: into_utc_day / MINUTES_PER_HOUR,
        minutes: into_utc_day % MINUTES_PER_HOUR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten at night, Region-local, read as a UTC time of day — one row per kind of offset
    /// the catalog holds: a Region behind UTC where the window lands on the next UTC day, a
    /// Region AT UTC, one ahead of it, one whose offset has a half hour in it, and one far
    /// enough ahead that the window lands earlier the same UTC day.
    #[test]
    fn the_window_opens_at_ten_at_night_of_the_region_s_own_day() {
        let rows = [
            ("eight hours behind UTC", "us-west-2", 6, 0),
            ("five hours behind UTC", "us-east-1", 3, 0),
            ("seven hours behind UTC", "ca-west-1", 5, 0),
            ("three hours behind UTC", "sa-east-1", 1, 0),
            ("at UTC", "eu-west-1", 22, 0),
            ("an hour ahead of UTC", "eu-central-1", 21, 0),
            ("four hours ahead of UTC", "me-central-1", 18, 0),
            ("five and a half hours ahead of UTC", "ap-south-1", 16, 30),
            ("nine hours ahead of UTC", "ap-northeast-1", 13, 0),
            ("ten hours ahead of UTC", "ap-southeast-2", 12, 0),
            // A Region the catalog does not name is read at UTC itself.
            ("a Region this build does not know", "zz-nowhere-9", 22, 0),
        ];
        for (case, region, hours, minutes) in rows {
            let start = default_window_start_time(region);
            assert_eq!(
                (start.hours, start.minutes),
                (hours, minutes),
                "case {case:?} ({region}): expected {hours:02}:{minutes:02} UTC, got \
                 {:02}:{:02}",
                start.hours,
                start.minutes
            );
        }
    }

    /// Whatever the Region, the start time is a time of day: `WindowStartTime$Hours` is
    /// ranged 0..23 and `$Minutes` 0..59, so no catalogued Region can produce a window
    /// outside the shape's own bounds.
    #[test]
    fn every_region_s_window_is_a_time_of_day() {
        for (region, _) in REGION_STANDARD_OFFSET_MINUTES {
            let start = default_window_start_time(region);
            assert!(
                (0..=23).contains(&start.hours) && (0..=59).contains(&start.minutes),
                "case {region}: expected a time of day, got {start:?}"
            );
        }
    }

    /// Ten at night Region-local is the SAME instant whatever Region reports it: reading
    /// each Region's reported window back into its own local time gives that hour again.
    #[test]
    fn the_reported_window_reads_back_as_the_documented_local_hour() {
        for (region, offset) in REGION_STANDARD_OFFSET_MINUTES {
            let start = default_window_start_time(region);
            let local = (start.hours * MINUTES_PER_HOUR + start.minutes + offset)
                .rem_euclid(MINUTES_PER_DAY);
            assert_eq!(
                local,
                DEFAULT_LOCAL_START_HOUR * MINUTES_PER_HOUR,
                "case {region}: expected the reported window {start:?} to be \
                 {DEFAULT_LOCAL_START_HOUR}:00 local, got minute {local} of the local day"
            );
        }
    }
}
