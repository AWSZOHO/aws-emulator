// SPDX-License-Identifier: CC0-1.0

//! What a LONG-POLLING consumer of a rule's queue is handed for an EBS volume, end to end over
//! the wire.
//!
//! THE RULE: an `EBS Volume Notification` reports an outcome of the VOLUME's OWN lifecycle —
//! the volume coming into being and the volume leaving the account — published onto the
//! account's default EventBridge bus, so a consumer waiting on the queue a rule delivers to is
//! answered BY THAT DELIVERY: the envelope ends the one receive the consumer is already waiting
//! in rather than being left for a later call ("the duration (in seconds) for which the call
//! waits for a message to arrive in the queue before returning. If a message is available, the
//! call returns sooner than `WaitTimeSeconds`", `ReceiveMessageRequest$WaitTimeSeconds`). A
//! call that only changes WHICH INSTANCE HOLDS the volume and SUCCEEDS in doing so — an attach,
//! a detach — changes no lifecycle state of the volume, so it publishes nothing and the same
//! receive comes back with no message at all.
//!
//! WHY THIS SUITE EXISTS beside the ones that already pin which calls publish
//! (`volume_create_notifications.rs`, `volume_delete_notifications.rs` and the router's
//! `ec2_volume_attachment_calls_publish_no_notification.rs`): every one of those reads the
//! queue with a receive that waits for NOTHING and looks again in a loop of its own. A client
//! that watches a queue long-polls instead — it asks the queue to hold its call open until
//! something arrives — and that is a different path through the chain: the outcome falls due
//! while the consumer's call is already in flight, and the publication EC2 makes has to reach a
//! consumer that is waiting rather than one that is about to ask. Nothing pinned that, which is
//! how a volume notification could be delivered to every looping reader in this tree and still
//! leave a long-polling client waiting out its whole wait on each look.
//!
//! The rows differ along what the rule generalises over: the volume the outcome belongs to (its
//! type, its size and whether its IOPS are provisioned), the lifecycle outcome itself (the
//! volume created and the volume deleted) and how long a wait the consumer asks the queue to
//! hold its call open for.
//!
//! Nothing here reads this crate's own state: EventBridge and Amazon SQS are mounted BESIDE
//! Amazon EC2 on one engine, exactly as the assembled router mounts them, and every envelope is
//! read off the queue a real rule on the real default bus delivered it to.

use std::time::Instant;

use serde_json::{Value, json};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_event_bus::{
    DELIVERY_BUDGET, POLL_INTERVAL, assert_envelope, ec2_ok, emulator, p, resources, sqs_ok,
    watched_queue,
};
use super::ec2_query::{element, elements, indexed};

/// The `detail-type` and the `detail.event` / `detail.result` a volume's own lifecycle outcomes
/// are published under, spelled out here rather than imported from the service crate, so a
/// wrong constant in the implementation cannot make this suite pass.
const VOLUME_NOTIFICATION: &str = "EBS Volume Notification";
const CREATE_VOLUME_EVENT: &str = "createVolume";
const DELETE_VOLUME_EVENT: &str = "deleteVolume";
const AVAILABLE: &str = "available";
const DELETED: &str = "deleted";

/// The volume state and the attachment state an attach settles in.
const IN_USE: &str = "in-use";
const ATTACHED: &str = "attached";

/// An AMI id of the right FORM that this account holds no image for: the launch is still served,
/// and its root device is the one the image this crate publishes by default carries.
const AMI: &str = "ami-0123456789abcdef0";

/// The device the attachment is exposed at: a data device, so the instance's own root device is
/// left where the launch put it.
const DATA_DEVICE: &str = "/dev/sdf";

/// The zone the volumes of the first table are created in: a zone of the Region every call of
/// these suites is signed for (`super::ec2_event_bus::REGION`).
const ZONE: &str = "us-east-1a";

/// The longest wait a consumer may ask a queue to hold its call open for: "valid values: 0 to
/// 20" (`ReceiveMessageRequest$WaitTimeSeconds`).
const LONGEST_WAIT_SECONDS: i32 = 20;

/// A shorter wait of the same kind, so no row's answer depends on the consumer having asked for
/// the longest one. Both are many times over the span this service settles a volume's create in
/// — which is what the positive legs below measure out loud — so a row's verdict is about the
/// delivery reaching a waiting consumer and never about how fast the host runs.
const SHORTER_WAIT_SECONDS: i32 = 10;

/// The window the NEGATIVE half is read over: one receive held open this long with nothing to
/// hand over. It is read between two positives on the very same queue, each of which is
/// answered inside one such receive, so a window of this length is one in which a publication
/// of the attach or the detach would have arrived.
const SILENCE_WINDOW_SECONDS: i32 = 5;

/// One `ReceiveMessage` that asks the queue at `url` to hold the call open for `wait` seconds,
/// answering the envelopes it handed over — and taking each of them off the queue, so a later
/// receive reports only what arrived after this one.
///
/// ONE call: what this suite is about is what a consumer's single waiting receive is answered
/// with, so nothing here looks again.
async fn long_poll(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wait: i32,
) -> Vec<Value> {
    let received = sqs_ok(
        router,
        case,
        "ReceiveMessage",
        json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": wait }),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::with_capacity(messages.len());
    for message in messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs_ok(
                router,
                case,
                "DeleteMessage",
                json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
        }
        let body = message["Body"].as_str().unwrap_or_default();
        envelopes.push(::serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
            panic!("case {case:?}: a delivered event is JSON ({error}): {body}")
        }));
    }
    envelopes
}

/// The one envelope a single waiting receive handed over for `volume_arn` reporting `event`,
/// with everything else that receive handed over named in the failure.
///
/// The assertion is about ONE receive: a consumer that long-polls a rule's queue is answered by
/// the delivery, so an outcome that needs a second call is a failure of this leg.
async fn answered_with(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    volume_arn: &str,
    event: &str,
    wait: i32,
) -> Value {
    let handed = long_poll(router, case, url, wait).await;
    let mine: Vec<&Value> = handed
        .iter()
        .filter(|envelope| {
            resources(envelope).iter().any(|named| named == volume_arn)
                && envelope["detail"]["event"].as_str() == Some(event)
        })
        .collect();
    assert_eq!(
        mine.len(),
        1,
        "case {case:?}: one receive held open for {wait}s must be answered with the one {event} \
         outcome of {volume_arn}, got {mine:?} among {handed:?}"
    );
    mine[0].clone()
}

/// Every member a volume-lifecycle envelope carries, asserted off the one envelope `envelope`.
fn assert_outcome(case: &str, envelope: &Value, volume_arn: &str, event: &str, result: &str) {
    assert_envelope(case, VOLUME_NOTIFICATION, envelope);
    assert_eq!(
        resources(envelope),
        vec![volume_arn.to_string()],
        "case {case:?}: the envelope names the one volume it is about, got {envelope}"
    );
    let detail = &envelope["detail"];
    assert_eq!(
        detail["event"].as_str(),
        Some(event),
        "case {case:?}: expected the event {event}, got {envelope}"
    );
    assert_eq!(
        detail["result"].as_str(),
        Some(result),
        "case {case:?}: expected the result {result}, got {envelope}"
    );
    assert_eq!(
        detail["cause"].as_str(),
        Some(""),
        "case {case:?}: an outcome that did not fail states no cause, got {envelope}"
    );
    let request_id = detail["request-id"].as_str().unwrap_or_default();
    assert!(
        ::service_common::query_error_envelope::is_request_id(request_id),
        "case {case:?}: the outcome names the call it belongs to, got {request_id:?} in \
         {envelope}"
    );
}

/// One volume created in `zone` with `extra` beside the zone and the size, answering the volume
/// id it was accepted under and the ARN the account knows it by.
async fn create_volume(
    router: &MultiServiceRouter,
    case: &str,
    zone: &str,
    extra: &[(String, String)],
) -> (String, String) {
    let mut params = vec![p("AvailabilityZone", zone), p("Size", "4")];
    params.extend(extra.iter().cloned());
    let body = ec2_ok(router, case, "CreateVolume", &params).await;
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeId, got {body}"));
    let volume_arn = element(&body, "volumeArn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeArn, got {body}"));
    (volume_id, volume_arn)
}

/// Look at `volume_id` until its report holds every state in `expected`, so the call made next
/// is made then and not before.
async fn until_volume(
    router: &MultiServiceRouter,
    case: &str,
    volume_id: &str,
    expected: &[&str],
) {
    let deadline = Instant::now() + DELIVERY_BUDGET;
    loop {
        let body = ec2_ok(
            router,
            case,
            "DescribeVolumes",
            &indexed("VolumeId", &[volume_id]),
        )
        .await;
        let states = elements(&body, "status");
        if expected
            .iter()
            .all(|state| states.iter().any(|got| got == state))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {volume_id} must report {expected:?}, got {states:?} in {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One instance launched from [`AMI`] and looked at until it runs, answering its id and the
/// Availability Zone it runs in — a volume can only be attached to an instance of its own zone,
/// and the zone is read off the instance rather than written here.
async fn running_instance(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let launched = ec2_ok(
        router,
        case,
        "RunInstances",
        &[p("ImageId", AMI), p("MinCount", "1"), p("MaxCount", "1")],
    )
    .await;
    let instance_id = element(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must report its instance: {launched}"));
    let deadline = Instant::now() + DELIVERY_BUDGET;
    loop {
        let body = ec2_ok(
            router,
            case,
            "DescribeInstances",
            &indexed("InstanceId", &[&instance_id]),
        )
        .await;
        if elements(&body, "name").iter().any(|name| name == "running") {
            let zone = element(&body, "availabilityZone").unwrap_or_else(|| {
                panic!("case {case:?}: the instance must report its zone: {body}")
            });
            return (instance_id, zone);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} must reach running before a volume is attached to it, \
             got {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the volume a lifecycle outcome is read for and the wait its consumer asks for.
struct Row {
    case: &'static str,
    /// The members the create adds beyond the zone and the size.
    extra: Vec<(String, String)>,
    /// How long the consumer asks the queue to hold its call open for.
    wait: i32,
}

/// THE RULE's positive half: a volume's own lifecycle outcome ends the ONE receive a consumer of
/// the rule's queue is already waiting in — the create's outcome, which falls due after the
/// create was answered, and the delete's, which the call itself made a fact.
#[tokio::test]
async fn a_lifecycle_outcome_answers_a_consumer_already_waiting_on_the_rules_queue() {
    let case = "the volume lifecycle wiring";
    let router = emulator();
    let url = watched_queue(&router, case, "ebs-volume-long-poll", VOLUME_NOTIFICATION).await;

    let rows = [
        Row {
            case: "a gp3 volume, the longest wait a consumer may ask for",
            extra: vec![p("VolumeType", "gp3")],
            wait: LONGEST_WAIT_SECONDS,
        },
        Row {
            case: "a gp2 volume, a shorter wait of the same kind",
            extra: vec![p("VolumeType", "gp2")],
            wait: SHORTER_WAIT_SECONDS,
        },
        Row {
            case: "an io2 volume whose IOPS the request provisions",
            extra: vec![p("VolumeType", "io2"), p("Iops", "100")],
            wait: LONGEST_WAIT_SECONDS,
        },
    ];

    for row in &rows {
        let case = row.case;
        // The create is answered with a `creating` volume, so the outcome this envelope reports
        // is not a fact yet: the receive below is already waiting when it falls due.
        let (volume_id, volume_arn) = create_volume(&router, case, ZONE, &row.extra).await;
        let created = answered_with(
            &router,
            case,
            &url,
            &volume_arn,
            CREATE_VOLUME_EVENT,
            row.wait,
        )
        .await;
        assert_outcome(case, &created, &volume_arn, CREATE_VOLUME_EVENT, AVAILABLE);

        // The other outcome of the same volume, read through a receive of the same kind: the
        // volume leaves the account, and a consumer waiting on the queue is told.
        until_volume(&router, case, &volume_id, &[AVAILABLE]).await;
        ec2_ok(&router, case, "DeleteVolume", &[p("VolumeId", &volume_id)]).await;
        let deleted = answered_with(
            &router,
            case,
            &url,
            &volume_arn,
            DELETE_VOLUME_EVENT,
            row.wait,
        )
        .await;
        assert_outcome(case, &deleted, &volume_arn, DELETE_VOLUME_EVENT, DELETED);
    }
}

/// THE RULE's negative half, read between two positives on the same queue: a successful attach
/// and a successful detach publish nothing, so a consumer that holds a receive open across each
/// of them is handed no message at all.
#[tokio::test]
async fn an_attach_and_a_detach_hand_a_waiting_consumer_nothing() {
    let case = "a volume created, attached, detached and deleted";
    let router = emulator();
    let url = watched_queue(&router, case, "ebs-volume-attachment-silence", VOLUME_NOTIFICATION)
        .await;

    let (instance_id, zone) = running_instance(&router, case).await;
    let (volume_id, volume_arn) =
        create_volume(&router, case, &zone, &[p("VolumeType", "gp3")]).await;

    // The live positive the negative is read against: this queue answers a waiting consumer.
    let created = answered_with(
        &router,
        case,
        &url,
        &volume_arn,
        CREATE_VOLUME_EVENT,
        LONGEST_WAIT_SECONDS,
    )
    .await;
    assert_outcome(case, &created, &volume_arn, CREATE_VOLUME_EVENT, AVAILABLE);

    // The attach: the volume changes holder, and nothing about its own lifecycle happens.
    until_volume(&router, case, &volume_id, &[AVAILABLE]).await;
    ec2_ok(
        &router,
        case,
        "AttachVolume",
        &[
            p("VolumeId", &volume_id),
            p("InstanceId", &instance_id),
            p("Device", DATA_DEVICE),
        ],
    )
    .await;
    until_volume(&router, case, &volume_id, &[IN_USE, ATTACHED]).await;
    let after_attach = long_poll(&router, case, &url, SILENCE_WINDOW_SECONDS).await;
    assert!(
        after_attach.is_empty(),
        "case {case:?}: a successful attach of {volume_id} publishes nothing, so a receive held \
         open for {SILENCE_WINDOW_SECONDS}s across it is handed nothing, got {after_attach:?}"
    );

    // The detach: the same, in the other direction.
    ec2_ok(
        &router,
        case,
        "DetachVolume",
        &[
            p("VolumeId", &volume_id),
            p("InstanceId", &instance_id),
            p("Device", DATA_DEVICE),
        ],
    )
    .await;
    until_volume(&router, case, &volume_id, &[AVAILABLE]).await;
    let after_detach = long_poll(&router, case, &url, SILENCE_WINDOW_SECONDS).await;
    assert!(
        after_detach.is_empty(),
        "case {case:?}: a successful detach of {volume_id} publishes nothing, so a receive held \
         open for {SILENCE_WINDOW_SECONDS}s across it is handed nothing, got {after_detach:?}"
    );

    // The second positive, so neither silence above is ever read as "this queue delivers
    // nothing": the volume leaves the account and the same consumer is answered at once.
    ec2_ok(&router, case, "DeleteVolume", &[p("VolumeId", &volume_id)]).await;
    let deleted = answered_with(
        &router,
        case,
        &url,
        &volume_arn,
        DELETE_VOLUME_EVENT,
        LONGEST_WAIT_SECONDS,
    )
    .await;
    assert_outcome(case, &deleted, &volume_arn, DELETE_VOLUME_EVENT, DELETED);
}
