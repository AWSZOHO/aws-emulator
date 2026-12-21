// SPDX-License-Identifier: CC0-1.0

//! A customer-managed AWS Deadline Cloud fleet switched to EVENT-BASED auto scaling reaches the
//! EventBridge rule that matches its fleet-size recommendation, through the WHOLE emulator.
//!
//! The RULE under test: **a customer-managed fleet whose `autoScalingMode` is
//! `EVENT_BASED_AUTO_SCALING` is scaled by its own owner on recommendations this service
//! PUBLISHES, so every change of the size it recommends goes once onto the account's default
//! EventBridge bus as `source` `aws.deadline` / `detail-type` `Fleet Size Recommendation
//! Change`, carrying in `detail` the farm and the fleet it is about and the sizes the
//! recommendation moved from and to — one worker per task of the fleet's scheduling queues'
//! jobs that is waiting to run, held inside the fleet's own worker-count window; a fleet in
//! `NO_SCALING` is recommended nothing and publishes nothing, however much work its queues
//! hold.** EventBridge then routes the envelope by its CONTENT, so a rule whose `EventPattern`
//! matches hands it to that rule's targets.
//!
//! Three services have to agree for that to hold (Deadline Cloud recommends and publishes,
//! EventBridge matches and delivers, Amazon SQS holds what arrived), so this suite lives here:
//! a crate-local test can only ever see one side of it. The crate-local suite
//! `services/service-com-amazonaws-deadline-deadline/tests/all/fleet_size_recommendation.rs`
//! pins the SIZE that is recommended over a table of fleets — the mode, the window, the standby
//! count and whether the queue's work reaches the fleet at all — which is the half this suite
//! does not restate.
//!
//! The two fleets here are twins: one farm, one queue, one job, two fleets created alike and
//! both associated with that queue, differing only in that one of them is switched to
//! event-based auto scaling by `UpdateFleet`. So the recommendation the switched fleet receives
//! and the silence of its twin are the same run, and the arrival of the recommendation is the
//! instant at which the publication path has already carried and routed events — which is what
//! makes "its twin received nothing" a refusal rather than a look taken too early.
//!
//! Nothing here sleeps for an event: it POLLS the queue, exactly as a client does, under a
//! generous deadline, and no assertion reads the wall clock.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecr_scan_on_push_event_reaches_its_queue_target::{
    authorization, events, member, queue, router, sqs, target, DEFAULT_BUS, DELIVERY_DEADLINE,
    POLL_INTERVAL, REGION,
};

/// The `source` and `detail-type` AWS Deadline Cloud publishes a fleet-size recommendation
/// under, spelled out here rather than imported from the service crate, so a wrong constant in
/// the implementation cannot make this suite pass.
const SOURCE: &str = "aws.deadline";
const FLEET_SIZE_RECOMMENDATION: &str = "Fleet Size Recommendation Change";

/// The two `AutoScalingMode` values a customer-managed fleet declares.
const NO_SCALING: &str = "NO_SCALING";
const EVENT_BASED: &str = "EVENT_BASED_AUTO_SCALING";

/// How many tasks the submitted job declares, which is the work the recommendation is measured
/// against: more than one, so the recommended size is the work rather than a constant.
const WAITING_TASKS: i64 = 2;

/// An IAM role ARN satisfying the modelled `IamRoleArn` pattern, which `CreateFleet` requires.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/DeadlineFleet";

/// One AWS Deadline Cloud call (`restJson1`, path-addressed), which must answer 200.
async fn deadline(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Value {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("deadline.{REGION}.amazonaws.com"))
        .header("authorization", authorization("deadline"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(
            body.map(ToString::to_string).unwrap_or_default(),
        ))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from deadline {method} {path}, got {status} with \
         {parsed}"
    );
    parsed
}

/// A customer-managed fleet configuration in `mode`: `mode` and `workerCapabilities` are both
/// required of it, and that structure requires `vCpuCount`, `memoryMiB`, `osFamily` and
/// `cpuArchitectureType`.
fn configuration(mode: &str) -> Value {
    json!({
        "customerManaged": {
            "mode": mode,
            "workerCapabilities": {
                "vCpuCount": {"min": 1, "max": 4},
                "memoryMiB": {"min": 512, "max": 4096},
                "osFamily": "LINUX",
                "cpuArchitectureType": "x86_64",
            },
        }
    })
}

/// A job template declaring one step whose parameter space holds `tasks` points.
fn template(tasks: i64) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": "render",
        "steps": [{
            "name": "Render",
            "parameterSpace": {"taskParameterDefinitions": [{
                "name": "Frame",
                "type": "INT",
                "range": (1..=tasks).collect::<Vec<i64>>(),
            }]},
            "script": {"actions": {"onRun": {"command": "echo", "args": ["{{Task.Param.Frame}}"]}}},
        }],
    })
    .to_string()
}

/// Every envelope now waiting on the queue at `url`, each TAKEN OFF the queue, so one delivery
/// is counted once however often the suite looks.
async fn take(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    let messages = received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut envelopes = Vec::new();
    for message in &messages {
        let handle = member(case, message, "/ReceiptHandle");
        sqs(
            router,
            case,
            "DeleteMessage",
            &json!({"QueueUrl": url, "ReceiptHandle": handle}),
        )
        .await;
        let raw = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(raw).unwrap_or(Value::Null));
    }
    envelopes
}

/// Collect envelopes off the queue at `url` until one names `fleet_id` or
/// [`DELIVERY_DEADLINE`] passes, and answer everything that arrived.
///
/// One more round is read after the first one arrives, so a second recommendation published a
/// moment behind it is in what this answers rather than left on the queue for nobody to count.
async fn collect_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    fleet_id: &str,
) -> Vec<Value> {
    let deadline = tokio::time::Instant::now() + DELIVERY_DEADLINE;
    let mut arrived: Vec<Value> = Vec::new();
    loop {
        arrived.extend(take(router, case, url).await);
        let found = arrived
            .iter()
            .any(|envelope| envelope.pointer("/detail/fleetId") == Some(&json!(fleet_id)));
        if found {
            tokio::time::sleep(POLL_INTERVAL).await;
            arrived.extend(take(router, case, url).await);
            return arrived;
        }
        if tokio::time::Instant::now() >= deadline {
            return arrived;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the fleet switched to event-based auto scaling is sent the size the queued work
/// recommends for it, on the account's default bus, and its `NO_SCALING` twin is sent nothing.
#[tokio::test]
async fn an_event_based_fleets_size_recommendation_reaches_its_rules_queue_target() {
    let case = "two twin fleets of one queue, one switched to event-based auto scaling";
    let router = router();

    // The queue a rule on every fleet-size recommendation of this account delivers to, with the
    // grant EventBridge's own delivery needs.
    let (url, arn) = queue(&router, case, "deadline-fleet-size-recommendations").await;
    events(
        &router,
        case,
        "PutRule",
        &json!({
            "Name": "deadline-fleet-size-recommendations",
            "EventBusName": DEFAULT_BUS,
            "EventPattern": json!({
                "source": [SOURCE],
                "detail-type": [FLEET_SIZE_RECOMMENDATION],
            })
            .to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    target(
        &router,
        case,
        "deadline-fleet-size-recommendations",
        &arn,
    )
    .await;

    // The farm, the queue and the two twin fleets, both created in NO_SCALING.
    let farm = deadline(
        &router,
        case,
        "POST",
        "/2023-10-12/farms",
        Some(&json!({"displayName": "recommendations"})),
    )
    .await;
    let farm_id = member(case, &farm, "/farmId");
    let created_queue = deadline(
        &router,
        case,
        "POST",
        &format!("/2023-10-12/farms/{farm_id}/queues"),
        Some(&json!({"displayName": "render"})),
    )
    .await;
    let queue_id = member(case, &created_queue, "/queueId");

    let mut fleet_ids = Vec::new();
    for name in ["no-scaling", "event-based"] {
        let created = deadline(
            &router,
            case,
            "POST",
            &format!("/2023-10-12/farms/{farm_id}/fleets"),
            Some(&json!({
                "displayName": name,
                "roleArn": ROLE_ARN,
                "minWorkerCount": 0,
                "maxWorkerCount": 10,
                "configuration": configuration(NO_SCALING),
            })),
        )
        .await;
        let fleet_id = member(case, &created, "/fleetId");
        deadline(
            &router,
            case,
            "PUT",
            &format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations"),
            Some(&json!({"queueId": &queue_id, "fleetId": &fleet_id})),
        )
        .await;
        fleet_ids.push(fleet_id);
    }
    let [no_scaling_fleet, event_based_fleet] = <[String; 2]>::try_from(fleet_ids)
        .unwrap_or_else(|fleets| panic!("case {case:?}: two fleets were created, got {fleets:?}"));

    // The switch: one of the twins is told to scale on this service's recommendations.
    deadline(
        &router,
        case,
        "PATCH",
        &format!("/2023-10-12/farms/{farm_id}/fleets/{event_based_fleet}"),
        Some(&json!({"configuration": configuration(EVENT_BASED)})),
    )
    .await;
    let read = deadline(
        &router,
        case,
        "GET",
        &format!("/2023-10-12/farms/{farm_id}/fleets/{event_based_fleet}"),
        None,
    )
    .await;
    assert_eq!(
        read.pointer("/configuration/customerManaged/mode"),
        Some(&json!(EVENT_BASED)),
        "case {case:?}: expected the switched fleet to read back as event-based, got {read}"
    );

    // The work: one job of the queue both fleets serve, declaring `WAITING_TASKS` tasks.
    deadline(
        &router,
        case,
        "POST",
        &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
        Some(&json!({
            "template": template(WAITING_TASKS),
            "templateType": "JSON",
            "priority": 50,
        })),
    )
    .await;

    // The recommendation the event-based fleet is sent, waited for as the CONDITION it is.
    let arrived = collect_until(&router, case, &url, &event_based_fleet).await;
    let recommendations: Vec<&Value> = arrived
        .iter()
        .filter(|envelope| {
            envelope.pointer("/detail/fleetId") == Some(&json!(event_based_fleet))
        })
        .collect();
    assert_eq!(
        recommendations.len(),
        1,
        "case {case:?}: expected the one change of the event-based fleet's recommended size — \
         from no workers to the {WAITING_TASKS} the queued work needs — got {arrived:?}"
    );
    let recommendation = recommendations[0];
    for (pointer, expected) in [
        ("/source", json!(SOURCE)),
        ("/detail-type", json!(FLEET_SIZE_RECOMMENDATION)),
        ("/account", json!(engine::EMULATOR_ACCOUNT_ID)),
        ("/region", json!(REGION)),
        ("/detail/farmId", json!(farm_id)),
        ("/detail/fleetId", json!(event_based_fleet)),
        ("/detail/oldFleetSize", json!(0)),
        ("/detail/newFleetSize", json!(WAITING_TASKS)),
    ] {
        let actual = recommendation
            .pointer(pointer)
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} of the recommendation to be {expected}, got \
             {actual} in {recommendation}"
        );
    }

    // THE DIFFERENTIAL, read at the instant the event-based fleet's recommendation has already
    // been delivered: its twin serves the same queue's work and asked for no scaling, so nothing
    // was recommended for it and nothing was published about it.
    let twin: Vec<&Value> = arrived
        .iter()
        .filter(|envelope| envelope.pointer("/detail/fleetId") == Some(&json!(no_scaling_fleet)))
        .collect();
    assert!(
        twin.is_empty(),
        "case {case:?}: a fleet whose owner asked for no scaling must be sent no fleet size \
         recommendation, got {twin:?}"
    );
}
