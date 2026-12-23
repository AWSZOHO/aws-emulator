// SPDX-License-Identifier: CC0-1.0

//! WHEN a deployment's completion is logged, relative to the growth step that reached every
//! target.
//!
//! RULE: AppConfig completes a deployment BECAUSE its rollout reached every target and the bake
//! window it monitors afterwards elapsed, so the completion is the LAST thing the deployment's
//! schedule owes: `DeploymentEvent$OccurredAt` is "the date and time the event occurred", and
//! the completion's is strictly later than that of every `PERCENTAGE_UPDATED` the rollout logged
//! — including the step that reached 100% of the targets, which a strategy declaring no final
//! bake time would otherwise have falling at the very same instant as the completion. The log
//! AppConfig serves is "the most recent events … displayed first"
//! (`smithy_query(query="doc",shape="Deployment",member="EventLog")`), so the newest event of a
//! completed deployment is its `DEPLOYMENT_COMPLETED` and a client that orders the log by
//! `OccurredAt` reads that event last. The one deployment with no stage between its start and
//! its completion is the one the service performs INSIDE the call that asked for it, which logs
//! no growth step at all.
//!
//! The rows span what the rule generalises over: the growth TYPE, the growth factor and
//! therefore how many steps the rollout logs, the declared rollout window, and whether a final
//! bake window stands between the last step and the completion. Walked against the state records
//! at instants this file names, so nothing here waits for a span.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::new_deployment;

/// One rollout to walk: how its strategy paces the deployment, and how many
/// `PERCENTAGE_UPDATED` events that pacing logs.
struct Row {
    case: &'static str,
    growth_type: &'static str,
    growth_factor: f32,
    duration_in_minutes: i32,
    bake_in_minutes: i32,
    /// The growth steps the rollout logs a share for: one per interval of its grid, and none
    /// at all for a deployment the whole of which happens inside the call that started it.
    steps: usize,
}

/// The rows. Both growth types the model names
/// (`smithy_query(query="shape",shape="GrowthType")`), factors that take one, two, four and
/// eight intervals to reach every target, a declared bake window and none, and a strategy that
/// paces no stage at all.
const ROWS: &[Row] = &[
    Row {
        case: "a linear rollout growing by half its targets per interval, with no bake",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 50.0,
        duration_in_minutes: 1,
        bake_in_minutes: 0,
        steps: 2,
    },
    Row {
        case: "a linear rollout growing by a quarter per interval, with no bake",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 25.0,
        duration_in_minutes: 10,
        bake_in_minutes: 0,
        steps: 4,
    },
    Row {
        case: "an exponential rollout doubling its share per interval, with no bake",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 12.5,
        duration_in_minutes: 2,
        bake_in_minutes: 0,
        steps: 4,
    },
    Row {
        case: "a rollout reaching every target in its first step, with no bake",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 100.0,
        duration_in_minutes: 1,
        bake_in_minutes: 0,
        steps: 1,
    },
    Row {
        case: "a linear rollout with a final bake window to monitor",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 50.0,
        duration_in_minutes: 1,
        bake_in_minutes: 1,
        steps: 2,
    },
    Row {
        case: "a rollout with no window to pace but a bake window to monitor",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 50.0,
        duration_in_minutes: 0,
        bake_in_minutes: 1,
        steps: 2,
    },
    Row {
        case: "a strategy that paces no stage at all",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 100.0,
        duration_in_minutes: 0,
        bake_in_minutes: 0,
        // Every step of such a deployment falls due at the instant it started, which is the
        // whole deployment the service performs inside the call that asked for it: no share was
        // REACHED after that call, so no growth step is logged.
        steps: 0,
    },
];

impl Row {
    /// A strategy record with this row's pacing, as `CreateDeploymentStrategy` would store one.
    fn strategy(&self) -> DeploymentStrategy {
        DeploymentStrategy {
            id: "ordered".to_string(),
            name: "ordered".to_string(),
            description: None,
            deployment_duration_in_minutes: self.duration_in_minutes,
            growth_type: self.growth_type.to_string(),
            growth_factor: self.growth_factor,
            final_bake_time_in_minutes: self.bake_in_minutes,
            replicate_to: state::REPLICATE_TO_NONE.to_string(),
            tags: HashMap::new(),
        }
    }
}

/// One event of a served log: its type and the instant it reports, in epoch seconds.
#[derive(Debug, Clone, PartialEq)]
struct Logged {
    event_type: String,
    occurred_at: f64,
}

/// The deployment's served log — "the most recent events are displayed first" — as this file
/// reads it.
fn served_log(case: &str, deployment: &Deployment) -> Vec<Logged> {
    deployment
        .event_log_newest_first()
        .into_iter()
        .map(|event| Logged {
            event_type: event.event_type.clone().unwrap_or_else(|| {
                panic!("case {case:?}: every logged event reports its EventType, got {event:?}")
            }),
            occurred_at: event
                .occurred_at
                .map(|at| at.as_secs_f64())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every logged event reports OccurredAt, got {event:?}")
                }),
        })
        .collect()
}

#[test]
fn a_deployments_completion_is_logged_after_the_step_that_reached_every_target() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    for row in ROWS {
        let case = row.case;
        let strategy = row.strategy();
        let mut deployment = Deployment::start(new_deployment(), &strategy, started_at);
        // Walked to the far end of the schedule in the span the rollout's own intervals are
        // paced by, so every instant the schedule makes due is reached in order — and well past
        // the completion, so nothing is owed by the end of the walk.
        let interval = deployment
            .growth_interval()
            .max(state::STAGE_DURATION)
            .min(Duration::from_secs(30));
        let horizon = started_at
            + deployment.rollout_duration()
            + state::bake_duration(row.bake_in_minutes)
            + state::STAGE_DURATION * 2;
        let mut now = started_at;
        while now <= horizon {
            deployment.materialize(now);
            now += interval;
        }
        deployment.materialize(horizon);

        assert_eq!(
            deployment.state,
            state::DEPLOYMENT_COMPLETE,
            "case {case:?}: the whole schedule was walked, so the deployment is {:?}, got {:?}",
            state::DEPLOYMENT_COMPLETE,
            deployment.state
        );

        let log = served_log(case, &deployment);
        let steps: Vec<&Logged> = log
            .iter()
            .filter(|event| event.event_type == state::EVENT_PERCENTAGE_UPDATED)
            .collect();
        assert_eq!(
            steps.len(),
            row.steps,
            "case {case:?}: expected {} growth step(s) on the log, got {log:?}",
            row.steps
        );

        // The completion is the one event the newest-first log leads with.
        assert_eq!(
            log.first().map(|event| event.event_type.as_str()),
            Some(state::EVENT_DEPLOYMENT_COMPLETED),
            "case {case:?}: the newest event of a completed deployment is its completion, got \
             {log:?}"
        );
        let completed_at = log
            .first()
            .map(|event| event.occurred_at)
            .unwrap_or_else(|| panic!("case {case:?}: the log carries the completion, got {log:?}"));

        // And it is the latest instant on the log — strictly later than every growth step, so
        // ordering the log by OccurredAt puts it after the step that reached every target
        // however the client sorts the ties it would otherwise have to break.
        for event in log.iter().skip(1) {
            assert!(
                event.occurred_at <= completed_at,
                "case {case:?}: the completion at {completed_at} must be the latest instant on \
                 the log, got the {:?} at {}, log {log:?}",
                event.event_type,
                event.occurred_at
            );
        }
        for step in &steps {
            assert!(
                step.occurred_at < completed_at,
                "case {case:?}: the completion at {completed_at} must be strictly later than the \
                 growth step at {}, got the log {log:?}",
                step.occurred_at
            );
        }

        // The same statement as a client reconstructing the rollout makes it: ordered ascending
        // by OccurredAt, the log of a PACED deployment ends with the completion and starts with
        // the deployment's own start. A deployment the service performs inside the call that
        // asked for it logs its start and its completion at that one instant — it passed
        // through no stage in between — so there is no order between them to read.
        let mut ascending = log.clone();
        ascending.sort_by(|left, right| {
            left.occurred_at
                .partial_cmp(&right.occurred_at)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let ordered: Vec<&str> = ascending
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        if row.steps > 0 {
            assert_eq!(
                ordered.last().copied(),
                Some(state::EVENT_DEPLOYMENT_COMPLETED),
                "case {case:?}: the log ordered by OccurredAt ends with the completion, got \
                 {ordered:?}"
            );
            assert_eq!(
                ordered.first().copied(),
                Some(state::EVENT_DEPLOYMENT_STARTED),
                "case {case:?}: the log ordered by OccurredAt starts with the deployment's \
                 start, got {ordered:?}"
            );
        }
        assert!(
            !ordered
                .iter()
                .any(|event_type| event_type.starts_with("ROLLBACK")),
            "case {case:?}: nothing rolled this deployment back, got {ordered:?}"
        );
    }
}
