// SPDX-License-Identifier: CC0-1.0

//! The `statusReason` that accompanies a job queue's `status`.
//!
//! `JobQueueDetail$statusReason` is "a short, human-readable string to provide additional
//! details for the current status of the job queue"
//! (`smithy_query(query="shape", shape="JobQueueDetail")`): the documented COMPANION of
//! `status`, so a reader that reports the status reports the detail the service publishes
//! for it. AWS Batch words that detail for the settled, healthy status as
//! [`JOB_QUEUE_HEALTHY_REASON`] — fixed text for the healthy state, nothing per-run in it.
//!
//! A queue the clock still owes a move (the `CREATING` a create leaves, the `UPDATING` an
//! update leaves, the `DELETING` a delete writes) has no such published detail, so none is
//! invented for it: the member is then whatever the record carries, which for a queue
//! nothing has published a reason for is nothing at all.

use super::*;

/// The `statusReason` of a job queue in the settled, healthy status: the fixed text AWS
/// Batch publishes beside [`STATUS_VALID`], carrying no value of any one queue or run.
pub const JOB_QUEUE_HEALTHY_REASON: &str = "JobQueue Healthy";

impl JobQueue {
    /// The `JobQueueDetail$statusReason` a reader reports for this queue: the reason the
    /// record carries, else the one the service publishes for the status it is in.
    ///
    /// The stored reason wins, so a detail a later rule writes onto the record (an `INVALID`
    /// queue's own explanation, say) is reported as written rather than overwritten by the
    /// status-derived one.
    pub fn described_status_reason(&self) -> Option<String> {
        self.status_reason
            .clone()
            .or_else(|| job_queue_status_reason(&self.status).map(str::to_string))
    }
}

/// The `statusReason` AWS Batch publishes for a job queue whose `JQStatus` is `status`, or
/// `None` for a status it publishes no fixed detail for.
pub fn job_queue_status_reason(status: &str) -> Option<&'static str> {
    (status == STATUS_VALID).then_some(JOB_QUEUE_HEALTHY_REASON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the published detail accompanies the healthy status, and no other.
    #[test]
    fn only_the_settled_healthy_status_publishes_a_fixed_detail() {
        // One hand-written row per value the model's `JQStatus` enum declares
        // (`crate::ops::types::J_Q_STATUS_VALUES`), plus a value it does not. The expected
        // answers are spelled out rather than derived, so a change of the rule fails here.
        let rows: &[(&str, Option<&str>)] = &[
            ("CREATING", None),
            ("UPDATING", None),
            ("VALID", Some("JobQueue Healthy")),
            ("INVALID", None),
            ("DELETING", None),
            ("DELETED", None),
            ("NOT_A_MODELLED_STATUS", None),
        ];
        // The table covers the model's whole set: a value added to `JQStatus` later has to be
        // given its own row here before this passes again.
        for status in crate::ops::types::J_Q_STATUS_VALUES {
            assert!(
                rows.iter().any(|(named, _)| named == status),
                "case {status:?}: every JQStatus value needs a row, got {rows:?}"
            );
        }
        for (status, expected) in rows {
            let actual = job_queue_status_reason(status);
            assert_eq!(
                actual, *expected,
                "case {status:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the reason the record carries is what a reader reports; the published one fills
    /// in only where the record carries none.
    #[test]
    fn a_stored_reason_is_what_the_reader_reports() {
        // Rows differ along what the record carries and which status it is in.
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "a settled queue with no stored reason",
                STATUS_VALID,
                None,
                Some(JOB_QUEUE_HEALTHY_REASON),
            ),
            (
                "a settled queue whose record carries its own reason",
                STATUS_VALID,
                Some("a reason the record carries"),
                Some("a reason the record carries"),
            ),
            (
                "a queue the clock still owes its create",
                STATUS_CREATING,
                None,
                None,
            ),
            (
                "a queue the clock still owes its update",
                STATUS_UPDATING,
                None,
                None,
            ),
            (
                "a queue whose deletion is owed",
                STATUS_DELETING,
                Some("the delete's own reason"),
                Some("the delete's own reason"),
            ),
        ];
        for (case, status, stored, expected) in rows {
            let queue = JobQueue {
                name: "jq".to_string(),
                arn: "arn".to_string(),
                state: STATE_ENABLED.to_string(),
                status: (*status).to_string(),
                status_reason: stored.map(str::to_string),
                status_due_at: None,
                priority: 1,
                scheduling_policy_arn: None,
                compute_environment_order: Vec::new(),
                service_environment_order: None,
                job_queue_type: None,
                tags: None,
                job_state_time_limit_actions: None,
            };
            let actual = queue.described_status_reason();
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
