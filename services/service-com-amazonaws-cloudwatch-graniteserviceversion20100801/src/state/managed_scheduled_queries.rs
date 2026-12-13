// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch Logs scheduled query this service manages for a LOG ALARM: the identifier it
//! is minted under, and the ARN a read of the alarm names it by.
//!
//! "When you create a log alarm, the operation creates a service-managed CloudWatch Logs
//! scheduled query that runs the query string you provide on the schedule you configure"
//! (`PutLogAlarm`), and that query's ARN is what a read of the alarm reports
//! (`ScheduledQueryConfiguration$QueryARN`).
//!
//! That query is a RESOURCE OF CLOUDWATCH LOGS, not of the alarm: its ARN is the identity a
//! client hands to the Logs operations addressed by a scheduled query (`GetScheduledQuery`,
//! `UpdateScheduledQuery`) and the one an IAM `Resource` statement names. So its resource
//! segment is an identifier this service MINTS for the query — not the alarm's name, which is
//! the caller's to choose, free to carry characters an ARN segment does not, and already the
//! segment of the alarm's own ARN ([`super::alarm_arn`]). The alarm keeps the identifier it was
//! created with ([`super::StoredLogAlarm::query_id`]), so a write that "replaces the previous
//! configuration of that alarm" reconfigures the query that is already there instead of naming
//! another one.

/// The identifier this service mints for the scheduled query it creates on a log alarm's behalf.
///
/// A UUID: the canonical hyphenated `8-4-4-4-12` lowercase-hexadecimal text, 36 characters,
/// which is the form this service hands out a minted resource identifier in
/// ([`super::anomaly_detector_reads::minted_anomaly_detector_id`]).
///
/// The bytes are the mixing every identity this service mints draws from
/// ([`super::alarm_reads::minted_bytes`]), so nothing in the identifier comes from the request:
/// two alarms configured with the same query string over the same log groups own two different
/// queries, and an alarm deleted and written again owns a query that never reproduces the
/// identifier the deleted one had.
#[must_use]
pub fn minted_scheduled_query_id() -> String {
    ::service_common::uuid_from_random_bytes(super::alarm_reads::minted_bytes())
}

/// The ARN of the CloudWatch Logs scheduled query a log alarm's configuration names:
/// `arn:aws:logs:<region>:<account>:scheduled-query:<query id>`.
///
/// The resource segment is the identifier minted for the QUERY
/// ([`minted_scheduled_query_id`]) and kept on the alarm, so the ARN is stable across reads and
/// across a write that replaces the alarm's configuration, and it names the query rather than
/// the alarm that owns it.
#[must_use]
pub fn scheduled_query_arn(region: &str, query_id: &str) -> String {
    ::engine::emulator_arn("logs", region, &format!("scheduled-query:{query_id}"))
}
