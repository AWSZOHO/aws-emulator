// SPDX-License-Identifier: CC0-1.0

//! What a SERVICE's rollout reports about the traffic its revisions hold, what a deployment
//! being REPLACED reports about the tasks it still holds, and how a service whose tasks come
//! from TASK SETS reports reaching a steady state.
//!
//! The rules under test, each over a table that spans it rather than over the one request
//! that exposed it, and all read back over the shared wire harness in [`crate::ecs_wire`]:
//!
//! * `ServiceRevisionSummary$requestedProductionTrafficWeight` ("The percentage of
//!   production traffic that is directed to this service revision") and
//!   `$requestedTestTrafficWeight` are the share of the service's traffic each revision of a
//!   rollout has been given: the whole of it on ONE revision and none of it on every other.
//!   The production traffic stays on the revision the service SERVES — the one the rollout
//!   is replacing — until that rollout has reached its target, and the 0.0 is reported like
//!   the 100.0, since "no traffic yet" is an answer rather than a missing one. A rollout
//!   with no TEST traffic path has no test share to report: the `ROLLING` strategy replaces
//!   the running tasks in place and shifts no traffic, so that member stays ABSENT for it;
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

/// One row of the traffic table: the deployment strategy the service's rollouts run under,
/// and whether a rollout of that strategy has a TEST traffic path to report a share of.
struct TrafficRow {
    case: &'static str,
    name: &'static str,
    /// The `deploymentConfiguration` the create carries, or `Value::Null` for the default
    /// (rolling) strategy.
    configuration: Value,
    reports_test_share: bool,
}

#[tokio::test]
async fn every_service_revision_reports_the_share_of_traffic_it_holds() {
    let router = service();
    const CASE: &str = "setup";
    let cluster = "trafficweights";
    cluster_with_capacity(&router, cluster, CASE).await;
    register_definition(&router, "trafficfamily", CASE).await;

    // The rows differ along the strategy the rollout runs under, which is what decides
    // whether there is a test traffic path at all: the default rolling update, the rolling
    // update named outright, and a blue/green rollout, which shifts traffic between two
    // running revisions.
    let rows: [TrafficRow; 3] = [
        TrafficRow {
            case: "a service whose create named no strategy",
            name: "trafficdefault",
            configuration: Value::Null,
            reports_test_share: false,
        },
        TrafficRow {
            case: "a service that named the rolling strategy outright",
            name: "trafficrolling",
            configuration: json!({ "strategy": "ROLLING" }),
            reports_test_share: false,
        },
        TrafficRow {
            case: "a blue/green service, which shifts traffic between revisions",
            name: "trafficbluegreen",
            configuration: json!({ "strategy": "BLUE_GREEN", "bakeTimeInMinutes": 0 }),
            reports_test_share: true,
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
        let expected_test = row.reports_test_share.then_some(NONE);
        assert_eq!(
            weights(&reported["targetServiceRevision"]),
            (Some(NONE), expected_test),
            "case {case:?}: a rollout under way has shifted no traffic onto the revision it \
             is rolling out, got {reported}"
        );

        // Once it has reached its target, that revision serves everything.
        let settled = poll_deployment_status(&router, &first_rollout, SUCCESSFUL, case).await;
        let expected_test = row.reports_test_share.then_some(ALL);
        assert_eq!(
            weights(&settled["targetServiceRevision"]),
            (Some(ALL), expected_test),
            "case {case:?}: the revision a rollout put in place serves the traffic, got \
             {settled}"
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
        let expected_source = row.reports_test_share.then_some(ALL);
        assert_eq!(
            weights(&sources[0]),
            (Some(ALL), expected_source),
            "case {case:?}: the revision being replaced serves the traffic until the rollout \
             reaches its target, got {reported}"
        );
        let expected_target = row.reports_test_share.then_some(NONE);
        assert_eq!(
            weights(&reported["targetServiceRevision"]),
            (Some(NONE), expected_target),
            "case {case:?}: the revision being rolled out holds none of it yet, got \
             {reported}"
        );

        let settled = poll_deployment_status(&router, &second_rollout, SUCCESSFUL, case).await;
        let sources = list(&settled, "sourceServiceRevisions", case);
        let expected_source = row.reports_test_share.then_some(NONE);
        assert_eq!(
            weights(&sources[0]),
            (Some(NONE), expected_source),
            "case {case:?}: the revision it replaced holds none of the traffic once it has, \
             got {settled}"
        );
        let expected_target = row.reports_test_share.then_some(ALL);
        assert_eq!(
            weights(&settled["targetServiceRevision"]),
            (Some(ALL), expected_target),
            "case {case:?}: the revision it put in place serves everything, got {settled}"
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

        // The task set reports the service ARN it STORES, whichever operation projects it:
        // the cluster-less form, for a task set a deployment controller created.
        let task_sets = list(&settled, "taskSets", case);
        assert_eq!(
            task_sets.len(),
            1,
            "case {case:?}: expected the task set the controller created, got {settled}"
        );
        assert_eq!(
            string(&task_sets[0], "serviceArn", case),
            format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{name}"),
            "case {case:?}: expected the ARN the task set stores, got {settled}"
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
