// SPDX-License-Identifier: CC0-1.0

//! What a SERVICE's rollout reports about the traffic its revisions hold, what a deployment
//! being REPLACED reports about the tasks it still holds, and how a service whose tasks come
//! from TASK SETS reports reaching a steady state.
//!
//! The rules under test, each over a table that spans it rather than over the one request
//! that exposed it, and all read back over the shared wire harness in [`crate::ecs_wire`]:
//!
//! * `ServiceRevisionSummary$requestedProductionTrafficWeight` ("The percentage of
//!   production traffic that is directed to this service revision") is the share of the
//!   service's PRODUCTION traffic each revision of a rollout has been given: the whole of it
//!   on ONE revision and none of it on every other. It stays on the revision the service
//!   SERVES — the one the rollout is replacing — until that rollout has reached its target,
//!   and the 0.0 is reported like the 100.0, since "no traffic yet" is an answer rather than
//!   a missing one. `$requestedTestTrafficWeight` ("The percentage of test traffic that is
//!   directed to this service revision. This value represents a snapshot of the traffic
//!   distribution and may not reflect real-time changes during active deployments. Valid
//!   values are 0.0 to 100.0.") is the snapshot the rollout STARTED from: the whole of the
//!   test traffic stays with the revision the service was already running, and the revision
//!   being rolled out holds none of it, whether or not that rollout has since taken the
//!   production traffic over. Both members are reported by every revision of every rollout,
//!   whatever deployment strategy it runs under;
//! * a `Deployment` a newer one is REPLACING ("`ACTIVE`: A service deployment that still has
//!   running tasks, but are in the process of being replaced") still holds the service's
//!   tasks: its `scale` is the whole of the service's desired count, and its
//!   `stabilityStatus` the `STEADY_STATE` it reached with them — while the rollout replacing
//!   it has taken nothing over yet;
//! * `Service$events` is "the event stream for your service", and the convergence of a
//!   service whose tasks come from a task set is its TASK SETS' convergence: the stream gets
//!   the task set's own transition and then the service's steady state, and `Service$runStatus`
//!   reports that steady state from the same instant. The task sets a SERVICE reports name it
//!   by the service's own `service/<cluster>/<name>` ARN, which parses back into the
//!   (cluster, service) pair every operation addressing a service by ARN takes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, describe_service_deployment, list, ok, poll_deployment_status,
    poll_until, present_count, register_definition, service, string, ACCOUNT, SIGNED_REGION,
};
use crate::task_sets::create_external_service;

/// The `ServiceDeploymentStatus` of a rollout that reached the steady state it was rolling
/// out.
const SUCCESSFUL: &str = "SUCCESSFUL";

/// The whole of the service's traffic, and none of it, as `Scale` measures a share.
const ALL: f64 = 100.0;
const NONE: f64 = 0.0;

/// The `(production, test)` shares one revision summary reports, with `None` for a member
/// the summary leaves out.
fn weights(summary: &Value) -> (Option<f64>, Option<f64>) {
    (
        summary["requestedProductionTrafficWeight"].as_f64(),
        summary["requestedTestTrafficWeight"].as_f64(),
    )
}

/// The service, as `DescribeServices` reports it.
async fn describe(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [name] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {body}"))
}

/// One row of the traffic table: the deployment strategy the service's rollouts run under.
struct TrafficRow {
    case: &'static str,
    name: &'static str,
    /// The `deploymentConfiguration` the create carries, or `Value::Null` for the default
    /// (rolling) strategy.
    configuration: Value,
}

/// The `(production, test)` shares a revision summary reports, named for what the revision
/// holds. Both members are reported by every revision, whatever strategy its rollout runs
/// under: the revision the rollout is REPLACING serves the production traffic and holds the
/// test snapshot until the rollout reaches its target, and then keeps that snapshot while the
/// revision the rollout put in place serves the production traffic.
const SERVES_AND_HOLDS_TEST: (Option<f64>, Option<f64>) = (Some(ALL), Some(ALL));
const HOLDS_NOTHING: (Option<f64>, Option<f64>) = (Some(NONE), Some(NONE));
const SERVES_PRODUCTION_ONLY: (Option<f64>, Option<f64>) = (Some(ALL), Some(NONE));
const HOLDS_TEST_ONLY: (Option<f64>, Option<f64>) = (Some(NONE), Some(ALL));

#[tokio::test]
async fn every_service_revision_reports_the_share_of_traffic_it_holds() {
    let router = service();
    const CASE: &str = "setup";
    let cluster = "trafficweights";
    cluster_with_capacity(&router, cluster, CASE).await;
    register_definition(&router, "trafficfamily", CASE).await;

    // The rows differ along the strategy the rollout runs under — every value of
    // `DeploymentStrategy` (smithy_query query="shape" shape="DeploymentStrategy": ROLLING,
    // BLUE_GREEN, LINEAR, CANARY), and the create that names none and takes the rolling
    // update — since the strategy is what decides HOW the traffic moves between the two
    // revisions.
    let rows: [TrafficRow; 5] = [
        TrafficRow {
            case: "a service whose create named no strategy",
            name: "trafficdefault",
            configuration: Value::Null,
        },
        TrafficRow {
            case: "a service that named the rolling strategy outright",
            name: "trafficrolling",
            configuration: json!({ "strategy": "ROLLING" }),
        },
        TrafficRow {
            case: "a blue/green service, which shifts traffic between revisions",
            name: "trafficbluegreen",
            configuration: json!({ "strategy": "BLUE_GREEN", "bakeTimeInMinutes": 0 }),
        },
        TrafficRow {
            case: "a linear service, which shifts traffic in equal steps",
            name: "trafficlinear",
            configuration: json!({ "strategy": "LINEAR" }),
        },
        TrafficRow {
            case: "a canary service, which shifts a small share first",
            name: "trafficcanary",
            configuration: json!({ "strategy": "CANARY" }),
        },
    ];

    for row in &rows {
        let case = row.case;
        let mut request = json!({
            "cluster": cluster,
            "serviceName": row.name,
            "taskDefinition": "trafficfamily",
            "desiredCount": 1,
            "launchType": "EC2",
        });
        if !row.configuration.is_null() {
            request["deploymentConfiguration"] = row.configuration.clone();
        }
        let created = ok(&router, "CreateService", request, case).await;
        let first_rollout = string(&created["service"], "currentServiceDeployment", case);

        // A service's FIRST rollout replaces nothing, so it has no source revision — and
        // until it has reached its target the revision it is rolling out holds none of the
        // traffic.
        let reported = describe_service_deployment(&router, &first_rollout, case).await;
        assert!(
            list(&reported, "sourceServiceRevisions", case).is_empty(),
            "case {case:?}: a first rollout replaces no revision, got {reported}"
        );
        assert_eq!(
            weights(&reported["targetServiceRevision"]),
            HOLDS_NOTHING,
            "case {case:?}: a rollout under way has shifted no traffic onto the revision it \
             is rolling out, got {reported}"
        );

        // Once it has reached its target, that revision serves the production traffic —
        // while the test snapshot the rollout started from stays where it was, which for a
        // first rollout is nowhere.
        let settled = poll_deployment_status(&router, &first_rollout, SUCCESSFUL, case).await;
        assert_eq!(
            weights(&settled["targetServiceRevision"]),
            SERVES_PRODUCTION_ONLY,
            "case {case:?}: the revision a rollout put in place serves the production \
             traffic, got {settled}"
        );

        // A rollout that REPLACES it: the revision it is replacing goes on serving while it
        // runs, and hands the traffic over when it reaches its target.
        let updated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": cluster,
                "service": row.name,
                "forceNewDeployment": true,
            }),
            case,
        )
        .await;
        let second_rollout = string(&updated["service"], "currentServiceDeployment", case);
        assert_ne!(
            second_rollout, first_rollout,
            "case {case:?}: the update starts a rollout of its own, got {updated}"
        );
        let reported = describe_service_deployment(&router, &second_rollout, case).await;
        let sources = list(&reported, "sourceServiceRevisions", case);
        assert_eq!(
            sources.len(),
            1,
            "case {case:?}: expected the revision this rollout is replacing, got {reported}"
        );
        assert_eq!(
            weights(&sources[0]),
            SERVES_AND_HOLDS_TEST,
            "case {case:?}: the revision being replaced serves the traffic until the rollout \
             reaches its target, got {reported}"
        );
        assert_eq!(
            weights(&reported["targetServiceRevision"]),
            HOLDS_NOTHING,
            "case {case:?}: the revision being rolled out holds none of it yet, got \
             {reported}"
        );

        let settled = poll_deployment_status(&router, &second_rollout, SUCCESSFUL, case).await;
        let sources = list(&settled, "sourceServiceRevisions", case);
        assert_eq!(
            weights(&sources[0]),
            HOLDS_TEST_ONLY,
            "case {case:?}: the revision it replaced hands the production traffic over and \
             keeps the test snapshot, got {settled}"
        );
        assert_eq!(
            weights(&settled["targetServiceRevision"]),
            SERVES_PRODUCTION_ONLY,
            "case {case:?}: the revision it put in place serves the production traffic, got \
             {settled}"
        );
    }
}

/// One row of the paused table: the strategy a rollout that WAITS runs under, and the stage
/// its `PAUSE` hook holds it at.
struct PausedRow {
    case: &'static str,
    name: &'static str,
    configuration: Value,
    /// A `DeploymentLifecycleHookStage` (smithy_query query="shape"
    /// shape="DeploymentLifecycleHookStage": RECONCILE_SERVICE, PRE_SCALE_UP, POST_SCALE_UP,
    /// TEST_TRAFFIC_SHIFT, POST_TEST_TRAFFIC_SHIFT, PRE_PRODUCTION_TRAFFIC_SHIFT,
    /// PRODUCTION_TRAFFIC_SHIFT, POST_PRODUCTION_TRAFFIC_SHIFT).
    stage: &'static str,
}

#[tokio::test]
async fn a_rollout_waiting_at_a_lifecycle_hook_reports_both_traffic_shares() {
    let router = service();
    const CASE: &str = "setup";
    let cluster = "pausedweights";
    cluster_with_capacity(&router, cluster, CASE).await;
    register_definition(&router, "pausedfamily", CASE).await;

    // The rows differ along the strategy the WAITING rollout runs under and the stage it is
    // held at: a rolling update that has not scaled up yet, and a blue/green rollout held
    // once its test-traffic shift is complete.
    let rows: [PausedRow; 2] = [
        PausedRow {
            case: "a rolling rollout held before it scales up",
            name: "pausedrolling",
            configuration: json!({ "strategy": "ROLLING" }),
            stage: "PRE_SCALE_UP",
        },
        PausedRow {
            case: "a blue/green rollout held after its test-traffic shift",
            name: "pausedbluegreen",
            configuration: json!({ "strategy": "BLUE_GREEN", "bakeTimeInMinutes": 0 }),
            stage: "POST_TEST_TRAFFIC_SHIFT",
        },
    ];

    for row in &rows {
        let case = row.case;
        let created = ok(
            &router,
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": row.name,
                "taskDefinition": "pausedfamily",
                "desiredCount": 1,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        let first_rollout = string(&created["service"], "currentServiceDeployment", case);
        poll_deployment_status(&router, &first_rollout, SUCCESSFUL, case).await;

        // The rollout this update starts waits at the stage its PAUSE hook names, so the
        // read below lands on a rollout that is neither finished nor abandoned.
        let mut configuration = row.configuration.clone();
        configuration["lifecycleHooks"] = json!([{
            "targetType": "PAUSE",
            "lifecycleStages": [row.stage],
        }]);
        let updated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": cluster,
                "service": row.name,
                "forceNewDeployment": true,
                "deploymentConfiguration": configuration,
            }),
            case,
        )
        .await;
        let paused = string(&updated["service"], "currentServiceDeployment", case);
        let waiting = poll_until(
            case,
            "the rollout to reach the stage its hook holds it at",
            || describe_service_deployment(&router, &paused, case),
            |deployment| deployment["lifecycleStage"] == json!(row.stage),
        )
        .await;

        // A rollout that is still waiting has shifted nothing: the revision it is replacing
        // serves the production traffic and holds the test snapshot, and the one it is
        // rolling out holds neither — whichever strategy the rollout runs under.
        let sources = list(&waiting, "sourceServiceRevisions", case);
        assert_eq!(
            sources.len(),
            1,
            "case {case:?}: expected the revision this rollout is replacing, got {waiting}"
        );
        assert_eq!(
            weights(&sources[0]),
            SERVES_AND_HOLDS_TEST,
            "case {case:?}: the revision being replaced serves the traffic while the rollout \
             waits, got {waiting}"
        );
        assert_eq!(
            weights(&waiting["targetServiceRevision"]),
            HOLDS_NOTHING,
            "case {case:?}: the waiting rollout has shifted no traffic onto the revision it \
             is rolling out, got {waiting}"
        );
    }
}

/// The `(status, scale.value, stabilityStatus)` of each deployment a service reports, in the
/// order it reports them.
fn deployment_states(service_view: &Value, case: &str) -> Vec<(String, Option<f64>, String)> {
    list(service_view, "deployments", case)
        .iter()
        .map(|deployment| {
            (
                string(deployment, "status", case),
                deployment["scale"]["value"].as_f64(),
                string(deployment, "stabilityStatus", case),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_deployment_being_replaced_keeps_the_service_tasks_it_holds() {
    let router = service();
    const CASE: &str = "setup";
    let cluster = "replacedshare";
    cluster_with_capacity(&router, cluster, CASE).await;
    register_definition(&router, "replacedfamily", CASE).await;

    // The rule generalises over the number of tasks the replaced rollout holds, zero
    // included: what it reports is the share of the service it was handed, not a count.
    for desired in [0_i64, 1] {
        let case = &format!("a service of {desired} task(s)");
        let name = format!("replaced{desired}");
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": name,
                "taskDefinition": "replacedfamily",
                "desiredCount": desired,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        // The rollout the create started has to have taken the service over before another
        // one can replace it, so the case waits for the CONDITION.
        poll_until(
            case,
            "the created service's rollout to take the service over",
            || describe(&router, cluster, &name, case),
            |view| {
                list(view, "deployments", case)
                    .first()
                    .is_some_and(|deployment| deployment["rolloutState"] == json!("COMPLETED"))
            },
        )
        .await;

        let updated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": cluster,
                "service": name,
                "forceNewDeployment": true,
            }),
            case,
        )
        .await;
        let reported = deployment_states(&updated["service"], case);
        assert_eq!(
            reported,
            vec![
                (
                    "PRIMARY".to_string(),
                    Some(NONE),
                    "STABILIZING".to_string()
                ),
                (
                    "ACTIVE".to_string(),
                    Some(ALL),
                    "STEADY_STATE".to_string()
                ),
            ],
            "case {case:?}: expected the new rollout to hold none of the service and the one \
             it is replacing to hold all of it, got {updated}"
        );
    }
}

#[tokio::test]
async fn a_service_that_deploys_through_task_sets_reaches_a_steady_state() {
    let router = service();
    const CASE: &str = "setup";
    let cluster = "tasksetsteady";
    cluster_with_capacity(&router, cluster, CASE).await;
    register_definition(&router, "steadyfamily", CASE).await;

    // The rows differ along what the task set is scaled to and what the service asks for, so
    // the steady state is read on a service whose task set carries tasks and on one whose
    // task set carries none.
    for (index, (desired, scale)) in [(1_i64, ALL), (0, NONE)].into_iter().enumerate() {
        let case = &format!("a task set at {scale}% of {desired} task(s)");
        let name = format!("steady{index}");
        create_external_service(&router, cluster, &name, desired, case).await;
        let created = ok(
            &router,
            "CreateTaskSet",
            json!({
                "cluster": cluster,
                "service": name,
                "taskDefinition": "steadyfamily",
                "launchType": "EC2",
                "scale": { "value": scale, "unit": "PERCENT" },
            }),
            case,
        )
        .await;
        let task_set_id = string(&created["taskSet"], "id", case);

        // A service whose tasks come from a task set has nothing to report until that task
        // set has converged, so the case waits for the CONDITION rather than for a span.
        let settled = poll_until(
            case,
            "the service to report the steady state its task set reached",
            || describe(&router, cluster, &name, case),
            |view| view["runStatus"] == json!("SteadyState"),
        )
        .await;

        // The stream the convergence wrote, newest first: the service's own steady state,
        // and the task set's transition before it. Beside them the stream holds whatever the
        // scheduler wrote for the tasks the task set placed, so the two entries are found by
        // what they SAY and read in the order they stand in.
        let events: Vec<String> = list(&settled, "events", case)
            .iter()
            .map(|event| string(event, "message", case))
            .collect();
        let service_entry = format!("(service {name}) has reached a steady state.");
        let task_set_entry =
            format!("(service {name}, taskSet {task_set_id}) updated state to STEADY_STATE.");
        let service_at = events.iter().position(|entry| *entry == service_entry);
        let task_set_at = events.iter().position(|entry| *entry == task_set_entry);
        assert!(
            service_at.is_some(),
            "case {case:?}: expected the entry {service_entry:?} on the stream, got {events:?}"
        );
        assert!(
            task_set_at.is_some(),
            "case {case:?}: expected the entry {task_set_entry:?} on the stream, got \
             {events:?}"
        );
        assert!(
            service_at < task_set_at,
            "case {case:?}: the stream reads newest first, so the service's steady state \
             stands before the task-set transition it follows, got {events:?}"
        );
        for event in list(&settled, "events", case) {
            assert!(
                !string(&event, "id", case).is_empty(),
                "case {case:?}: every entry of the stream carries an id, got {event}"
            );
        }

        // Wherever the SERVICE projects its own task sets, each names the service by the ARN
        // the service carries — the long-ARN form, cluster segment included.
        let task_sets = list(&settled, "taskSets", case);
        assert_eq!(
            task_sets.len(),
            1,
            "case {case:?}: expected the task set the controller created, got {settled}"
        );
        assert_eq!(
            string(&task_sets[0], "serviceArn", case),
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{cluster}/{name}"),
            "case {case:?}: expected the service's own ARN, got {settled}"
        );
        assert_eq!(
            string(&task_sets[0], "stabilityStatus", case),
            "STEADY_STATE",
            "case {case:?}: the task set the service settled on has reached its steady state, \
             got {settled}"
        );

        // And because a READ only reports, reading again answers the same steady state with
        // the same stream: nothing about it is written by being looked at.
        let again = describe(&router, cluster, &name, case).await;
        assert_eq!(
            (
                string(&again, "runStatus", case),
                list(&again, "events", case).len(),
                present_count(&again, "version", case),
            ),
            (
                "SteadyState".to_string(),
                events.len(),
                present_count(&settled, "version", case),
            ),
            "case {case:?}: expected a repeat of the read to answer the same service, got \
             {again}"
        );
    }
}
