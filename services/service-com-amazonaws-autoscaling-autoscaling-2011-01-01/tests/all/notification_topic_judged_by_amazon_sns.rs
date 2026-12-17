// SPDX-License-Identifier: CC0-1.0

//! A `TopicARN` naming another service's resource is judged by AMAZON SNS, and its refusal is
//! relayed to the caller.
//!
//! The RULE under test: `PutNotificationConfiguration` "configures an Auto Scaling group to send
//! notifications when specified events take place"
//! (`smithy_query(query="operation",operation="PutNotificationConfiguration")`) on a `TopicARN`,
//! "the Amazon Resource Name (ARN) of the Amazon SNS topic" (same operation), and the
//! configuration confirms itself on that topic as it is made. So the value does not stay inside
//! Auto Scaling: a well-formed ARN naming a resource of ANOTHER service's namespace is handed to
//! Amazon SNS with the notification, Amazon SNS refuses it as a parameter, and the caller is told
//! what THAT service answered — the downstream sentence verbatim, then the envelope the SDK layer
//! states around a relayed call: which service answered, with what HTTP status, under which
//! request id and after how many attempts. Nothing is stored either way.
//!
//! Why it matters: the envelope is the only signal distinguishing "Auto Scaling asked Amazon SNS
//! and Amazon SNS rejected the ARN" from a parameter check made locally. Clients and operators
//! that match on that wording — the form every Auto Scaling SDK surfaces — do not recognise a
//! sentence Auto Scaling worded itself, and tooling that parses the embedded service and status
//! finds nothing.
//!
//! The rows span what the rule generalises over: WHICH other namespace the ARN names (a queue, a
//! FIFO queue, a function, this service's own resource, and the Amazon SNS namespace in another
//! case), against the two kinds of value the rule
//! does NOT send downstream — a value no ARN can be read out of, which keeps this service's own
//! form refusal, and an Amazon SNS topic ARN, which is stored. The request id is per-run, so the
//! rows assert the template around it and that two calls do not report one id.
//!
//! The differential leg: the SAME queue ARN is ACCEPTED as a lifecycle hook's notification
//! target, so the refusal belongs to `PutNotificationConfiguration`'s `TopicARN` and not to the
//! queue.
//!
//! Amazon SQS and Amazon SNS are mounted BESIDE Auto Scaling and Amazon EC2 on the SAME engine, so
//! the refusal relayed is one Amazon SNS really answered over the in-process hop.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::delete_notification_configuration::{configured, topic_arn, TEST_NOTIFICATION};
use crate::lifecycle_hooks::{create_group, described_hooks, put_hook};
use crate::put_notification_configuration_event_types::put_configuration_result;
use crate::support::{json_rpc, new_engine, p, seed_launch_templates, REGION};

/// The launch template every group here is created from — the name the hook harness's own group
/// create names.
const TEMPLATE: &str = "lt-1";

/// The transition the differential leg's hook is put for.
const TRANSITION: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The sentence Amazon SNS answers for a destination that is a well-formed ARN naming no topic of
/// that service: its bare parameter refusal, naming the member alone. Written out here rather than
/// taken from either crate, so the assertion does not take the implementation's word for it.
const SNS_INVALID_TOPIC_ARN: &str = "Invalid parameter: TopicArn";

/// The whole message this service refuses a value that is no ARN at all with: the member as the
/// model names it, and the value the request carried.
fn invalid_topic_arn_message(value: &str) -> String {
    format!("Invalid TopicARN: {value}")
}

/// The opening of the clause the relayed envelope states, up to the request id it carries.
fn relayed_head(reason: &str, status: u16) -> String {
    format!("{reason} (Service: Sns, Status Code: {status}, Request ID: ")
}

/// The close of that clause: the attempt count of a call made exactly once, the in-process hop
/// being made once.
const RELAYED_TAIL: &str = ") (SDK Attempt Count: 1)";

/// One emulator: Auto Scaling, Amazon EC2, Amazon SQS and Amazon SNS over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine = new_engine();
    seed_launch_templates(&engine, &[TEMPLATE]);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One Amazon SQS call over its own wire, which must succeed.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, parsed) = json_rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: SQS {operation} expected 200, got {status}: {parsed}"
    );
    parsed
}

/// Create the queue `name` carrying `attributes` through Amazon SQS's own wire and answer the ARN
/// that service reports for it.
async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    attributes: Value,
) -> String {
    let created = sqs(
        router,
        case,
        "CreateQueue",
        json!({ "QueueName": name, "Attributes": attributes }),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let reported = sqs(
        router,
        case,
        "GetQueueAttributes",
        json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    reported["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {reported}"))
        .to_string()
}

/// How a row's value has to be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answered {
    /// Amazon SNS judged it: the refusal is relayed, and this is the sentence that service
    /// worded — `None` where this suite states only the envelope around it, the sentence being
    /// Amazon SNS's own for a resource field no topic name could be.
    Relayed(Option<&'static str>),
    /// This service's own form refusal, no service having been asked.
    Local,
    /// Stored: a topic ARN this service accepts.
    Stored,
}

/// RULE: a `TopicARN` naming another service's resource is refused with the refusal Amazon SNS
/// answered, inside the relayed-call envelope; a value no ARN can be read out of keeps this
/// service's own sentence; a topic ARN is stored. Nothing is stored for any refusal.
#[tokio::test]
async fn a_topic_arn_of_another_namespace_is_refused_as_amazon_sns_refused_it() {
    let router = emulator();
    let group = "notification-topic-relay-group";
    create_group(&router, group).await;
    let account = ::engine::emulator_account_id();
    let queue = given_queue(
        &router,
        "the queue every row names",
        "relay-queue",
        json!({}),
    )
    .await;
    // "FifoQueue" is what makes a queue a FIFO queue, and its name carries the `.fifo` suffix
    // (Amazon SQS `CreateQueue$Attributes`).
    let fifo = given_queue(
        &router,
        "the FIFO queue a row names",
        "relay-queue.fifo",
        json!({ "FifoQueue": "true" }),
    )
    .await;

    let rows: Vec<(&str, String, Answered)> = vec![
        (
            "a queue ARN of this account",
            queue.clone(),
            Answered::Relayed(Some(SNS_INVALID_TOPIC_ARN)),
        ),
        (
            "a FIFO queue ARN, whose name carries the suffix",
            fifo.clone(),
            Answered::Relayed(Some(SNS_INVALID_TOPIC_ARN)),
        ),
        (
            "a function ARN, whose resource field is a path",
            format!("arn:aws:lambda:{REGION}:{account}:function:relay-fn"),
            Answered::Relayed(None),
        ),
        (
            "an ARN of this service's own namespace",
            format!(
                "arn:aws:autoscaling:{REGION}:{account}:autoScalingGroup:g:autoScalingGroupName/g"
            ),
            Answered::Relayed(None),
        ),
        (
            "the Amazon SNS namespace in another case, which names no topic of that service",
            format!("arn:aws:SNS:{REGION}:{account}:relay-miscased-topic"),
            Answered::Relayed(Some(SNS_INVALID_TOPIC_ARN)),
        ),
        (
            "text carrying no ARN separators at all",
            "not-an-arn".to_string(),
            Answered::Local,
        ),
        (
            "an Amazon SNS topic ARN",
            topic_arn("relay-topic"),
            Answered::Stored,
        ),
    ];

    for (case, value, answered) in rows {
        let (status, code, message) =
            put_configuration_result(&router, group, &value, &[TEST_NOTIFICATION.to_string()])
                .await;
        let stored = configured(&router, case, group).await;
        match answered {
            Answered::Stored => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} {code:?}: {message:?}"
                );
                assert_eq!(
                    stored,
                    vec![(value.clone(), TEST_NOTIFICATION.to_string())],
                    "case {case:?}: the stored configuration must read back on the group, got \
                     {stored:?}"
                );
                continue;
            }
            Answered::Local => {
                assert_eq!(
                    (status, code.as_str()),
                    (400, "ValidationError"),
                    "case {case:?}: expected a 400 ValidationError, got {status} {code:?}: \
                     {message:?}"
                );
                assert_eq!(
                    message,
                    invalid_topic_arn_message(&value),
                    "case {case:?}: expected this service's own form refusal, got {message:?}"
                );
            }
            Answered::Relayed(reason) => {
                assert_eq!(
                    (status, code.as_str()),
                    (400, "ValidationError"),
                    "case {case:?}: expected a 400 ValidationError, got {status} {code:?}: \
                     {message:?}"
                );
                assert!(
                    message.ends_with(RELAYED_TAIL),
                    "case {case:?}: expected the relayed envelope to close {RELAYED_TAIL:?}, got \
                     {message:?}"
                );
                match reason {
                    Some(reason) => assert!(
                        message.starts_with(&relayed_head(reason, 400)),
                        "case {case:?}: expected the message to open {:?}, got {message:?}",
                        relayed_head(reason, 400)
                    ),
                    None => assert!(
                        message.contains(" (Service: Sns, Status Code: 400, Request ID: ")
                            && !message.starts_with(" (Service:"),
                        "case {case:?}: expected Amazon SNS's own sentence then the relayed \
                         clause, got {message:?}"
                    ),
                }
                let request_id = message
                    .rsplit_once("Request ID: ")
                    .and_then(|(_, rest)| rest.strip_suffix(RELAYED_TAIL))
                    .unwrap_or_default();
                assert!(
                    !request_id.is_empty() && !request_id.contains(' '),
                    "case {case:?}: expected the relayed call's own request id, got \
                     {request_id:?}"
                );
            }
        }
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused configuration must store nothing, got {stored:?}"
        );
    }
}

/// RULE: the request id belongs to the relayed CALL, so two refusals of the same value do not
/// report one id.
#[tokio::test]
async fn each_relayed_refusal_reports_its_own_request_id() {
    let router = emulator();
    let group = "notification-topic-relay-ids";
    create_group(&router, group).await;
    let case = "the same queue ARN refused twice";
    let queue = given_queue(&router, case, "relay-id-queue", json!({})).await;

    let mut ids = Vec::new();
    for _ in 0..2 {
        let (status, code, message) =
            put_configuration_result(&router, group, &queue, &[TEST_NOTIFICATION.to_string()])
                .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationError"),
            "case {case:?}: expected a 400 ValidationError, got {status} {code:?}: {message:?}"
        );
        let id = message
            .rsplit_once("Request ID: ")
            .and_then(|(_, rest)| rest.strip_suffix(RELAYED_TAIL))
            .unwrap_or_default()
            .to_string();
        assert!(
            !id.is_empty(),
            "case {case:?}: expected the relayed call's own request id, got {message:?}"
        );
        ids.push(id);
    }
    assert_ne!(
        ids[0], ids[1],
        "case {case:?}: each relayed call reports its own request id, got {ids:?} twice"
    );
}

/// RULE: the refusal is about `PutNotificationConfiguration`'s `TopicARN` alone — a lifecycle
/// hook's notification target takes the SAME queue ARN, because a hook publishes to a queue by
/// design.
#[tokio::test]
async fn a_lifecycle_hook_accepts_the_queue_arn_the_topic_member_refuses() {
    let router = emulator();
    let group = "notification-topic-relay-differential";
    create_group(&router, group).await;
    let case = "the queue both calls name";
    let queue = given_queue(&router, case, "relay-differential-queue", json!({})).await;

    let (status, code, message) =
        put_configuration_result(&router, group, &queue, &[TEST_NOTIFICATION.to_string()]).await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationError"),
        "case {case:?}: the configuration must be refused, got {status} {code:?}: {message:?}"
    );

    let hook = "queue-target";
    let role = format!("arn:aws:iam::{}:role/relay-hook-role", ::engine::emulator_account_id());
    let (status, code, message) = put_hook(
        &router,
        group,
        hook,
        &[
            p("LifecycleTransition", TRANSITION),
            p("NotificationTargetARN", queue.clone()),
            p("RoleARN", role.clone()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hook naming the same queue must be served, got {status} {code:?}: \
         {message:?}"
    );
    let reported = described_hooks(&router, group, &[hook]).await;
    assert_eq!(
        reported
            .first()
            .map(|hook| hook.notification_target_arn.clone()),
        Some(queue.clone()),
        "case {case:?}: the hook must be listed with the queue as its target, got {reported:?}"
    );
}
