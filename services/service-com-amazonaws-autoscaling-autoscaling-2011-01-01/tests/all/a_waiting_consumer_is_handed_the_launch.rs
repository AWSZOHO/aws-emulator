// SPDX-License-Identifier: CC0-1.0

//! The launch envelope of a group reaches a consumer that is ALREADY WAITING on the queue the
//! matching rule targets.
//!
//! RULE: an instance an Auto Scaling group brings into service is published once onto the
//! account's default event bus as `aws.autoscaling` / `EC2 Instance Launch Successful`, and
//! EventBridge's delivery of it to the queue a matching rule targets ENDS the wait of a consumer
//! already blocked in a receive of that queue — "the `WaitTimeSeconds` parameter enables
//! long-poll support ... If a message is available, the call returns sooner than
//! `WaitTimeSeconds`" (`ReceiveMessageRequest$WaitTimeSeconds`) — whether that consumer bounded
//! its wait with the queue's own `ReceiveMessageWaitTimeSeconds` or with the parameter on the
//! call, and whichever door asked for the capacity. The consumer makes NO Auto Scaling call
//! while it waits: a client that reacts to a group's capacity through EventBridge calls Amazon
//! SQS and nothing else, so a publication that needed another Auto Scaling call to come out
//! would never reach it.
//!
//! What this adds to the suites beside it. [`crate::group_name_filtered_launch_events`] drives
//! WHICH rule a launch reaches and what the envelope carries, and
//! [`crate::owed_lifecycle_deliveries_without_a_pump`] drives the state this service's own clock
//! pump is in; both of them POLL — they call a receive that waits for nothing, look at what came
//! back and call it again. What only this suite reaches is the consumer that is already INSIDE a
//! waiting receive when the group's launch completes: the client of the recorded scenario starts
//! draining the moment its groups are created, so the publication has to reach a receive that is
//! already in flight rather than one made after it. The rows differ along what bounds that wait
//! and along the door that asked for the capacity, because the rule generalises over both.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::support::{new_engine, query, seed_launch_templates, seed_subnets, tag_values};

/// The `source` and the `detail-type` Auto Scaling publishes a completed launch under, spelled
/// out here rather than imported from the implementation, so a wrong constant there cannot make
/// a row pass.
const EVENT_SOURCE: &str = "aws.autoscaling";
const LAUNCH_SUCCESSFUL: &str = "EC2 Instance Launch Successful";

/// The service principal EventBridge delivers to an Amazon SQS target as, which is what the
/// queue's own resource policy admits.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The launch template every group here launches from.
const TEMPLATE: &str = "waiting-consumer-template";

/// How long one waiting receive is held open, in seconds — the longest Amazon SQS takes
/// (`ReceiveMessageRequest$WaitTimeSeconds`: "values range: 0 to 20 seconds"). Generous on
/// purpose: what a row asserts is that the delivery ENDS the wait, never how fast it ends it.
const LONG_POLL_SECONDS: u64 = 20;

/// How long a row waits for the delivery across reads, and how often it looks again, for the
/// machine so loaded that even a wait of [`LONG_POLL_SECONDS`] ran out first.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// What bounds the consumer's wait: the queue's own configured wait, or the parameter the
/// receive carries.
///
/// SOURCE: `CreateQueue$Attributes` (`ReceiveMessageWaitTimeSeconds`, "the length of time, in
/// seconds, for which a ReceiveMessage action waits for a message to arrive") beside
/// `ReceiveMessageRequest$WaitTimeSeconds`, which the call supplies instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    /// The queue carries the wait and the receive names none, which is how a client that
    /// configures long polling once reads it.
    QueueConfigured,
    /// The queue waits for nothing and the receive carries the wait itself.
    PerCall,
}

/// Which door asked the group for the capacity whose launch is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    /// The group's own create, which asks for its `DesiredCapacity` straight away.
    Create,
    /// A capacity change made on a group that was created holding nothing.
    SetDesiredCapacity,
}

/// One row of the table.
struct Row {
    case: &'static str,
    wait: Wait,
    door: Door,
    group: &'static str,
    rule: &'static str,
}

/// One emulator: Auto Scaling, Amazon EC2, EventBridge and Amazon SQS over ONE shared engine —
/// every service a published launch travels through — with this suite's launch template and a
/// subnet to place a group in.
fn emulator() -> (MultiServiceRouter, String) {
    let engine = new_engine();
    seed_launch_templates(&engine, &[TEMPLATE]);
    let subnet = seed_subnets(&engine, 1)
        .first()
        .map(|subnet| subnet.id.clone())
        .expect("one seeded subnet");
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    (router, subnet)
}

/// One `awsJson` RPC call that must be served, as the JSON it answered.
async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: Value,
) -> Value {
    let (status, answered) = crate::support::json_rpc(
        router,
        signing_name,
        target_prefix,
        json_version,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be served, got {status} with {answered}"
    );
    answered
}

/// One EventBridge call that must be served.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(router, case, "events", "AWSEvents", "1.1", operation, body).await
}

/// One Amazon SQS call that must be served.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(router, case, "sqs", "AmazonSQS", "1.0", operation, body).await
}

/// One Auto Scaling call that must be served.
async fn asg(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Auto Scaling {action} must be served, got {status} with {body}"
    );
    body
}

/// A string member of a JSON answer, or a panic naming the case and what came back.
fn member(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// The ENABLED rule naming this group's launches, pointed at a queue of its own whose grant to
/// EventBridge is scoped to that rule; answers the queue's url.
async fn given_rule_with_queue(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let pattern = json!({
        "source": [EVENT_SOURCE],
        "detail-type": [LAUNCH_SUCCESSFUL],
        "detail": { "AutoScalingGroupName": [row.group] },
    });
    let put = events(
        router,
        case,
        "PutRule",
        json!({
            "Name": row.rule,
            "EventPattern": pattern.to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    let rule_arn = member(case, &put, "/RuleArn");
    // The wait the queue itself carries, which a receive that names none is bounded by.
    let configured = match row.wait {
        Wait::QueueConfigured => LONG_POLL_SECONDS,
        Wait::PerCall => 0,
    };
    let created = sqs(
        router,
        case,
        "CreateQueue",
        json!({
            "QueueName": row.rule,
            "Attributes": { "ReceiveMessageWaitTimeSeconds": configured.to_string() },
        }),
    )
    .await;
    let url = member(case, &created, "/QueueUrl");
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let queue_arn = member(case, &attributes, "/Attributes/QueueArn");
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": rule_arn } },
        }],
    });
    sqs(
        router,
        case,
        "SetQueueAttributes",
        json!({ "QueueUrl": &url, "Attributes": { "Policy": document.to_string() } }),
    )
    .await;
    let targeted = events(
        router,
        case,
        "PutTargets",
        json!({ "Rule": row.rule, "Targets": [{ "Id": "1", "Arn": &queue_arn }] }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: the queue target must be accepted, got {targeted}"
    );
    url
}

/// ONE waiting read of the queue at `url`, bounded the way this row bounds it, as the envelopes
/// it handed over.
///
/// This is the call the consumer is INSIDE when the group's launch completes: it names no
/// `WaitTimeSeconds` where the queue carries the wait, so each row reads the queue exactly as the
/// client that configured it would.
async fn waiting_read(router: &MultiServiceRouter, row: &Row, url: &str) -> Vec<Value> {
    let mut request = json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 });
    if row.wait == Wait::PerCall {
        request["WaitTimeSeconds"] = json!(LONG_POLL_SECONDS);
    }
    let received = sqs(router, row.case, "ReceiveMessage", request).await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut taken = Vec::with_capacity(messages.len());
    for message in &messages {
        let raw = message["Body"].as_str().unwrap_or_default();
        taken.push(serde_json::from_str::<Value>(raw).unwrap_or(Value::Null));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                row.case,
                "DeleteMessage",
                json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
        }
    }
    taken
}

/// Ask the group for the capacity this row's door asks it for.
async fn asked_for_capacity(router: &MultiServiceRouter, row: &Row, subnet: &str) {
    let case = row.case;
    let initial = match row.door {
        Door::Create => "1",
        Door::SetDesiredCapacity => "0",
    };
    asg(
        router,
        case,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", row.group),
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("DesiredCapacity", initial),
            ("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            ("VPCZoneIdentifier", subnet),
        ],
    )
    .await;
    if row.door == Door::SetDesiredCapacity {
        asg(
            router,
            case,
            "SetDesiredCapacity",
            &[
                ("AutoScalingGroupName", row.group),
                ("DesiredCapacity", "1"),
                ("HonorCooldown", "false"),
            ],
        )
        .await;
    }
}

/// RULE: the launch is delivered to the queue the matching rule targets while the consumer is
/// already waiting in a receive of it, and the instance the envelope names is the one the group
/// reports.
async fn the_waiting_consumer_is_handed_the_launch(row: &Row) {
    let case = row.case;
    let (router, subnet) = emulator();
    let url = given_rule_with_queue(&router, row).await;

    // The consumer's read is started FIRST and is already waiting when the capacity is asked
    // for: the two are driven together, and the read is the future polled first, so it reaches
    // its wait before the door beside it is called.
    let (handed, ()) = ::tokio::join!(
        waiting_read(&router, row, &url),
        asked_for_capacity(&router, row, &subnet),
    );

    // The read the consumer was already inside is the one that must be handed the envelope. A
    // machine loaded badly enough to run out even a wait of LONG_POLL_SECONDS gets to look
    // again — what this row asserts is the delivery, never its speed.
    let mut seen = handed;
    let giving_up_at = Instant::now() + DEADLINE;
    let delivered = loop {
        if let Some(found) = seen
            .iter()
            .find(|envelope| envelope["detail-type"] == json!(LAUNCH_SUCCESSFUL))
        {
            break found.clone();
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the {LAUNCH_SUCCESSFUL} envelope on the queue the rule \
             targets inside {DEADLINE:?}, got {seen:?}"
        );
        ::tokio::time::sleep(LOOK_INTERVAL).await;
        seen.extend(waiting_read(&router, row, &url).await);
    };

    assert_eq!(
        (
            delivered["source"].clone(),
            delivered["detail-type"].clone(),
            delivered["detail"]["AutoScalingGroupName"].clone(),
        ),
        (
            json!(EVENT_SOURCE),
            json!(LAUNCH_SUCCESSFUL),
            json!(row.group),
        ),
        "case {case:?}: expected this group's own launch envelope, got {delivered}"
    );
    let named = member(case, &delivered, "/detail/EC2InstanceId");

    // Only now is Auto Scaling asked anything: the instance the envelope names is one the group
    // itself reports, so the envelope reports a launch that really happened.
    let reported = tag_values(
        &asg(
            &router,
            case,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", row.group)],
        )
        .await,
        "InstanceId",
    );
    assert!(
        reported.contains(&named),
        "case {case:?}: the envelope must name an instance the group reports, got {named} beside \
         {reported:?}"
    );
}

#[tokio::test]
async fn a_queue_configured_wait_is_ended_by_the_create_capacity_launch() {
    the_waiting_consumer_is_handed_the_launch(&Row {
        case: "the queue carries the wait; the group's own create asks for the capacity",
        wait: Wait::QueueConfigured,
        door: Door::Create,
        group: "waiting-queue-create-group",
        rule: "waiting-queue-create-rule",
    })
    .await;
}

#[tokio::test]
async fn a_queue_configured_wait_is_ended_by_a_capacity_changes_launch() {
    the_waiting_consumer_is_handed_the_launch(&Row {
        case: "the queue carries the wait; a capacity change asks for the capacity",
        wait: Wait::QueueConfigured,
        door: Door::SetDesiredCapacity,
        group: "waiting-queue-change-group",
        rule: "waiting-queue-change-rule",
    })
    .await;
}

#[tokio::test]
async fn a_per_call_wait_is_ended_by_the_create_capacity_launch() {
    the_waiting_consumer_is_handed_the_launch(&Row {
        case: "the receive carries the wait; the group's own create asks for the capacity",
        wait: Wait::PerCall,
        door: Door::Create,
        group: "waiting-call-create-group",
        rule: "waiting-call-create-rule",
    })
    .await;
}

#[tokio::test]
async fn a_per_call_wait_is_ended_by_a_capacity_changes_launch() {
    the_waiting_consumer_is_handed_the_launch(&Row {
        case: "the receive carries the wait; a capacity change asks for the capacity",
        wait: Wait::PerCall,
        door: Door::SetDesiredCapacity,
        group: "waiting-call-change-group",
        rule: "waiting-call-change-rule",
    })
    .await;
}
