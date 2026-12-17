// SPDX-License-Identifier: CC0-1.0

//! A deployment transition that falls due DURING a consumer's receive is answered by that
//! receive.
//!
//! The RULE under test: **a state a service deployment moves into
//! (`Deployment$rolloutState`: "When a service deployment is started, it begins in an
//! `IN_PROGRESS` state. When the service reaches a steady state, the deployment transitions to
//! a `COMPLETED` state. If the service fails to reach a steady state and circuit breaker is
//! turned on, the deployment transitions to a `FAILED` state") is owed by the CLOCK, so it is
//! published onto the account's default event bus and delivered to the matching rule's queue
//! while the consumer's own `ReceiveMessage` is still in flight — not only between two of that
//! consumer's calls.** `ReceiveMessageRequest$WaitTimeSeconds` is "the duration (in seconds)
//! for which the call waits for a message to arrive in the queue before returning. If a message
//! is available, the call returns sooner than `WaitTimeSeconds`", so a client that watches a
//! rollout through EventBridge spends its time INSIDE one such call: a transition materialised
//! only at the boundary between calls would leave that client with nothing to react to until it
//! gave up and called again.
//!
//! Sources: the Amazon ECS Developer Guide's service deployment state change events for the
//! `eventName`/`eventType` pairs; `smithy_query(query="shape",
//! shape="com.amazonaws.ecs#DeploymentRolloutState")` -> COMPLETED, FAILED, IN_PROGRESS;
//! `smithy_query(query="operation", operation="ReceiveMessage",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`
//! -> `WaitTimeSeconds`; `DeploymentCircuitBreaker{enable, rollback}` for the monitor that ends
//! a rollout whose revision cannot be launched.
//!
//! What this adds to [`crate::deployment_events_for_a_queue_watcher_that_calls_no_ecs`], whose
//! constants and envelope assertions this suite reuses rather than restating: that suite reads
//! the same rule's queue with SHORT polls, so every publication there happens between two of its
//! calls and it can say nothing about a transition that falls due during one. Here the
//! assertion is made on ONE receive: the look before it finds the queue EMPTY, so every
//! envelope that single waiting call answers was published while it was in flight.
//!
//! Every wait is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::deployment_events_for_a_queue_watcher_that_calls_no_ecs::{
    assert_envelope, deployment_id, named, COMPLETED_EVENT, DEPLOYMENT_STATE_CHANGE, ERROR,
    EVENT_SOURCE, FAILED_EVENT, INFO, IN_PROGRESS_EVENT, RELEASED_IMAGE, UNRELEASED_IMAGE,
};
use crate::ecs_wire::ok;
use crate::service_events_on_rules_scoped_before_the_service::{
    emulator, predicted_service_arn, public_placement, register,
};
use crate::task_state_change_events::{
    drain, drain_waiting, given_queue, given_rule, grant_delivery,
};

/// The wait the consumer's own receive carries: the longest `WaitTimeSeconds` Amazon SQS takes,
/// which is the wait a client watching a queue is told to use. It is a CEILING, not a budget —
/// the call answers the instant a message is there — so a fast host spends none of it.
const LONG_WAIT: i64 = 20;

/// How long the suite keeps looking for the transitions it waits for. Generous: every wait is on
/// a condition and stops the instant it holds.
const LOOK_BUDGET: Duration = Duration::from_secs(75);

/// The cluster, service, rule and network this suite's one rollout sequence runs in.
const CLUSTER: &str = "longpolldeploy";
const SERVICE: &str = "longpolldeploysvc";
const RULE: &str = "ecs-long-poll-deploy";
const BLOCK: &str = "10.85.0.0";
const GROUP: &str = "ecs-long-poll-deploy";

/// Take everything already waiting on the queue at `url` into `collected`, until a look answers
/// NOTHING — so the receive issued after this one is issued against an empty queue.
async fn until_empty(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    collected: &mut Vec<Value>,
    deadline: Instant,
) {
    loop {
        let taken = drain(router, case, url).await;
        if taken.is_empty() {
            return;
        }
        collected.extend(taken);
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the queue to answer nothing once what it held was taken, \
             got {collected:?}"
        );
    }
}

/// ONE receive that WAITS, issued against a queue the look before it found empty; answers what
/// that single call delivered — which was therefore published while it was in flight.
///
/// Nothing here calls Amazon ECS: a client watching a rollout through EventBridge makes no
/// further call to the service that publishes onto the bus.
async fn answered_while_waiting(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    collected: &mut Vec<Value>,
) -> Vec<Value> {
    let deadline = Instant::now() + LOOK_BUDGET;
    loop {
        until_empty(router, case, url, collected, deadline).await;
        let answered = drain_waiting(router, case, url, LONG_WAIT).await;
        if !answered.is_empty() {
            collected.extend(answered.iter().cloned());
            return answered;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected one receive that waits to be answered with the transition \
             that fell due during its wait, got nothing; the queue has delivered {collected:?}"
        );
    }
}

/// Look again until `held` holds of everything the queue has delivered, taking each look's
/// answer into `collected`.
async fn collect_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    collected: &mut Vec<Value>,
    what: &str,
    held: impl Fn(&[Value]) -> bool,
) {
    let deadline = Instant::now() + LOOK_BUDGET;
    while !held(collected) {
        collected.extend(drain_waiting(router, case, url, LONG_WAIT).await);
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}, got {collected:?}"
        );
    }
}

/// RULE: a consumer whose receive WAITS is handed the rollout transition that falls due while
/// that call is in flight — the completion of the release it started, and the circuit-breaker
/// failure of the release that follows — with no Amazon ECS call of its own in between.
#[tokio::test]
async fn a_transition_that_falls_due_during_a_receive_is_answered_by_that_receive() {
    let case = "a consumer whose receive waits for the message";
    let router = emulator();

    // The rule and its queue are written BEFORE the service, against the ARN a client predicts
    // for it, and the queue admits the delivery only for that rule.
    let (url, queue_arn) = given_queue(&router, case, RULE).await;
    let predicted = predicted_service_arn(CLUSTER, SERVICE);
    given_rule(
        &router,
        case,
        RULE,
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [DEPLOYMENT_STATE_CHANGE],
            "resources": [&predicted],
        }),
        &queue_arn,
    )
    .await;
    grant_delivery(&router, case, &url, &queue_arn).await;

    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        case,
    )
    .await;
    let (subnet, group) = public_placement(&router, case, BLOCK, GROUP).await;
    let released = register(&router, SERVICE, RELEASED_IMAGE, case).await;
    let unreleased = register(&router, SERVICE, UNRELEASED_IMAGE, case).await;

    let created = ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": &released,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": true, "rollback": true },
            },
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [&subnet],
                    "securityGroups": [&group],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        case,
    )
    .await;
    let service_arn = created["service"]["serviceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no serviceArn in {created}"))
        .to_string();
    assert_eq!(
        service_arn, predicted,
        "case {case:?}: expected the minted ARN to be the one the rule was scoped to"
    );

    // The healthy rollout, read the way a client watching the queue reads it: it starts and it
    // completes, both transitions naming one rollout.
    let mut delivered: Vec<Value> = Vec::new();
    collect_until(
        &router,
        case,
        &url,
        &mut delivered,
        &format!("{IN_PROGRESS_EVENT} then {COMPLETED_EVENT} on the rule's queue"),
        |held| {
            !named(held, IN_PROGRESS_EVENT).is_empty() && !named(held, COMPLETED_EVENT).is_empty()
        },
    )
    .await;
    let first_rollout = deployment_id(case, named(&delivered, COMPLETED_EVENT)[0]);
    for event_name in [IN_PROGRESS_EVENT, COMPLETED_EVENT] {
        for envelope in named(&delivered, event_name) {
            assert_envelope(case, envelope, &service_arn, INFO);
            assert_eq!(
                deployment_id(case, envelope),
                first_rollout,
                "case {case:?}: expected both progress transitions to name one rollout, got \
                 {delivered:?}"
            );
        }
    }

    // The release of the revision whose tag names no release. This is the LAST Amazon ECS call
    // of the suite: the launches the breaker counts, the failure it records and the publication
    // of that failure are all left to the consumer's own waiting receives.
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": &unreleased,
        }),
        case,
    )
    .await;

    // THE CLAIM. The release this update started cannot launch its revision, so the breaker has
    // launches to lose before it ends the rollout: the transitions that release publishes fall
    // due SPANS after the queue below is found empty, and the ONE waiting receive issued then is
    // what answers them. An emulator that materialised what the clock owes only between a
    // consumer's calls would answer that call with nothing.
    let in_flight = answered_while_waiting(&router, case, &url, &mut delivered).await;
    for envelope in &in_flight {
        let event_type = if envelope["detail"]["eventName"] == json!(FAILED_EVENT) {
            ERROR
        } else {
            INFO
        };
        assert_envelope(case, envelope, &service_arn, event_type);
    }

    // And the end of that release, so the failure the breaker records is read beside it.
    collect_until(
        &router,
        case,
        &url,
        &mut delivered,
        &format!("{FAILED_EVENT} for a rollout other than {first_rollout}"),
        |held| {
            named(held, FAILED_EVENT)
                .iter()
                .any(|envelope| deployment_id(case, envelope) != first_rollout)
        },
    )
    .await;
    let failed = named(&delivered, FAILED_EVENT);
    let in_flight_ids: Vec<String> = in_flight
        .iter()
        .map(|envelope| deployment_id(case, envelope))
        .collect();
    assert!(
        in_flight_ids.iter().any(|id| id != &first_rollout),
        "case {case:?}: expected the receive that waits to be answered with a transition of the \
         release the update started, got {in_flight:?}"
    );
    let envelope = failed
        .iter()
        .find(|envelope| deployment_id(case, envelope) != first_rollout)
        .unwrap_or_else(|| panic!("case {case:?}: expected a failed rollout in {delivered:?}"));
    assert_envelope(case, envelope, &service_arn, ERROR);
    let reason = envelope["detail"]["reason"].as_str().unwrap_or_default();
    assert!(
        reason.to_lowercase().contains("circuit breaker"),
        "case {case:?}: expected the failure's reason to name the circuit breaker, got {reason:?}"
    );
}
