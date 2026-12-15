// SPDX-License-Identifier: CC0-1.0

//! The form a `MessageGroupId` has to take on a STANDARD queue, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule: `MessageGroupId` "is an attribute used in Amazon SQS FIFO (First-In-First-Out)
//! and standard queues ... In standard queues, using MessageGroupId enables fair queues",
//! and the form it publishes — "the length of MessageGroupId is 128 characters. Valid
//! values: alphanumeric characters and punctuation
//! (!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~)" — is the member's own, so it binds a send to a
//! standard queue exactly as it binds one to a FIFO queue. A value the request supplied
//! outside that form is refused with `InvalidParameterValue` before anything is enqueued,
//! and a value inside it is enqueued and comes back verbatim as the message's
//! `MessageGroupId` system attribute.
//!
//! The rows span what the rule generalises over: the LENGTH (one character, the published
//! bound, one past it, none at all), the CHARACTER SET (alphanumeric, punctuation only,
//! a space, a character outside ASCII) and therefore both outcomes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_MESSAGE_TOKEN_LENGTH;
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    attribute_count, call, create_ok, emulator, error_code, message_of, messages, ok,
};

/// The punctuation set the member publishes as valid, copied from
/// `smithy_query(query="doc", shape="SendMessageRequest", member="MessageGroupId")`:
/// "alphanumeric characters and punctuation (!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~)".
const PUBLISHED_PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

/// How a refusal states that `value`, supplied for `MessageGroupId`, is outside that form.
/// Written out here rather than imported so a wrong template in the service cannot make a
/// row pass.
fn refusal_for(value: &str) -> String {
    format!(
        "Value {value} for parameter MessageGroupId is invalid. Reason: MessageGroupId can \
         only include alphanumeric and punctuation characters. 1 to \
         {MAX_MESSAGE_TOKEN_LENGTH} in length."
    )
}

/// One group id a send to a standard queue carries, and whether the queue takes it.
struct Row {
    case: &'static str,
    group_id: String,
    accepted: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single alphanumeric character",
            group_id: "g".to_string(),
            accepted: true,
        },
        Row {
            case: "a tenant tag of alphanumeric characters and punctuation",
            group_id: "tenant:a/b-c_d.e!".to_string(),
            accepted: true,
        },
        Row {
            case: "every character of the published punctuation set",
            group_id: PUBLISHED_PUNCTUATION.to_string(),
            accepted: true,
        },
        Row {
            case: "a group id of exactly the published length",
            group_id: "g".repeat(MAX_MESSAGE_TOKEN_LENGTH),
            accepted: true,
        },
        Row {
            case: "a group id one character past the published length",
            group_id: "g".repeat(MAX_MESSAGE_TOKEN_LENGTH + 1),
            accepted: false,
        },
        Row {
            case: "a group id holding no character at all",
            group_id: String::new(),
            accepted: false,
        },
        Row {
            case: "a group id holding a space, which the published set does not list",
            group_id: "tenant a".to_string(),
            accepted: false,
        },
        Row {
            case: "a group id holding a character outside ASCII",
            group_id: "mandant-grüße".to_string(),
            accepted: false,
        },
        Row {
            case: "a group id holding a control character",
            group_id: "tenant\u{7}a".to_string(),
            accepted: false,
        },
    ]
}

/// The `MessageGroupId` the queue reports for each message it hands over, polled until
/// `wanted` messages have come over or a generous deadline passes.
async fn received_group_ids(
    router: &MultiServiceRouter,
    url: &str,
    wanted: usize,
) -> Vec<(String, Option<String>)> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut delivered: Vec<(String, Option<String>)> = Vec::with_capacity(wanted);
    while delivered.len() < wanted && Instant::now() < deadline {
        let reply = ok(
            router,
            "ReceiveMessage",
            json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "WaitTimeSeconds": 1,
                "MessageSystemAttributeNames": ["MessageGroupId"],
            }),
        )
        .await;
        for message in messages(&reply) {
            delivered.push((
                message["Body"].as_str().unwrap_or_default().to_string(),
                message["Attributes"]["MessageGroupId"]
                    .as_str()
                    .map(str::to_string),
            ));
        }
    }
    delivered
}

/// Every row, each sent to its OWN standard queue: the form rule decides the answer, and a
/// refused send leaves the queue empty.
#[tokio::test]
async fn a_standard_queue_judges_a_message_group_id_by_its_published_form() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let url = create_ok(&router, &format!("fair-queue-{index}"), &json!({})).await;
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": "payload",
                "MessageGroupId": &row.group_id,
            }),
        )
        .await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {}: a group id inside the published form must be taken, got {status} \
                 with {answer}",
                row.case
            );
            assert!(
                answer["MessageId"].as_str().is_some(),
                "case {}: an accepted send answers with a message id, got {answer}",
                row.case
            );
        } else {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "InvalidParameterValue"),
                "case {}: a group id outside the published form must be refused, got \
                 {status} with {answer}",
                row.case
            );
            assert_eq!(
                message_of(&answer),
                refusal_for(&row.group_id),
                "case {}: the refusal must name the parameter and the value, got {answer}",
                row.case
            );
        }

        let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
        assert_eq!(
            held,
            i64::from(row.accepted),
            "case {}: the queue must hold {} message(s), got {held}",
            row.case,
            i64::from(row.accepted)
        );
    }
}

/// What one queue holds after a run of accepted and refused sends: the accepted bodies
/// alone, each carrying the group id its send supplied, verbatim.
#[tokio::test]
async fn an_accepted_group_id_comes_back_verbatim_and_a_refused_send_enqueues_nothing() {
    let router = emulator();
    let url = create_ok(&router, "fair-queue-round-trip", &json!({})).await;

    let mut expected: Vec<(String, Option<String>)> = Vec::new();
    for row in rows() {
        let body = format!("body-for-{}", row.case);
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": &body,
                "MessageGroupId": &row.group_id,
            }),
        )
        .await;
        assert_eq!(
            status,
            if row.accepted { 200 } else { 400 },
            "case {}: expected the send to be {}, got {status} with {answer}",
            row.case,
            if row.accepted { "taken" } else { "refused" }
        );
        if row.accepted {
            expected.push((body, Some(row.group_id.clone())));
        }
    }

    let mut delivered = received_group_ids(&router, &url, expected.len()).await;
    delivered.sort();
    expected.sort();
    assert_eq!(
        delivered, expected,
        "case the round trip: the queue must hold exactly the accepted bodies with their \
         group ids verbatim, got {delivered:?}"
    );
}

/// The one member of the input, over one queue: the group id a send supplies is the group
/// id a consumer reads, whatever punctuation it holds.
#[tokio::test]
async fn a_punctuation_only_group_id_is_stored_as_sent() {
    let router = emulator();
    let url = create_ok(&router, "fair-queue-punctuation", &json!({})).await;
    let sent: Value = json!({
        "QueueUrl": &url,
        "MessageBody": "punctuation",
        "MessageGroupId": PUBLISHED_PUNCTUATION,
    });
    ok(&router, "SendMessage", sent).await;

    let delivered = received_group_ids(&router, &url, 1).await;
    assert_eq!(
        delivered,
        vec![(
            "punctuation".to_string(),
            Some(PUBLISHED_PUNCTUATION.to_string())
        )],
        "case the punctuation tag: the group id must come back verbatim, got {delivered:?}"
    );
}
