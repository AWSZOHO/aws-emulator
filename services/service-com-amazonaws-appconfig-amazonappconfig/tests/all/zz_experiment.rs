// SPDX-License-Identifier: CC0-1.0

//! A PROBE of the one thing both ends of a rollback must agree on: WHAT ASKED FOR IT.
//!
//! The rule under test: a rollback is one act of the service, so the entry that records its
//! COMPLETION reports the same cause as the entry that recorded its START. "Events can be
//! triggered by a user, AppConfig, an Amazon CloudWatch alarm, or an internal error"
//! (`smithy_query(query="shape",shape="DeploymentEvent")`) describes what CAUSED the event,
//! and what caused the rollback to finish is what caused it to begin — so a client auditing
//! why a rollout was withdrawn reads either end of `Deployment$EventLog` and gets the same
//! answer, and an alarm-driven withdrawal is never reported as the service's own.
//!
//! The rows span the whole of that enum: each of its four members as the cause recorded on the
//! rollback's start, plus a start that records no cause at all — which is AppConfig's own
//! schedule working the deployment through, the member that stands for the service itself.
//!
//! Driven over the deployment RECORD at instants this file names, because the completion is a
//! transition the clock owes and nothing here waits for it.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::new_deployment;

/// Long enough after the rollback began for its completion to be due: the span is the
/// service's own and far shorter than this, so a record read here has settled.
const SETTLED_AFTER: Duration = Duration::from_secs(5);

/// The `DeploymentEventType` values this probe reads off the log.
const ROLLBACK_STARTED: &str = "ROLLBACK_STARTED";
/// See [`ROLLBACK_STARTED`].
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";

/// The strategy the rows roll back out of: no rollout window and a declared bake, so the
/// deployment is in flight — the one thing a rollback needs — when the row begins it.
fn paced_by() -> DeploymentStrategy {
    DeploymentStrategy {
        id: "cause01".to_string(),
        name: "caused".to_string(),
        description: None,
        deployment_duration_in_minutes: 0,
        growth_type: state::GROWTH_LINEAR.to_string(),
        growth_factor: 100.0,
        final_bake_time_in_minutes: 1,
        replicate_to: state::REPLICATE_TO_NONE.to_string(),
        tags: HashMap::new(),
    }
}

/// The `TriggeredBy` of the newest event of `event_type` on a deployment's log.
fn attribution(deployment: &Deployment, event_type: &str) -> String {
    deployment
        .event_log
        .iter()
        .rev()
        .find(|event| event.event_type.as_deref() == Some(event_type))
        .unwrap_or_else(|| panic!("the log must carry a {event_type} entry"))
        .triggered_by
        .clone()
        .unwrap_or_default()
}

/// RULE: whatever recorded the start of a rollback owns its completion too.
#[test]
fn a_rollbacks_completion_reports_the_cause_its_start_reported() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    // Every member of `TriggeredBy`, and the start that records none — the case AppConfig's
    // own schedule leaves, which reports the service.
    let rows: [(&str, Option<&str>, &str); 5] = [
        ("a caller's own request", Some("USER"), "USER"),
        ("AppConfig's own schedule", Some("APPCONFIG"), "APPCONFIG"),
        (
            "a monitored CloudWatch alarm",
            Some("CLOUDWATCH_ALARM"),
            "CLOUDWATCH_ALARM",
        ),
        (
            "an error that stopped the monitoring",
            Some("INTERNAL_ERROR"),
            "INTERNAL_ERROR",
        ),
        ("a start recording no cause at all", None, "APPCONFIG"),
    ];

    for (case, recorded, expected) in rows {
        let mut deployment = Deployment::start(new_deployment(), &paced_by(), started_at);
        deployment
            .begin_rollback(started_at)
            .unwrap_or_else(|refusal| {
                panic!("case {case:?}: a deployment in flight can be rolled back, got {refusal:?}")
            });
        // What asked for this rollback, as the path that started it records it on the entry
        // the rollback's start logged.
        if let Some(event) = deployment.event_log.last_mut() {
            event.triggered_by = recorded.map(ToString::to_string);
        }
        let started_by = attribution(&deployment, ROLLBACK_STARTED);
        assert_eq!(
            started_by,
            recorded.unwrap_or_default(),
            "case {case:?}: the rollback's start must record the cause it was given, got \
             {started_by:?}"
        );

        // The completion is the clock's, and it reports the same cause.
        deployment.materialize(started_at + SETTLED_AFTER);
        assert_eq!(
            deployment.state,
            state::DEPLOYMENT_ROLLED_BACK,
            "case {case:?}: the rollback settles on its own, got {:?}",
            deployment.state
        );
        let completed_by = attribution(&deployment, ROLLBACK_COMPLETED);
        assert_eq!(
            completed_by, expected,
            "case {case:?}: the rollback's completion must report the cause its start \
             reported, expected {expected:?}, got {completed_by:?}"
        );
    }
}
