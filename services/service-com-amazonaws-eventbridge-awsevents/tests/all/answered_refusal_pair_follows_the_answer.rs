// SPDX-License-Identifier: CC0-1.0

//! WHAT a dead letter reports for a delivery the TARGET's own service ANSWERED and refused —
//! both attributes of it — end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter` with Amazon SQS
//! and Amazon SNS on the same engine, so every row is read where a consumer of a dead-letter
//! queue reads it: off the message attributes of the dead letter the target's
//! `DeadLetterConfig` queue received.
//!
//! The RULE asserted here: the two attributes of a dead letter for a delivery the target's own
//! service answered come from that ONE answer. The `ERROR_CODE` is EventBridge's own
//! classification of it, never the answering service's error code — a target that was not
//! there to take the event is the RESOURCE class, one that refused the identity the call was
//! made as is the PERMISSION class, and an answer neither of those code sets places is read off
//! the STATUS it was answered with: a CLIENT status is the target rejecting what the delivery
//! handed it, which another attempt would not change, so it is the class EventBridge does not
//! retry (`INVALID_PARAMETER`), while every other unsuccessful answer stays the UNKNOWN class.
//! The `ERROR_MESSAGE` beside it is that same answer, stated ONCE: the sentence the called
//! service worded, followed by one metadata block of the refused call's own facts — the
//! service, the status, the error code and the request id of that one call, and no proxy, there
//! being none in front of the call. It is therefore NOT the calling SDK's rendering of its own
//! error chain, which opens with a wrapper of its own and repeats the service's sentence once
//! per layer it passed through.
//!
//! The table spans that classification rather than one case: its rows differ along the ANSWER
//! the target's service gave — an error code the two code sets do not place, answered with a
//! client status; that service's NOT-FOUND code; another service's AUTHORIZATION code, answered
//! with a different status — and so along the target's SERVICE and the FORM the refusal takes.
//! The unplaced row is the one refusal of a topic target that its service answers about the
//! MESSAGE rather than about the resource or the caller: "every message must include a
//! MessageGroupId" for a FIFO topic (`PublishInput$MessageGroupId`), which no delivery of a
//! rule's target carries, so a FIFO topic target earns a refusal of what it was handed however
//! freely the topic's own policy grants the publish. A control row whose topic is a standard
//! one on the same grant has its event published and parks nothing, so no row can pass because
//! every delivery failed. The remaining class — an answer with a SERVER status, which stays the
//! UNKNOWN class — needs an answering service that faults, so it is pinned over the
//! classification itself in `ops::put_events`' own unit table instead.
//!
//! The harness (the router with EventBridge, Amazon SQS, Amazon SNS, Step Functions, IAM and
//! CloudWatch on one engine) is `tests/all/target_dispatch.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    InvocationOutcome, INVALID_PARAMETER, NO_PERMISSIONS, NO_RESOURCE, SERVICE_PRINCIPAL,
};
use service_com_amazonaws_sns_amazonsimplenotificationservice::state::MESSAGE_GROUP_ID_REQUIRED_REFUSAL;

use crate::target_dispatch::{
    drain, emulator, given_queue, given_rule, invocations, is_request_id, publish, sns, xml_text,
    Emulator, ANSWER_TAIL, QUEUE_ABSENT_SENTENCE, QUEUE_NOT_DISCLOSED_CODE,
    QUEUE_NOT_DISCLOSED_STATUS, REGION, SQS_SERVICE_NAME,
};

/// The rule every row below publishes through, and the id its one target carries.
const RULE: &str = "answered-refusal";
const TARGET_ID: &str = "answered";

/// The dead-letter message attributes this suite reads.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";

/// The IAM action a delivery to a topic target performs on that topic.
const PUBLISH: &str = "sns:Publish";

/// The name Amazon SNS's own error metadata carries, as the SDK layer that relays the call
/// reports that service. Stated here rather than read from the implementation, so a wrong
/// name there cannot make this suite pass.
const SNS_SERVICE_NAME: &str = "AmazonSNS";

/// The error code and the status Amazon SNS answers a publish it will not accept the MESSAGE
/// of: `InvalidParameterException`, whose `awsQueryError` code is the unsuffixed one
/// (`smithy_query(query="shape", shape="InvalidParameterException",
/// model_path="services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json")`,
/// `httpError` 400). Neither of this service's two code sets places it, so the class it is
/// reported under is the one its STATUS decides.
const SNS_INVALID_PARAMETER_CODE: &str = "InvalidParameter";
const SNS_INVALID_PARAMETER_STATUS: u16 = 400;

/// The error code and the status Amazon SNS answers a publish its topic's own policy does not
/// permit: `AuthorizationErrorException`'s `awsQueryError` code, from the same model
/// (`httpError` 403) — an authorization code, which is placed by the code alone.
const SNS_AUTHORIZATION_ERROR_CODE: &str = "AuthorizationError";
const SNS_AUTHORIZATION_ERROR_STATUS: u16 = 403;

/// What opens the metadata block of a relayed AWS answer. A message carrying it twice is the
/// SDK's account of its own error chain rather than the answer the target's service gave.
const BLOCK_OPENING: &str = " (Service: ";

/// Fragments only the calling SDK's own rendering of a caught error carries: none of them is
/// part of the answer a service gave, so none belongs on a dead letter.
const SDK_RENDERING: [&str; 5] = [
    "ServiceError(",
    "ErrorMetadata",
    "service error:",
    "DispatchFailure",
    "SdkBody",
];

/// The block a relayed answer states its own call's facts in, up to the id of that one call.
fn block_head(service: &str, status: u16, code: &str) -> String {
    format!("{BLOCK_OPENING}{service}; Status Code: {status}; Error Code: {code}; Request ID: ")
}

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The document a topic target needs for EventBridge to publish to it at all: the service
/// principal allowed `sns:Publish` on that topic, unconditionally.
fn granting_events(topic_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": SERVICE_PRINCIPAL},
            "Action": PUBLISH,
            "Resource": topic_arn,
        }],
    })
    .to_string()
}

/// How a row brings the target its rule names about.
enum Setup {
    /// A FIFO topic granting this service the publish: the delivery is made and the topic's
    /// own service refuses the MESSAGE, there being no message group for it to be ordered in.
    OrderedTopic,
    /// A standard topic on the same grant, whose publish goes through.
    StandardTopic,
    /// A topic on the document Amazon SNS generates for its owner, which grants this service
    /// nothing.
    TopicGrantingNothing,
    /// A queue ARN of this account and Region that no queue was ever created for.
    QueueNeverCreated,
}

/// The answer a row's target earned, as the dead letter reports it: the facts of the one
/// refused call, the sentence the answering service worded where this suite can state it, and
/// the class this service reports that answer under.
struct Answer {
    service: &'static str,
    status: u16,
    code: &'static str,
    /// The sentence that service worded, where it is fixed text this suite can state. `None`
    /// where the sentence names the call's own terms and is pinned by the suite that owns it
    /// (`topic_target_policy_authorization`), so only its presence is asserted here.
    sentence: Option<&'static str>,
    class: &'static str,
}

/// One row: the case, how its target is brought about, and the answer the dead letter must
/// report — `None` for the control row, whose delivery goes through.
struct Row {
    case: &'static str,
    setup: Setup,
    answer: Option<Answer>,
}

/// A topic called `name`; `ordered` creates a FIFO one, and `granted` installs the document
/// that lets this service publish to it. Answers the topic's ARN. Nothing is subscribed to it:
/// what this suite reads is the answer the PUBLISH earned, which the topic decides whether or
/// not anybody is listening.
async fn given_topic(emulator: &Emulator, case: &str, name: &str, ordered: bool, granted: bool) -> String {
    // A FIFO topic is asked for by the one attribute that settles a topic's type at creation
    // (`FifoTopic`), and its name has to carry the `.fifo` suffix; the deduplication the
    // topic derives from each message body is enabled beside it, so the only ordering fact a
    // publish to it still has to carry is the message group.
    let name = if ordered { format!("{name}.fifo") } else { name.to_string() };
    let mut params: Vec<(&str, &str)> = vec![("Name", &name)];
    if ordered {
        params.extend([
            ("Attributes.entry.1.key", "FifoTopic"),
            ("Attributes.entry.1.value", "true"),
            ("Attributes.entry.2.key", "ContentBasedDeduplication"),
            ("Attributes.entry.2.value", "true"),
        ]);
    }
    let (status, created) = sns(emulator, "CreateTopic", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateTopic answered {status}: {created}"
    );
    let arn = xml_text(&created, "TopicArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TopicArn in {created}"));
    if granted {
        let document = granting_events(&arn);
        let (status, written) = sns(
            emulator,
            "SetTopicAttributes",
            &[
                ("TopicArn", &arn),
                ("AttributeName", "Policy"),
                ("AttributeValue", &document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: SetTopicAttributes answered {status}: {written}"
        );
    }
    arn
}

/// The ARN the row's target names.
async fn given_target(emulator: &Emulator, case: &str, index: usize, setup: &Setup) -> String {
    match setup {
        Setup::OrderedTopic => {
            given_topic(emulator, case, &format!("answered-ordered-{index}"), true, true).await
        }
        Setup::StandardTopic => {
            given_topic(emulator, case, &format!("answered-standard-{index}"), false, true).await
        }
        Setup::TopicGrantingNothing => {
            given_topic(emulator, case, &format!("answered-withheld-{index}"), false, false).await
        }
        Setup::QueueNeverCreated => format!(
            "arn:aws:sqs:{REGION}:{}:answered-never-created-{index}",
            ::engine::emulator_account_id()
        ),
    }
}

/// RULE: a dead letter for a delivery the target's service answered carries that ONE answer —
/// the class EventBridge puts it in, and the answer itself stated once, inside one block of the
/// refused call's own facts.
#[tokio::test]
async fn a_dead_letter_reports_the_one_answer_the_targets_service_gave() {
    let rows = [
        Row {
            case: "a FIFO topic the publish carries no message group for",
            setup: Setup::OrderedTopic,
            answer: Some(Answer {
                service: SNS_SERVICE_NAME,
                status: SNS_INVALID_PARAMETER_STATUS,
                code: SNS_INVALID_PARAMETER_CODE,
                sentence: Some(MESSAGE_GROUP_ID_REQUIRED_REFUSAL),
                class: INVALID_PARAMETER,
            }),
        },
        Row {
            case: "a queue ARN no queue was created for",
            setup: Setup::QueueNeverCreated,
            answer: Some(Answer {
                service: SQS_SERVICE_NAME,
                status: QUEUE_NOT_DISCLOSED_STATUS,
                code: QUEUE_NOT_DISCLOSED_CODE,
                sentence: Some(QUEUE_ABSENT_SENTENCE),
                class: NO_RESOURCE,
            }),
        },
        Row {
            case: "a topic on the document Amazon SNS generates for its owner",
            setup: Setup::TopicGrantingNothing,
            answer: Some(Answer {
                service: SNS_SERVICE_NAME,
                status: SNS_AUTHORIZATION_ERROR_STATUS,
                code: SNS_AUTHORIZATION_ERROR_CODE,
                sentence: None,
                class: NO_PERMISSIONS,
            }),
        },
        Row {
            case: "a standard topic granting this service the publish",
            setup: Setup::StandardTopic,
            answer: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("answered-dlq-{index}")).await;
        let target_arn = given_target(&emulator, case, index, &row.setup).await;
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
        let recorded = invocations(&emulator);
        let outcome = recorded
            .first()
            .map(|(_rule, _arn, outcome)| outcome.clone())
            .unwrap_or_else(|| panic!("case {case:?}: no handover was recorded"));
        let Some(answer) = &row.answer else {
            assert!(
                parked.is_empty(),
                "case {case:?}: a delivery the target took is not dead-lettered, got {parked:?}"
            );
            assert_eq!(
                outcome,
                InvocationOutcome::Invoked,
                "case {case:?}: expected the publish to go through, got {outcome:?}"
            );
            continue;
        };

        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {parked:?}"
        );
        let letter = &parked[0];
        let class = attribute(letter, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            class, answer.class,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {:?} for an answer \
             given under {:?} with status {}, got {class:?} in {letter:?}",
            answer.class, answer.code, answer.status
        );

        // The message is that one answer: the sentence the answering service worded, then ONE
        // block of the refused call's own facts, closing on the id of that call.
        let reported = attribute(letter, ERROR_MESSAGE_ATTRIBUTE);
        let head = block_head(answer.service, answer.status, answer.code);
        let (sentence, trailing) = reported.rsplit_once(head.as_str()).unwrap_or_else(|| {
            panic!("case {case:?}: expected the answer to state {head:?}, got {reported:?}")
        });
        let request_id = trailing.strip_suffix(ANSWER_TAIL).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the block to close {ANSWER_TAIL:?} after the refused \
                 call's id, got {reported:?}"
            )
        });
        assert!(
            is_request_id(request_id),
            "case {case:?}: expected the id of the one refused call in the 8-4-4-4-12 form, got \
             {request_id:?} in {reported:?}"
        );
        assert!(
            !sentence.is_empty(),
            "case {case:?}: expected the answering service's own sentence ahead of the block, \
             got {reported:?}"
        );
        if let Some(expected) = answer.sentence {
            assert_eq!(
                sentence, expected,
                "case {case:?}: expected the sentence {expected:?} that service words for this \
                 refusal, got {sentence:?}"
            );
        }
        // Stated ONCE: the SDK's own rendering of its error chain opens with a wrapper of its
        // own and repeats the service's sentence once per layer it passed through, and a letter
        // carrying that is not the answer the target's service gave.
        assert_eq!(
            reported.matches(BLOCK_OPENING).count(),
            1,
            "case {case:?}: expected the refused call's facts stated once, got {reported:?}"
        );
        assert_eq!(
            reported.matches(sentence).count(),
            1,
            "case {case:?}: expected the answering service's sentence stated once, got \
             {reported:?}"
        );
        for noise in SDK_RENDERING {
            assert!(
                !reported.contains(noise),
                "case {case:?}: expected the service's answer rather than an SDK rendering of \
                 it ({noise:?}), got {reported:?}"
            );
        }
        // The letter and this service's own record of the handover are the SAME account of the
        // same answer: neither names a failure the other does not.
        assert_eq!(
            outcome,
            InvocationOutcome::Failed {
                code: class.clone(),
                message: reported.clone(),
            },
            "case {case:?}: expected the recorded handover to carry the pair the letter does \
             ({class:?}, {reported:?}), got {outcome:?}"
        );
    }
}
