// SPDX-License-Identifier: CC0-1.0

//! WHICH class a dead letter carries for a delivery the documents in force over its target
//! withheld, across the target services EventBridge reaches that way and told apart by what
//! those documents SAID about the call — end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter` with Amazon SQS and Amazon SNS on the same engine, so every row is read
//! where a consumer of a dead-letter queue reads it: off the message attributes of the dead
//! letter the target's `DeadLetterConfig` queue received.
//!
//! The RULE asserted here: a queue target is reached with `sqs:SendMessage` as the service
//! principal and no role ("for Lambda functions, Amazon SNS topics and Amazon SQS queues,
//! EventBridge relies on resource-based policies", `PutTargets`), and Amazon SQS answers every
//! send the documents in force over the queue did not permit the same way — it models no
//! authorization failure on `SendMessage` at all
//! (`smithy_query(query="operation", operation="SendMessage",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
//! because it does not disclose a queue it will not let the caller write to, and answers
//! `QueueDoesNotExist` (HTTP 400, `awsQueryError` code
//! `AWS.SimpleQueueService.NonExistentQueue`) under the fixed sentence that states the absence
//! and the want of access without saying which holds. ONE answer, so the CLASS EventBridge
//! dead-letters the delivery under is decided by what the queue's document said about the
//! call, which is the only thing that distinguishes the two failures:
//!
//! * a document that admits this service's send on that queue NOWHERE — none at all, a grant
//!   of another action, a grant to another principal, a grant over another queue, or a grant
//!   an explicit `Deny` refuses — names neither the caller nor the call, which is also the
//!   position of a queue that is not there: the delivery is the RESOURCE class
//!   (`NO_RESOURCE`), the class that answer's own not-found code belongs to;
//! * a document carrying an `Allow` of THIS principal's `sqs:SendMessage` on THAT queue which
//!   withheld only this delivery through a `Condition` on the grant — a grant scoped by
//!   `aws:SourceArn` to another rule, for one — names the caller, the call and the queue, and
//!   only scopes them more narrowly than this delivery: the queue is there, it is addressed as
//!   the grant names it, and what the delivery lacks is a permission for the rule making it,
//!   so it is the PERMISSION class (`NO_PERMISSIONS`).
//!
//! Every queue row then asserts the SAME sentence inside `ERROR_MESSAGE`, so the class is the
//! only thing that differs between the two groups and no row can pass on a wrong answer; and
//! the repair test below shows the queue of a condition-withheld delivery receives the next
//! event once the grant's condition names the rule that is publishing, with nothing else
//! changed.
//!
//! A target whose service DOES answer an authorization failure needs none of that reading: an
//! Amazon SNS topic whose policy grants this service nothing answers
//! `AuthorizationErrorException` (`awsQueryError` code `AuthorizationError`, HTTP 403,
//! `smithy_query(query="shape", shape="AuthorizationErrorException",
//! model_path="services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json")`),
//! and that answer's own code is already the permission class — the row that spans the rule
//! past the one service whose refusal has to be told apart from an absence.
//!
//! The rows differ along what the rule generalises over: the target's SERVICE, WHICH part of a
//! statement fails to cover the call (its `Principal`, its `Action`, its `Resource`, its
//! `Effect`), and, for the
//! conditioned grants, along the KEY the clause tests (`aws:SourceArn`, `aws:SourceAccount`)
//! and the OPERATOR it tests it with (`ArnEquals`, `ArnLike`, `StringEquals`, `Null`) — all
//! IAM's own, because a queue's `Policy` is an IAM policy document
//! (`smithy_query(query="doc", shape="com.amazonaws.sqs#QueueAttributeName")`). A control row
//! whose grant is scoped to the publishing rule's own ARN is delivered, so no row passes
//! because every delivery failed.
//!
//! The harness (the router with EventBridge, Amazon SQS and the other services a target lives
//! in, on one engine) is `tests/all/target_dispatch.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    rule_arn, DEFAULT_EVENT_BUS_NAME, NO_PERMISSIONS, NO_RESOURCE, SERVICE_PRINCIPAL,
};

use crate::target_dispatch::{
    drain, emulator, given_queue, given_queue_with_policy, given_rule, publish, sns, sqs,
    xml_text, Emulator, QUEUE_ABSENT_SENTENCE, QUEUE_NOT_DISCLOSED_SENTENCE, REGION,
};

/// The rule every row below publishes through.
const RULE: &str = "scoped-grant-classified";

/// The id the one failing target of that rule carries.
const TARGET_ID: &str = "withheld";

/// The dead-letter message attributes this suite reads.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";
const TARGET_ARN_ATTRIBUTE: &str = "TARGET_ARN";

/// The IAM action a delivery to a queue target performs on that queue, and one it does not.
const SEND_MESSAGE: &str = "sqs:SendMessage";
const OTHER_ACTION: &str = "sqs:ReceiveMessage";

/// The error code Amazon SNS answers a publish its topic's document does not permit
/// (`AuthorizationErrorException`'s `awsQueryError` code) — stated here rather than read from
/// any implementation, so a wrong answer cannot make this suite pass.
const AUTHORIZATION_ERROR: &str = "AuthorizationError";

/// The fixed head of the sentence Amazon SQS answers a send on a queue carrying NO document at
/// all: everything up to the queue it names, which the row's target-ARN assertion covers.
const UNAUTHORIZED_SENTENCE_HEAD: &str =
    "User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: ";

/// A statement list wrapped as a policy document.
fn document(statements: Value) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// An `Allow` of `action` to the service principal `principal` on `resource`, scoped by
/// `condition` when the row states one.
fn grant(principal: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": {"Service": principal},
        "Action": action,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// The ARN of a rule of this account that is not the one publishing here.
fn another_rules_arn() -> String {
    rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, "somebody-elses-rule")
}

/// An account that is not this one, as `aws:SourceAccount` names an account.
fn another_account() -> String {
    "210987654321".to_string()
}

/// A grant of the send scoped by `aws:SourceArn` to another rule, compared with `ArnEquals`.
fn scoped_to_another_rule(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"ArnEquals": {"aws:SourceArn": another_rules_arn()}})),
    )]))
}

/// The same grant, written with the pattern operator rather than the equality one.
fn scoped_to_another_rule_by_pattern(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"ArnLike": {"aws:SourceArn": format!("{}*", another_rules_arn())}})),
    )]))
}

/// A grant of the send scoped by `aws:SourceAccount` to another account.
fn scoped_to_another_account(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"StringEquals": {"aws:SourceAccount": another_account()}})),
    )]))
}

/// A grant of the send scoped to callers that carry NO `aws:SourceArn` at all, which a rule's
/// delivery always carries — so the clause holds for no delivery of any rule.
fn scoped_to_an_absent_source(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"Null": {"aws:SourceArn": "true"}})),
    )]))
}

/// A grant of the send scoped by `aws:SourceArn` to the rule that IS publishing, which
/// authorizes this delivery.
fn scoped_to_this_rule(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"ArnEquals": {
            "aws:SourceArn": rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, RULE),
        }})),
    )]))
}

/// A grant of the send to a service principal that is not this one.
fn granting_another_principal(queue_arn: &str) -> String {
    document(json!([grant(
        "s3.amazonaws.com",
        SEND_MESSAGE,
        queue_arn,
        None
    )]))
}

/// A grant of another action of the same service to this service.
fn granting_another_action(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        OTHER_ACTION,
        queue_arn,
        None
    )]))
}

/// A grant of the send naming a queue other than the one it is attached to.
fn granting_another_queue(_queue_arn: &str) -> String {
    let other = format!(
        "arn:aws:sqs:{REGION}:{}:somebody-elses-queue",
        ::engine::emulator_account_id()
    );
    document(json!([grant(SERVICE_PRINCIPAL, SEND_MESSAGE, &other, None)]))
}

/// A grant of the send with an explicit `Deny` of it beside the grant.
fn granting_then_denying(queue_arn: &str) -> String {
    document(json!([
        grant(SERVICE_PRINCIPAL, SEND_MESSAGE, queue_arn, None),
        {
            "Effect": "Deny",
            "Principal": {"Service": SERVICE_PRINCIPAL},
            "Action": SEND_MESSAGE,
            "Resource": queue_arn,
        },
    ]))
}

/// How a row brings the target its rule names about.
enum Setup {
    /// A queue carrying the document the row's function builds from its own ARN, or none at
    /// all when the function is `None`.
    Queue(Option<fn(&str) -> String>),
    /// An Amazon SNS topic on the document that service generates for its owner, which grants
    /// this service nothing — a publish that service answers as an authorization refusal.
    TopicGrantingNothing,
    /// A queue ARN of this account and Region that no queue was ever created for.
    NeverCreated,
}

/// One row: the case, the target it names, the class the dead letter must carry and what the
/// answer beside it must state — `None` for the control row, whose delivery goes
/// through.
struct Row {
    case: &'static str,
    setup: Setup,
    expected: Option<(&'static str, &'static str)>,
}

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A topic called `name` on the document Amazon SNS generates for its owner; answers its ARN.
/// Nothing is subscribed to it: what the row reads is the answer the PUBLISH earned, which that
/// topic's own document decides whether or not anybody is listening.
async fn given_topic(emulator: &Emulator, case: &str, name: &str) -> String {
    let (status, created) = sns(emulator, "CreateTopic", &[("Name", name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateTopic answered {status}: {created}"
    );
    xml_text(&created, "TopicArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TopicArn in {created}"))
}

/// The ARN the row's target names, and the url of its queue when the row has one.
async fn given_target(
    emulator: &Emulator,
    case: &str,
    index: usize,
    setup: &Setup,
) -> (String, Option<String>) {
    match setup {
        Setup::Queue(policy) => {
            let policy: Option<&dyn Fn(&str) -> String> = policy
                .as_ref()
                .map(|written| written as &dyn Fn(&str) -> String);
            let (url, arn) =
                given_queue_with_policy(emulator, &format!("scoped-target-{index}"), policy).await;
            (arn, Some(url))
        }
        Setup::TopicGrantingNothing => (
            given_topic(emulator, case, &format!("scoped-topic-{index}")).await,
            None,
        ),
        Setup::NeverCreated => (
            format!(
                "arn:aws:sqs:{REGION}:{}:scoped-never-created-{index}",
                ::engine::emulator_account_id()
            ),
            None,
        ),
    }
}

/// Write `policy` onto the queue at `url`, as a client repairing the grant does.
async fn write_policy(emulator: &Emulator, case: &str, url: &str, policy: &str) {
    let (status, body) = sqs(
        emulator,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": { "Policy": policy } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetQueueAttributes answered {status} {body}"
    );
}

/// RULE: the class of a withheld delivery follows what the documents in force over the target
/// said about the call — the permission class where a document grants this service that call
/// and a condition on the grant withheld this delivery, or where the target's service answers
/// the refusal as an authorization failure, and the resource class where no document admits
/// the call at all — while the answer beside the class is the one that service gives such a
/// call.
#[tokio::test]
async fn the_class_of_a_withheld_delivery_follows_what_the_documents_granted() {
    let rows = [
        Row {
            case: "a grant scoped by aws:SourceArn to another rule",
            setup: Setup::Queue(Some(scoped_to_another_rule)),
            expected: Some((NO_PERMISSIONS, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a grant scoped by aws:SourceArn to another rule, compared as a pattern",
            setup: Setup::Queue(Some(scoped_to_another_rule_by_pattern)),
            expected: Some((NO_PERMISSIONS, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a grant scoped by aws:SourceAccount to another account",
            setup: Setup::Queue(Some(scoped_to_another_account)),
            expected: Some((NO_PERMISSIONS, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a grant scoped to callers carrying no aws:SourceArn at all",
            setup: Setup::Queue(Some(scoped_to_an_absent_source)),
            expected: Some((NO_PERMISSIONS, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a queue carrying no policy at all",
            setup: Setup::Queue(None),
            // No document at all: that service answers under its authorization code instead,
            // naming the principal, the call and the queue.
            expected: Some((NO_PERMISSIONS, UNAUTHORIZED_SENTENCE_HEAD)),
        },
        Row {
            case: "a grant of the send to another service principal",
            setup: Setup::Queue(Some(granting_another_principal)),
            expected: Some((NO_RESOURCE, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a grant of another action of the same service",
            setup: Setup::Queue(Some(granting_another_action)),
            expected: Some((NO_RESOURCE, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a grant of the send over another queue",
            setup: Setup::Queue(Some(granting_another_queue)),
            expected: Some((NO_RESOURCE, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a grant of the send an explicit Deny refuses beside it",
            setup: Setup::Queue(Some(granting_then_denying)),
            expected: Some((NO_RESOURCE, QUEUE_NOT_DISCLOSED_SENTENCE)),
        },
        Row {
            case: "a queue ARN no queue was created for",
            setup: Setup::NeverCreated,
            expected: Some((NO_RESOURCE, QUEUE_ABSENT_SENTENCE)),
        },
        Row {
            case: "a topic on the document Amazon SNS generates for its owner",
            setup: Setup::TopicGrantingNothing,
            expected: Some((NO_PERMISSIONS, AUTHORIZATION_ERROR)),
        },
        Row {
            case: "a grant scoped by aws:SourceArn to the rule that is publishing",
            setup: Setup::Queue(Some(scoped_to_this_rule)),
            expected: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("scoped-dlq-{index}")).await;
        let (target_arn, target_url) = given_target(&emulator, case, index, &row.setup).await;
        given_rule(
            &emulator,
            RULE,
            json!([{
                "Id": TARGET_ID,
                "Arn": target_arn,
                "DeadLetterConfig": { "Arn": dead_letter_arn },
                "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 60 },
            }]),
        )
        .await;

        publish(&emulator).await;

        let parked = drain(&emulator, &dead_letter_url).await;
        let Some((class, states)) = row.expected else {
            assert!(
                parked.is_empty(),
                "case {case:?}: a delivery the grant's condition admits parks nothing, got \
                 {parked:?}"
            );
            let url = target_url
                .clone()
                .unwrap_or_else(|| panic!("case {case:?}: expected a queue target"));
            let delivered = drain(&emulator, &url).await;
            assert_eq!(
                delivered.len(),
                1,
                "case {case:?}: expected the granting queue to receive the event, got \
                 {delivered:?}"
            );
            continue;
        };

        if let Some(url) = &target_url {
            let leaked = drain(&emulator, url).await;
            assert!(
                leaked.is_empty(),
                "case {case:?}: a withheld delivery leaves the target empty, got {leaked:?}"
            );
        }
        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {parked:?}"
        );
        let message = &parked[0];
        let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
        assert!(
            reported.contains(states),
            "case {case:?}: expected the answer that service gives such a call to state \
             {states:?}, got {reported:?}"
        );
        let reported_class = attribute(message, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            reported_class, class,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {class:?} beside the \
             answer {reported:?}, got {reported_class:?}"
        );
        assert_eq!(
            attribute(message, TARGET_ARN_ATTRIBUTE),
            target_arn,
            "case {case:?}: expected the dead letter to name the target, got {message:?}"
        );
    }
}

/// The queue a condition-withheld delivery was dead-lettered for is there and addressed as its
/// own grant names it: widening that grant's condition to the rule that is publishing — with
/// the rule, the target and the queue otherwise untouched — delivers the NEXT matching event to
/// that very queue, which is what the permission class tells an operator to do.
#[tokio::test]
async fn the_queue_a_scoped_grant_withheld_takes_the_next_event_once_the_grant_names_the_rule() {
    let case = "a grant widened from another rule to the one publishing";
    let emulator = emulator();
    let (dead_letter_url, dead_letter_arn) = given_queue(&emulator, "scoped-repair-dlq").await;
    let (target_url, target_arn) = given_queue_with_policy(
        &emulator,
        "scoped-repair-target",
        Some(&scoped_to_another_rule),
    )
    .await;
    given_rule(
        &emulator,
        RULE,
        json!([{
            "Id": TARGET_ID,
            "Arn": target_arn,
            "DeadLetterConfig": { "Arn": dead_letter_arn },
            "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 60 },
        }]),
    )
    .await;

    publish(&emulator).await;

    let parked = drain(&emulator, &dead_letter_url).await;
    assert_eq!(
        parked.len(),
        1,
        "case {case:?}: expected one dead letter before the grant is widened, got {parked:?}"
    );
    let class = attribute(&parked[0], ERROR_CODE_ATTRIBUTE);
    assert_eq!(
        class, NO_PERMISSIONS,
        "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {NO_PERMISSIONS:?}, got \
         {class:?} in {:?}",
        parked[0]
    );
    let delivered = drain(&emulator, &target_url).await;
    assert!(
        delivered.is_empty(),
        "case {case:?}: the withheld delivery reached the target, got {delivered:?}"
    );

    // Nothing but the condition on the queue's own grant changes.
    write_policy(
        &emulator,
        case,
        &target_url,
        &scoped_to_this_rule(&target_arn),
    )
    .await;

    publish(&emulator).await;

    let delivered = drain(&emulator, &target_url).await;
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: expected the same queue to receive the next event once its grant names \
         the publishing rule, got {delivered:?}"
    );
    let parked = drain(&emulator, &dead_letter_url).await;
    assert!(
        parked.is_empty(),
        "case {case:?}: expected nothing further on the dead-letter queue, got {parked:?}"
    );
}
