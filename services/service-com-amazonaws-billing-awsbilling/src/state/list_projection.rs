// SPDX-License-Identifier: CC0-1.0

//! What a stored list projects to when the member the model carries it on is
//! optional.
//!
//! Several reads of this service hold a list of entries beside a record and
//! report it on a member the model leaves optional, and all of them report the
//! same thing about a record with nothing recorded in that list: the member is
//! ABSENT rather than an empty list, because "nothing recorded" is what an empty
//! stored list means and what an absent optional member says — "an empty or
//! absent value indicates that no restrictions apply"
//! (`PrivatePricingAddendum$contractRestrictions`), and "this value is present
//! only when `attestationStatus` is `REJECTED`"
//! (`InvestmentAttestation$rejectionReasons`).
//!
//! Which members a read projects this way stays beside that read, next to the
//! modelled member they are reported on; what an empty stored list projects to
//! is this one computation, so no two reads can report an unrecorded list two
//! ways.

/// A stored list as an optional modelled list: absent when nothing is recorded,
/// otherwise the entries exactly as they are recorded.
pub fn optional_list<Entry>(entries: Vec<Entry>) -> Option<Vec<Entry>> {
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}
