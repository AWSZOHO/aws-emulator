// SPDX-License-Identifier: CC0-1.0

//! Which timestamp members of this model travel as a `date-time` STRING.
//!
//! The rule lives ONCE for every JSON service of this tree, in
//! `service_common::date_time_json`, which also states why a generated member schema cannot
//! carry the format itself; this module holds only the part that is THIS model's — the list
//! of members the correction covers — so the protocol seam in `service.rs` names a
//! transcription of the model rather than a literal written inline.
//!
//! This model declares BOTH timestamp forms, so the selective form of the correction is the
//! right one: all but one of its timestamp members (a channel's and an endpoint's
//! `CreatedAt` / `ModifiedAt` / `ResetAt`, a harvest job's schedule window, a manifest
//! filter's `Start` / `End` / `ClipStartTime`) target the model's format-less `Timestamp`
//! and keep the epoch-seconds form the protocol gives them.
//!
//! `tests/all/date_time_members.rs` re-derives the list below from the shipped model file,
//! so it cannot drift from a model refresh, and
//! `tests/all/dash_availability_start_time.rs` pins the wire form the correction produces.

/// Every member of this model that declares `@timestampFormat("date-time")`, by the
/// absolute member id its generated member schema carries (`"<namespace>#<Shape>$<member>"`).
///
/// One member does:
/// `DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime`
/// (`smithy_query(query="shape", shape="DashAvailabilityStartTimeConfiguration")` reports
/// `"timestampFormat": "date-time"` on it), the instant a DASH manifest's
/// `availabilityStartTime` names.
pub const DATE_TIME_MEMBERS: &[&str] = &[
    "com.amazonaws.mediapackagev2#DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime",
];
