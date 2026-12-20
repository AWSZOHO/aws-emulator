// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH REFUSAL A REQUEST CARRYING MORE THAN ONE FAULT DRAWS, and for
//! the `Reason:` clause a value outside a published value set carries, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared harness in
//! [`super::support`].
//!
//! Two rules are under test:
//!
//! 1. **An attribute value outside the value SET its own documentation publishes is refused
//!    `InvalidAttributeValue` at HTTP 400 with the sentence naming the attribute AND the clause
//!    stating that the value is not a supported one; a value that broke a different rule of the
//!    same attribute class — a number outside a published range, text of the wrong form —
//!    carries the sentence alone.** The clause is the only thing that tells those classes apart
//!    on the wire, since all of them share the code, the status and the leading sentence.
//! 2. **A map carrying BOTH an attribute the call does not have and an attribute it does have
//!    with a value it does not take is refused for the NAME by `CreateQueue` and for the VALUE
//!    by `SetQueueAttributes`**: a create judges the attribute set against the queue it is
//!    about to build, while a write to a queue that already exists judges the values it is
//!    about to store on it.
//!
//! The tables span what each rule generalises over rather than one example: every attribute
//! that publishes a value set and several values outside each, every value-fault class beside
//! them, each published bound of a range and one past it, both calls that take an attribute
//! map, and several unknown names against several refused values.
//!
//! The queue a request ADDRESSES is resolved before any of this ([`super::zz_probe_tmp`]).
//!
//! The `Attributes` map reaches a handler as an unordered map, so none of these refusals can
//! depend on the order a request wrote its keys in; the rows therefore vary the faults and the
//! call rather than the spelling order.

use serde_json::{json, Value};

use super::support::{
    all_attributes, call, create, create_ok, emulator, error_code, fifo_attributes, message_of,
};

/// The refusal classes these rows assert.
const INVALID_ATTRIBUTE_VALUE: &str = "InvalidAttributeValue";
const INVALID_ATTRIBUTE_NAME: &str = "InvalidAttributeName";

/// The sentence a refused attribute VALUE carries, and the clause a value outside a published
/// value set adds to it — written out here rather than imported, so a drifting constant in the
/// service cannot make a row pass.
fn refused_value(attribute: &str) -> String {
    format!("Invalid value for the parameter {attribute}.")
}

fn refused_unsupported_value(attribute: &str) -> String {
    format!("{} Reason: not a supported value.", refused_value(attribute))
}

/// Every attribute whose own documentation publishes the values it takes, with values outside
/// that set and values inside it.
///
/// Source: `smithy_query(query="doc", shape="com.amazonaws.sqs#CreateQueueRequest",
/// member="Attributes",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`
/// — "Valid values are messageGroup and queue" (`DeduplicationScope`) and "Valid values are
/// perQueue and perMessageGroupId" (`FifoThroughputLimit`). Spelled out here rather than
/// imported, so an attribute the service forgot cannot make a row pass.
const PUBLISHED_VALUE_SETS: &[(&str, &[&str], &[&str])] = &[
    (
        "DeduplicationScope",
        &["messageGroup", "queue"],
        &["messagegroup", "MESSAGEGROUP", "perQueue", "none", " queue"],
    ),
    (
        "FifoThroughputLimit",
        &["perQueue", "perMessageGroupId"],
        &["perqueue", "PERQUEUE", "messageGroup", "perMessage", "1"],
    ),
];

/// Attribute values that break a DIFFERENT rule of their own attribute: a number outside the
/// range the attribute publishes — on each published bound and one past it — and text no number
/// or document can be read in.
///
/// Source: the same `Attributes` documentation — "An integer from 60 (1 minute) to 1,209,600
/// (14 days)" (`MessageRetentionPeriod`), "An integer from 0 to 43,200 (12 hours)"
/// (`VisibilityTimeout`), "An integer from 0 to 900 seconds" (`DelaySeconds`).
const OTHER_VALUE_FAULTS: &[(&str, &str, bool)] = &[
    // (attribute, value, whether the attribute takes it)
    ("MessageRetentionPeriod", "60", true),
    ("MessageRetentionPeriod", "1209600", true),
    ("MessageRetentionPeriod", "59", false),
    ("MessageRetentionPeriod", "1209601", false),
    ("MessageRetentionPeriod", "not-a-number", false),
    ("VisibilityTimeout", "0", true),
    ("VisibilityTimeout", "43200", true),
    ("VisibilityTimeout", "43201", false),
    ("VisibilityTimeout", "-1", false),
    ("DelaySeconds", "0", true),
    ("DelaySeconds", "900", true),
    ("DelaySeconds", "901", false),
    ("ContentBasedDeduplication", "true", true),
    ("ContentBasedDeduplication", "yes", false),
];

/// A FIFO queue carries every attribute these rows drive, including the high-throughput pair,
/// so one queue serves every row of the value tables.
fn fifo_queue_name(row: usize) -> String {
    format!("values-{row}.fifo")
}

/// The map a row supplies to set `attribute` to `value`, with the other half of the one PAIR
/// rule these attributes carry alongside: "the perMessageGroupId value is allowed only when
/// the value for DeduplicationScope is messageGroup", so a row driving one half supplies the
/// half that keeps the pair admissible and is judged on its own value.
fn pair_safe_map(attribute: &str, value: &str) -> Value {
    match attribute {
        "FifoThroughputLimit" => {
            json!({"DeduplicationScope": "messageGroup", attribute.to_string(): value})
        }
        "DeduplicationScope" => {
            json!({"FifoThroughputLimit": "perQueue", attribute.to_string(): value})
        }
        _ => json!({ attribute.to_string(): value }),
    }
}

/// Rule 1, on both calls that take an attribute map: a value outside the set its attribute
/// publishes carries the `Reason:` clause, and a value that broke another rule of the same
/// attribute carries the sentence alone.
#[tokio::test]
async fn a_value_outside_a_published_set_is_refused_with_the_unsupported_reason() {
    let router = emulator();
    let url = create_ok(&router, "values-set.fifo", &fifo_attributes(&[])).await;

    for (attribute, accepted, refused) in PUBLISHED_VALUE_SETS {
        for value in *accepted {
            let (status, parsed) = call(
                &router,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": pair_safe_map(attribute, value)}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {attribute}={value}: a published value must be accepted, got {status} with \
                 {parsed}"
            );
        }
        for value in *refused {
            let (status, parsed) = call(
                &router,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": {attribute.to_string(): value}}),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (
                    400,
                    INVALID_ATTRIBUTE_VALUE,
                    refused_unsupported_value(attribute)
                ),
                "case SetQueueAttributes {attribute}={value}: expected the unsupported-value \
                 clause, got {status} with {parsed}"
            );
            // The same value supplied at creation time draws the same sentence.
            let (status, parsed) = create(
                &router,
                &format!("created-{attribute}.fifo"),
                &fifo_attributes(&[(attribute, value)]),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (
                    400,
                    INVALID_ATTRIBUTE_VALUE,
                    refused_unsupported_value(attribute)
                ),
                "case CreateQueue {attribute}={value}: expected the unsupported-value clause, \
                 got {status} with {parsed}"
            );
        }
    }
}

/// The other value-fault classes keep the sentence alone, on each published bound and one past
/// it, through both calls.
#[tokio::test]
async fn a_value_that_broke_another_rule_of_its_attribute_states_no_reason() {
    for (row, (attribute, value, taken)) in OTHER_VALUE_FAULTS.iter().enumerate() {
        let router = emulator();
        let url = create_ok(&router, &fifo_queue_name(row), &fifo_attributes(&[])).await;
        let (status, parsed) = call(
            &router,
            "SetQueueAttributes",
            &json!({"QueueUrl": url, "Attributes": {attribute.to_string(): value}}),
        )
        .await;
        if *taken {
            assert_eq!(
                status, 200,
                "case {attribute}={value}: a value the attribute publishes must be accepted, got \
                 {status} with {parsed}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, INVALID_ATTRIBUTE_VALUE, refused_value(attribute)),
            "case {attribute}={value}: expected the sentence alone, got {status} with {parsed}"
        );
    }
}

/// Every unknown attribute name these rows drive, beside every value fault: the pair a request
/// carrying both is refused for depends on the CALL and not on which of them it is.
const UNKNOWN_NAMES: &[&str] = &["Bogus", "Quota", "ApproximateNumberOfMessages"];
const REFUSED_VALUES: &[(&str, &str)] = &[
    ("ReceiveMessageWaitTimeSeconds", "21"),
    ("MessageRetentionPeriod", "30"),
    ("VisibilityTimeout", "not-a-number"),
    ("DeduplicationScope", "nowhere"),
];

/// Rule 2: for a map carrying an unknown name AND a bad value, the create answers the name and
/// the write to an existing queue answers the value.
#[tokio::test]
async fn the_two_calls_answer_opposite_faults_for_a_map_carrying_both() {
    for (row, name) in UNKNOWN_NAMES.iter().enumerate() {
        for (index, (attribute, value)) in REFUSED_VALUES.iter().enumerate() {
            let router = emulator();
            let url = create_ok(&router, &format!("both-{row}-{index}.fifo"), &fifo_attributes(&[]))
                .await;
            let before = all_attributes(&router, &url).await;

            let (status, parsed) = call(
                &router,
                "SetQueueAttributes",
                &json!({
                    "QueueUrl": url,
                    "Attributes": { name.to_string(): "x", attribute.to_string(): value },
                }),
            )
            .await;
            let expected_value_message = match *attribute {
                "DeduplicationScope" => refused_unsupported_value(attribute),
                _ => refused_value(attribute),
            };
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (400, INVALID_ATTRIBUTE_VALUE, expected_value_message),
                "case SetQueueAttributes {name} + {attribute}={value}: expected the value fault, \
                 got {status} with {parsed}"
            );
            assert_eq!(
                all_attributes(&router, &url).await,
                before,
                "case SetQueueAttributes {name} + {attribute}={value}: a refused write must \
                 change nothing about the queue"
            );

            let (status, parsed) = create(
                &router,
                &format!("creating-{row}-{index}.fifo"),
                &fifo_attributes(&[(name, "x"), (attribute, value)]),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (
                    400,
                    INVALID_ATTRIBUTE_NAME,
                    format!("Unknown Attribute {name}.")
                ),
                "case CreateQueue {name} + {attribute}={value}: expected the name fault, got \
                 {status} with {parsed}"
            );
        }
    }
}

