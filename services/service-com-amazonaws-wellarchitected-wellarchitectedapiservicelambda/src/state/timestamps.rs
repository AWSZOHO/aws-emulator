// SPDX-License-Identifier: CC0-1.0

//! The granularity this service reports an instant at.
//!
//! Every modelled `Timestamp` member this service answers in the protocol's default
//! epoch-seconds form — a workload's `UpdatedAt`, a lens's `CreatedAt`, a milestone's
//! `RecordedAt`, a profile's instants, every member the model leaves without a
//! `@timestampFormat` (`smithy_query(query="shape", shape="Workload")`) — is the whole
//! epoch SECOND the stored instant falls in, so a response never carries a fraction of a
//! second. The conversion lives here, in ONE place, so no two projections of the same
//! stored instant can report it at different precision.
//!
//! The agent API's instants are modelled `@timestampFormat("date-time")`
//! (`smithy_query(query="shape", shape="AgentProfileSummary")`), a calendar string rather
//! than an epoch count, and they carry the schedule of a job whose transitions are owed at
//! sub-second spans; they are rendered at the precision they are recorded at.

use std::time::SystemTime;

/// `instant` as the epoch SECOND it falls in — the granularity this service reports an
/// instant at, so a reported timestamp never carries a fraction of a second.
///
/// An instant before the epoch has no epoch second to report, and this service records
/// none: every instant it holds is either read off the clock or seeded from a whole second.
pub fn epoch_seconds(instant: SystemTime) -> i64 {
    instant
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| {
            i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX)
        })
}

/// `instant` as the timestamp a response carries it in: the whole epoch second it falls in.
///
/// The ONE place this service renders a stored instant as a modelled `Timestamp`, so a read
/// of a resource and a listing of it cannot report the same stored instant differently.
pub fn whole_second_timestamp(instant: SystemTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_secs(epoch_seconds(instant))
}
