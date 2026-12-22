// SPDX-License-Identifier: CC0-1.0

//! A customer-managed fleet switched to EVENT-BASED auto scaling reaches the EventBridge rule
//! that matches its fleet-size recommendation.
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
//! Three services have to agree for that to hold (this service recommends and publishes,
//! EventBridge matches and delivers, Amazon SQS holds what arrived), so all three are mounted
//! on the one engine this test target drives ([`Emulator::with_event_bus`]) — the bus, the rule
//! and the queue are those services' own resources, created through their own APIs, so nothing
//! here is evidence of anything but the real publication and the real routing. The sibling
//! suite `crate::fleet_size_recommendation` pins the SIZE that is recommended over a table of
//! fleets — the mode, the window, the standby count and whether the queue's work reaches the
//! fleet at all — which is the half this suite does not restate.
//!
//! The two fleets here are twins: one farm, one queue, one job, two fleets created alike and
//! both associated with that queue, differing only in that one of them is switched to
//! event-based auto scaling by `UpdateFleet`. So the recommendation the switched fleet receives
//! and the silence of its twin are the same run, and the arrival of the recommendation is the
//! instant at which the publication path has already carried and routed events — which is what
//! makes "its twin received nothing" a refusal rather than a look taken too early.
//!
//! Nothing here sleeps for an event: it POLLS the queue, exactly as a client does, under a
//! generous deadline, and no assertion reads the wall clock. Each round of that poll also asks
//! the fleet once more for the auto scaling mode it already carries — a door an evaluation of
//! the recommendation is made at, which leaves the fleet as it is — so the drive is part of the
//! wait rather than a span of the clock; a recommendation already published is not published
//! again, because only a CHANGE of the recommended size is published at all.

use std::time::Duration;

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::{create_fleet_path, customer_managed, get_fleet_path, ROLE_ARN};
use crate::get_session_action::template;
use crate::queue_fleet_association::associate;

/// The Region every request of this suite is signed for, which is therefore the Region the
/// published envelope reports.
const REGION: &str = "us-east-1";

/// The `source` and `detail-type` AWS Deadline Cloud publishes a fleet-size recommendation
/// under, spelled out here rather than imported from the service crate, so a wrong constant in
/// the implementation cannot make this suite pass.
const SOURCE: &str = "aws.deadline";
const FLEET_SIZE_RECOMMENDATION: &str = "Fleet Size Recommendation Change";

/// The bus an AWS service's own events go to.
const DEFAULT_BUS: &str = "default";

/// The two `AutoScalingMode` values a customer-managed fleet declares.
const NO_SCALING: &str = "NO_SCALING";
const EVENT_BASED: &str = "EVENT_BASED_AUTO_SCALING";

/// How many tasks the submitted job declares, which is the work the recommendation is measured
/// against: more than one, so the recommended size is the work rather than a constant.
const WAITING_TASKS: i64 = 2;

/// How long the suite waits for a delivery to arrive before giving up. A GENEROUS ceiling, not
/// an expectation: nothing here asserts on how long anything took.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll of the queue waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One `X-Amz-Target` RPC call through the same router, built by the harness every suite of
/// this target drives another mounted service with (`Emulator::rpc`) — which must answer 200.
async fn rpc(
    emulator: &Emulator,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answer) = emulator
        .rpc(signing_name, target_prefix, json_version, operation, body)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {signing_name} {operation}, got {status} with {answer}"
    );
    answer
}

/// One EventBridge call (`awsJson1_1`, `AWSEvents.<Operation>`).
async fn events(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    rpc(emulator, case, "events", "AWSEvents", "1.1", operation, body).await
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`).
async fn sqs(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    rpc(emulator, case, "sqs", "AmazonSQS", "1.0", operation, body).await
}

/// A string member of a response, or a panic naming the case and what came back.
fn member(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// An SQS queue carrying the grant a rule's target needs — EventBridge makes the target's
/// `sqs:SendMessage` as its own service principal and relies on the queue's resource-based
/// policy, so a queue that has granted it nothing receives nothing — answering its url and the
/// ARN a rule names it by.
async fn queue(emulator: &Emulator, case: &str, name: &str) -> (String, String) {
    let created = sqs(emulator, case, "CreateQueue", &json!({"QueueName": name})).await;
    let url = member(case, &created, "/QueueUrl");
    let attributes = sqs(
        emulator,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": &url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    let arn = member(case, &attributes, "/Attributes/QueueArn");
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "events.amazonaws.com"},
            "Action": "sqs:SendMessage",
            "Resource": &arn,
        }],
    })
    .to_string();
    sqs(
        emulator,
        case,
        "SetQueueAttributes",
        &json!({"QueueUrl": &url, "Attributes": {"Policy": policy}}),
    )
    .await;
    (url, arn)
}

/// Every envelope now waiting on the queue at `url`, each TAKEN OFF the queue, so one delivery
/// is counted once however often the suite looks.
async fn take(emulator: &Emulator, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        emulator,
        case,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::new();
    for message in &messages {
        let handle = member(case, message, "/ReceiptHandle");
        sqs(
            emulator,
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

/// Collect envelopes off the queue at `url` until one names `fleet_id` or [`DELIVERY_DEADLINE`]
/// passes, and answer everything that arrived.
///
/// Between two looks the fleet is asked once more for the auto scaling mode it already carries:
/// that is one of the doors an evaluation of the recommendation is made at, and it leaves the
/// fleet exactly as it is, so a client that wants the current recommendation drives it this way.
/// What the loop waits for is therefore the CONDITION — the envelope being on the queue — and a
/// recommendation already published is not published again, because only a CHANGE of the
/// recommended size is published at all.
///
/// One more round is read after the first one arrives, so a second recommendation published a
/// moment behind it is in what this answers rather than left on the queue for nobody to count.
async fn collect_until(
    emulator: &Emulator,
    case: &str,
    url: &str,
    farm_id: &str,
    fleet_id: &str,
) -> Vec<Value> {
    let deadline = tokio::time::Instant::now() + DELIVERY_DEADLINE;
    let mut arrived: Vec<Value> = Vec::new();
    loop {
        arrived.extend(take(emulator, case, url).await);
        let found = arrived
            .iter()
            .any(|envelope| envelope.pointer("/detail/fleetId") == Some(&json!(fleet_id)));
        if found {
            tokio::time::sleep(POLL_INTERVAL).await;
            arrived.extend(take(emulator, case, url).await);
            return arrived;
        }
        if tokio::time::Instant::now() >= deadline {
            return arrived;
        }
        ask_for_event_based_scaling(emulator, case, farm_id, fleet_id).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `UpdateFleet` asking for event-based auto scaling, which is what makes a fleet one its owner
/// scales on this service's recommendations.
async fn ask_for_event_based_scaling(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    fleet_id: &str,
) {
    let (status, patched) = emulator
        .call(
            "PATCH",
            &get_fleet_path(farm_id, fleet_id),
            Some(json!({"configuration": configuration(EVENT_BASED)})),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateFleet expected 200, got {status} with {patched}"
    );
}

/// Poll the job at `path` until its tasks are waiting for a worker, which is the work a
/// recommendation is measured against.
async fn wait_until_ready(emulator: &Emulator, case: &str, path: &str) {
    let deadline = tokio::time::Instant::now() + DELIVERY_DEADLINE;
    loop {
        let (status, job) = emulator.get(path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetJob expected 200, got {status} with {job}"
        );
        if string_at(&job, "taskRunStatus") == "READY" {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the job's work never became ready, last read {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A customer-managed fleet configuration in `mode`.
fn configuration(mode: &str) -> Value {
    let mut configuration = customer_managed("LINUX", "x86_64", json!({}));
    configuration["customerManaged"]["mode"] = json!(mode);
    configuration
}

/// RULE: the fleet switched to event-based auto scaling is sent the size the queued work
/// recommends for it, on the account's default bus, and its `NO_SCALING` twin is sent nothing.
#[tokio::test]
async fn an_event_based_fleets_size_recommendation_reaches_its_rules_queue_target() {
    let case = "two twin fleets of one queue, one switched to event-based auto scaling";
    let emulator = Emulator::with_event_bus();

    // The queue a rule on every fleet-size recommendation of this account delivers to, with the
    // grant EventBridge's own delivery needs.
    let (url, arn) = queue(&emulator, case, "deadline-fleet-size-recommendations").await;
    events(
        &emulator,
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
    let targeted = events(
        &emulator,
        case,
        "PutTargets",
        &json!({
            "Rule": "deadline-fleet-size-recommendations",
            "EventBusName": DEFAULT_BUS,
            "Targets": [{"Id": "t1", "Arn": &arn}],
        }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: every target must be accepted, got {targeted}"
    );

    // The farm, the queue and the two twin fleets, both created in NO_SCALING and both joined
    // to the queue the work is submitted to.
    let farm_id = emulator.farm("recommendations").await;
    let queue_id = emulator.queue(&farm_id, "render").await;
    let mut fleet_ids = Vec::new();
    for name in ["no-scaling", "event-based"] {
        let (status, created) = emulator
            .post(
                &create_fleet_path(&farm_id),
                json!({
                    "displayName": name,
                    "roleArn": ROLE_ARN,
                    "minWorkerCount": 0,
                    "maxWorkerCount": 10,
                    "configuration": configuration(NO_SCALING),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateFleet {name} expected 200, got {status} with {created}"
        );
        let fleet_id = string_at(&created, "fleetId");
        associate(&emulator, &farm_id, &queue_id, &fleet_id).await;
        fleet_ids.push(fleet_id);
    }
    let [no_scaling_fleet, event_based_fleet] = <[String; 2]>::try_from(fleet_ids)
        .unwrap_or_else(|fleets| panic!("case {case:?}: two fleets were created, got {fleets:?}"));

    // The work: one job of the queue both fleets serve, declaring `WAITING_TASKS` tasks. Its
    // tasks are waiting for a worker only once the creation the clock owes has converged, which
    // the poll waits for; while both twins ask for no scaling, nothing is recommended for either.
    let (status, created) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
            json!({
                "template": template("render", WAITING_TASKS),
                "templateType": "JSON",
                "priority": 50,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateJob expected 200, got {status} with {created}"
    );
    let job_id = string_at(&created, "jobId");
    wait_until_ready(
        &emulator,
        case,
        &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}"),
    )
    .await;

    // The switch: one of the twins is told to scale on this service's recommendations.
    ask_for_event_based_scaling(&emulator, case, &farm_id, &event_based_fleet).await;
    let (status, read) = emulator
        .get(&get_fleet_path(&farm_id, &event_based_fleet))
        .await;
    assert_eq!(
        (status, read.pointer("/configuration/customerManaged/mode")),
        (200, Some(&json!(EVENT_BASED))),
        "case {case:?}: expected the switched fleet to read back as event-based, got {read}"
    );

    // The recommendation the event-based fleet is sent, waited for as the CONDITION it is.
    let arrived = collect_until(&emulator, case, &url, &farm_id, &event_based_fleet).await;
    let recommendations: Vec<&Value> = arrived
        .iter()
        .filter(|envelope| envelope.pointer("/detail/fleetId") == Some(&json!(event_based_fleet)))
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
