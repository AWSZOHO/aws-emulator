// SPDX-License-Identifier: CC0-1.0

//! How a certificate's sorted-on value is RENDERED, for the reads that order
//! certificates by a field the caller names (`ListCertificates`, `SearchCertificates`).
//!
//! An order is a total order over values of several types — instants, flags and strings —
//! so each is rendered as a string that compares the way the value does, and the ORDER of
//! two certificates on one field is then the order of their renderings. Rendered here
//! once, so two operations ordering on the same stored member put the same two
//! certificates in the same sequence.

use std::time::SystemTime;

/// A flag as a sort key: `false` before `true` ascending.
pub fn flag_sort_key(value: bool) -> String {
    if value { "1" } else { "0" }.to_string()
}

/// An instant as a sort key: fixed-width epoch seconds and nanoseconds, so comparing
/// the renderings compares the instants. An absent instant renders as the empty
/// string, which sorts before every rendered instant.
///
/// Read off the STORED instant at its own resolution, not at the resolution a response
/// publishes it at ([`crate::state::to_date_time`], thousandths of a second): an ORDER is
/// a total order this service imposes, so two records whose instants fall in one
/// published millisecond still order by the instants they were actually recorded at,
/// while a FILTER compares a record against a bound the CALLER named and therefore keeps
/// comparing what the caller can see.
///
/// The seconds are biased into the unsigned range before they are padded, so the
/// rendering stays monotonic over the whole signed domain: a negative decimal does not
/// sort lexicographically in instant order. (An instant before the epoch renders as the
/// epoch itself, exactly as a response reports one, so no stored record reaches the
/// negative range — the bias is what keeps this key correct if one ever does.)
pub fn instant_sort_key(at: Option<SystemTime>) -> String {
    match at {
        None => String::new(),
        Some(at) => {
            let since_epoch = at
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default();
            let secs = i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX);
            let biased = i128::from(secs) - i128::from(i64::MIN);
            format!("{biased:020}.{:09}", since_epoch.subsec_nanos())
        }
    }
}
