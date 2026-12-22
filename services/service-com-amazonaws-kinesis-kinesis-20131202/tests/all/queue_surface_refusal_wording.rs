// SPDX-License-Identifier: CC0-1.0

//! How the QUEUE surface of this service words the refusal of a value its own model does not
//! admit, and of an identifier its validator does not admit, end to end over the wire.
//!
//! RULE 1: which HALF a constraint clause states — `Value '<value>' at '<path>'` or
//! `Value at '<path>'` — follows the MEMBER as its own INPUT SHAPE declares it, and every
//! clause of the QUEUE control plane's inputs (the create, the read, the update, the delete and
//! the listing) and of the record-distribution update's input states NO value: the member path
//! and the requirement alone, whatever the class of constraint the value broke (a `@range`, a
//! `@length`, a `@pattern`, a value set, a `@required` member the request omitted), whatever
//! kind of shape the member targets, and however deep in the request the member sits. The
//! member of the SAME name at an input outside those shapes states the value that was
//! submitted, which the contrast rows drive on the stream surface.
//!
//! RULE 2: a `QueueARN` whose resource identifier is no NAME of this service — one carrying a
//! path separator, an ARN's own `:` or any other character the name members of this model are
//! not written with — is outside the class this service's validator applies to the member, and
//! is refused in the constraint envelope quoting the member's own published expression; an
//! identifier that class ADMITS and this service still cannot address a queue by — one longer
//! than a name of this service may be — is refused on the FORMAT of the identifier, in the one
//! sentence this service states for an ARN of the wrong form; and a well-formed queue ARN
//! naming no queue is a lookup MISS, which is a third answer. All three hold for every
//! operation of the queue control plane that addresses a queue by its ARN.
//!
//! The rows span what the rules generalise over rather than the one recorded case: which
//! member carries the value, which operation and input shape declares it, which constraint
//! class it broke, and which part of the ARN grammar a malformed identifier breaks.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses,
//! codes and messages asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, stream_arn, Emulator, REGION};

/// The error code every constraint refusal of this surface answers with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code a lookup that finds no queue answers with on the queue control plane
/// (`smithy_query(query="operation",operation="DescribeQueue")` lists
/// `ResourceNotFoundException` with `httpError` 400).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The `@length` maximum of `QueueName`, which is the longest identifier a queue ARN of this
/// service carries (`smithy_query(query="shape",shape="QueueName")` -> len 1..128, pattern
/// `^[a-zA-Z0-9_.-]+$`).
const MAX_QUEUE_NAME_LENGTH: usize = 128;

/// The expression `QueueARN` declares, as a clause quotes it: the model's own
/// (`smithy_query(query="shape",shape="QueueARN")`) without the `^`/`$` pair a whole-value match
/// is written with.
const QUEUE_ARN_EXPRESSION: &str = r"arn:aws.*:kinesis:.*:\d{12}:queue/\S+";

/// The sentence this service states for an ARN of the wrong form, with the kind the member
/// addresses filled in — fixed text, quoting nothing of the request.
const QUEUE_ARN_FORMAT_INVALID: &str = "The format of the queue ARN is invalid.";

/// AWS's envelope around the one clause these refusals carry.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// A queue ARN of this emulator's account in this Region naming `identifier`, which is the form
/// `QueueARN`'s own expression admits (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`).
fn queue_arn(identifier: &str) -> String {
    format!(
        "arn:aws:kinesis:{REGION}:{}:queue/{identifier}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The code and message `operation` refuses `body` with, asserting the client-error status.
async fn refusal(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    body: &Value,
) -> (String, String) {
    let (status, response) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected the refusal, got {status} with body {response}"
    );
    (error_code(&response), error_message(&response))
}

/// RULE 1: every clause of the queue control plane and of the record-distribution update states
/// the member and the requirement alone, while the member of the same name at another input
/// states the value the request carried.
#[tokio::test]
async fn the_queue_surface_states_no_value_in_a_constraint_clause() {
    let emulator = Emulator::new();
    let past_the_name = "q".repeat(MAX_QUEUE_NAME_LENGTH + 1);
    let past_the_arn = format!("{}{}", queue_arn("padded"), "n".repeat(2048));
    let stream = stream_arn(REGION, "queue-surface-wording");

    // (case, operation, body, the clause the refusal must carry). Every bound is the model's:
    // `smithy_query(query="operation",operation="CreateQueue,ListQueues,DeleteQueue,
    // DescribeQueue,UpdateQueue,UpdateStreamRecordDistributionStrategy")` and
    // `smithy_query(query="shape",shape="QueueName,QueueARN,QueueAttributes,
    // ListQueuesInputLimit,QueueStreamConfigurationList,StreamId,RecordDistributionStrategy")`.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // The recorded case: an attribute two members deep, past the `@range` maximum
            // `VisibilityTimeoutSeconds` declares (0..43200).
            "a visibility timeout past its range",
            "CreateQueue",
            json!({
                "QueueName": "queue-surface-wording",
                "StreamConfigurationList": [{ "StreamARN": stream }],
                "QueueAttributes": { "VisibilityTimeoutSeconds": 43_201 },
            }),
            "Value at 'queueAttributes.visibilityTimeoutSeconds' failed to satisfy constraint: \
             Member must have value less than or equal to 43200"
                .to_string(),
        ),
        (
            // The other end of that same interval, so the clause is not a property of one bound.
            "a visibility timeout below its range",
            "CreateQueue",
            json!({
                "QueueName": "queue-surface-wording",
                "StreamConfigurationList": [{ "StreamARN": stream }],
                "QueueAttributes": { "VisibilityTimeoutSeconds": -1 },
            }),
            "Value at 'queueAttributes.visibilityTimeoutSeconds' failed to satisfy constraint: \
             Member must have value greater than or equal to 0"
                .to_string(),
        ),
        (
            // A `@pattern` on the queue's own name, at the same input.
            "a queue name outside its expression",
            "CreateQueue",
            json!({
                "QueueName": "bad queue name!!",
                "StreamConfigurationList": [{ "StreamARN": stream }],
            }),
            "Value at 'queueName' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: [a-zA-Z0-9_.-]+"
                .to_string(),
        ),
        (
            // A `@length` on that same name.
            "a queue name past its length",
            "CreateQueue",
            json!({
                "QueueName": past_the_name,
                "StreamConfigurationList": [{ "StreamARN": stream }],
            }),
            format!(
                "Value at 'queueName' failed to satisfy constraint: Member must have length \
                 less than or equal to {MAX_QUEUE_NAME_LENGTH}"
            ),
        ),
        (
            // A LIST member's own `@length`: the kind of shape does not decide the half either,
            // so the collection the request carried is not quoted.
            "an empty stream configuration list",
            "CreateQueue",
            json!({ "QueueName": "queue-surface-wording", "StreamConfigurationList": [] }),
            "Value at 'streamConfigurationList' failed to satisfy constraint: Member must have \
             length greater than or equal to 1"
                .to_string(),
        ),
        (
            // A MAP member at the same input.
            "an empty tag map",
            "CreateQueue",
            json!({
                "QueueName": "queue-surface-wording",
                "StreamConfigurationList": [{ "StreamARN": stream }],
                "Tags": {},
            }),
            "Value at 'tags' failed to satisfy constraint: Member must have length greater than \
             or equal to 1"
                .to_string(),
        ),
        (
            // The listing's page size, which is the recorded case at that operation.
            "a queue listing's page size past its range",
            "ListQueues",
            json!({ "MaxResults": 10_001 }),
            "Value at 'maxResults' failed to satisfy constraint: Member must have value less \
             than or equal to 10000"
                .to_string(),
        ),
        (
            "a queue listing's page size below its range",
            "ListQueues",
            json!({ "MaxResults": 0 }),
            "Value at 'maxResults' failed to satisfy constraint: Member must have value greater \
             than or equal to 1"
                .to_string(),
        ),
        (
            "a queue listing's empty stream filter",
            "ListQueues",
            json!({ "StreamFilter": [] }),
            "Value at 'streamFilter' failed to satisfy constraint: Member must have length \
             greater than or equal to 1"
                .to_string(),
        ),
        (
            // The ARN the three operations that address a queue carry, past the member's own
            // `@length` of 2048 — the recorded case at the read and the delete.
            "a queue ARN past its length at the read",
            "DescribeQueue",
            json!({ "QueueARN": past_the_arn }),
            "Value at 'queueARN' failed to satisfy constraint: Member must have length less \
             than or equal to 2048"
                .to_string(),
        ),
        (
            "a queue ARN past its length at the delete",
            "DeleteQueue",
            json!({ "QueueARN": past_the_arn }),
            "Value at 'queueARN' failed to satisfy constraint: Member must have length less \
             than or equal to 2048"
                .to_string(),
        ),
        (
            "a queue ARN past its length at the update",
            "UpdateQueue",
            json!({
                "QueueARN": past_the_arn,
                "QueueAttributes": { "VisibilityTimeoutSeconds": 30 },
            }),
            "Value at 'queueARN' failed to satisfy constraint: Member must have length less \
             than or equal to 2048"
                .to_string(),
        ),
        (
            // A `@required` member the request omits: the clause states no value at all, not
            // even the `null` an absent member is otherwise stated with.
            "a read naming no queue ARN",
            "DescribeQueue",
            json!({}),
            "Value at 'queueARN' failed to satisfy constraint: Member must not be null"
                .to_string(),
        ),
        (
            // The record-distribution update's own input, whose clauses state no value either:
            // the stream it addresses by ARN, the recorded case at that operation.
            "a stream ARN outside its expression",
            "UpdateStreamRecordDistributionStrategy",
            json!({ "StreamARN": "stream/one", "RecordDistributionStrategy": "AUTO" }),
            r"Value at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\d{12}:stream/\S+"
                .to_string(),
        ),
        (
            // The same input's stream id, outside the expression `StreamId` declares. Its
            // `@pattern` describes a value of exactly 24 characters, so an id past the member's
            // own `@length` breaks both requirements and a clause about the expression alone is
            // the one a single-clause refusal carries.
            "a stream id outside its expression",
            "UpdateStreamRecordDistributionStrategy",
            json!({
                "StreamARN": stream,
                "StreamId": "stream-id-one",
                "RecordDistributionStrategy": "AUTO",
            }),
            "Value at 'streamId' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: [a-z0-9]{20}-[a-z0-9]{3}"
                .to_string(),
        ),
        (
            // And the strategy it sets, whose value set no value the request named holds.
            "a distribution strategy nothing distributes by",
            "UpdateStreamRecordDistributionStrategy",
            json!({ "StreamARN": stream, "RecordDistributionStrategy": "ROUND_ROBIN" }),
            "Value at 'recordDistributionStrategy' failed to satisfy constraint: Member must \
             satisfy enum value set: [AUTO, USER_PARTITION_KEY]"
                .to_string(),
        ),
    ];

    for (case, operation, body, clause) in rows {
        let (code, message) = refusal(&emulator, case, operation, &body).await;
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code} with {message:?}"
        );
        assert_eq!(
            message,
            envelope(&clause),
            "case {case}: expected the clause {clause:?}, got {message:?}"
        );
    }
}

/// A `StreamConfigurationList` the member's own `@length` admits and that does not name exactly
/// one data stream is refused in the sentence AWS states for that rule — fixed apart from the
/// count one list may name, so a request naming two streams and one naming ten read alike.
#[tokio::test]
async fn a_stream_configuration_list_names_exactly_one_stream() {
    let emulator = Emulator::new();
    const EXACTLY_ONE: &str = "The stream configuration list should contain exactly 1 stream.";

    // Each count past the one a queue delivers from: "a queue delivers records from a single
    // data stream" (`CreateQueueInput$StreamConfigurationList`).
    for count in [2usize, 3, 10] {
        let configurations: Vec<Value> = (0..count)
            .map(|index| json!({ "StreamARN": stream_arn(REGION, &format!("queue-one-stream-{index}")) }))
            .collect();
        let case = format!("a list naming {count} streams");
        let (code, message) = refusal(
            &emulator,
            &case,
            "CreateQueue",
            &json!({
                "QueueName": "queue-one-stream",
                "StreamConfigurationList": configurations,
            }),
        )
        .await;
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code} with {message:?}"
        );
        assert_eq!(
            message, EXACTLY_ONE,
            "case {case}: expected {EXACTLY_ONE:?}, got {message:?}"
        );
    }
}

/// The contrast: the member of the SAME name at an input outside those shapes states the value
/// that was submitted, so which half a clause states follows the member and not the constraint
/// class, the kind of shape or the word in the member's name.
#[tokio::test]
async fn the_same_member_name_at_another_input_states_its_value() {
    let emulator = Emulator::new();
    let malformed_stream = "stream/one";

    // (case, operation, body, the clause the refusal must carry)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // A page size, as `ListShardsInputLimit` declares it (@range 1..10000).
            "a shard listing's page size",
            "ListShards",
            json!({ "StreamName": "queue-surface-contrast", "MaxResults": 10_001 }),
            "Value '10001' at 'maxResults' failed to satisfy constraint: Member must have value \
             less than or equal to 10000"
                .to_string(),
        ),
        (
            // A stream ARN, the same member name the record-distribution update withholds.
            "a stream ARN at a read",
            "DescribeStream",
            json!({ "StreamARN": malformed_stream }),
            format!(
                r"Value '{malformed_stream}' at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\d{{12}}:stream/\S+"
            ),
        ),
        (
            // A tag map, the same member name the queue create withholds.
            "a tag map at a stream create",
            "CreateStream",
            json!({ "StreamName": "queue-surface-contrast", "Tags": {} }),
            "Value '{}' at 'tags' failed to satisfy constraint: Member must have length greater \
             than or equal to 1"
                .to_string(),
        ),
    ];

    for (case, operation, body, clause) in rows {
        let (code, message) = refusal(&emulator, case, operation, &body).await;
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code} with {message:?}"
        );
        assert_eq!(
            message,
            envelope(&clause),
            "case {case}: expected the clause {clause:?}, got {message:?}"
        );
    }
}

/// What a queue ARN the member's own `@length` admits earns, over every operation of the queue
/// control plane that addresses a queue by one: the member's published expression where the
/// identifier is no NAME of this service, the FORMAT sentence where the identifier is a name
/// this service could not be holding, and a lookup MISS where the ARN is well formed.
#[tokio::test]
async fn a_queue_arn_earns_the_answer_its_own_defect_calls_for() {
    let emulator = Emulator::new();
    let minted = "b739880c5e591e9212301a639c3c3629";

    /// What an identifier earns: the clause quoting the member's expression, the format
    /// sentence, or the not-found miss.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Earns {
        ExpressionClause,
        FormatRefusal,
        LookupMiss,
    }

    // (case, the ARN the request carries, what it earns). Every row satisfies the member's own
    // `@length` of 2048, so what decides each one is the identifier it carries.
    let rows: Vec<(&str, String, Earns)> = vec![
        (
            // The recorded case: a further path segment after the queue's identifier.
            "an extra path segment",
            format!("{}/extra", queue_arn(minted)),
            Earns::ExpressionClause,
        ),
        (
            // The other recorded case: a separator of another ARN segment.
            "a separator of another segment",
            format!("{}:extra", queue_arn(minted)),
            Earns::ExpressionClause,
        ),
        (
            "two further path segments",
            format!("{}/extra/more", queue_arn(minted)),
            Earns::ExpressionClause,
        ),
        (
            "a trailing separator",
            format!("{}/", queue_arn(minted)),
            Earns::ExpressionClause,
        ),
        (
            "an identifier carrying a character no name of this service does",
            queue_arn("a-queue%2Fextra"),
            Earns::ExpressionClause,
        ),
        (
            // The identifier's LENGTH is no part of that class: it is read by the operation,
            // which cannot be holding a queue under a name that long.
            "an identifier one past the length a name may be",
            queue_arn(&"q".repeat(MAX_QUEUE_NAME_LENGTH + 1)),
            Earns::FormatRefusal,
        ),
        (
            "an identifier padded well past that length",
            queue_arn(&"q".repeat(1024)),
            Earns::FormatRefusal,
        ),
        (
            // A resource of another kind is outside the member's published expression itself,
            // which names the queue resource, so the walk states that expression.
            "a resource that is not a queue's",
            stream_arn(REGION, "queue-arn-defects"),
            Earns::ExpressionClause,
        ),
        (
            // A well-formed queue ARN: the third answer, and the proof the two above are about
            // the identifier's FORM rather than about the queue's absence.
            "a well-formed identifier this account holds no queue under",
            queue_arn(minted),
            Earns::LookupMiss,
        ),
        (
            "a well-formed identifier at the length a name may be",
            queue_arn(&"q".repeat(MAX_QUEUE_NAME_LENGTH)),
            Earns::LookupMiss,
        ),
    ];

    // Each operation of the control plane that addresses a queue by its ARN, with the rest of a
    // request its own input shape requires.
    let operations: [(&str, Value); 3] = [
        ("DescribeQueue", json!({})),
        ("DeleteQueue", json!({})),
        (
            "UpdateQueue",
            json!({ "QueueAttributes": { "VisibilityTimeoutSeconds": 45 } }),
        ),
    ];

    for (row, arn, earns) in rows {
        for (operation, template) in &operations {
            let case = format!("{operation}/{row}");
            let mut body = template.clone();
            body["QueueARN"] = json!(arn);
            let (code, message) = refusal(&emulator, &case, operation, &body).await;
            let (expected_code, expected_message) = match earns {
                Earns::ExpressionClause => (
                    VALIDATION_EXCEPTION,
                    envelope(&format!(
                        "Value at 'queueARN' failed to satisfy constraint: Member must satisfy \
                         regular expression pattern: {QUEUE_ARN_EXPRESSION}"
                    )),
                ),
                Earns::FormatRefusal => {
                    (VALIDATION_EXCEPTION, QUEUE_ARN_FORMAT_INVALID.to_string())
                }
                Earns::LookupMiss => (
                    RESOURCE_NOT_FOUND_EXCEPTION,
                    format!(
                        "Queue {} under account {} not found.",
                        arn.rsplit_once('/').map_or(arn.as_str(), |(_, held)| held),
                        engine::EMULATOR_ACCOUNT_ID
                    ),
                ),
            };
            assert_eq!(
                code, expected_code,
                "case {case}: expected {expected_code}, got {code} with {message:?}"
            );
            assert_eq!(
                message, expected_message,
                "case {case}: expected {expected_message:?}, got {message:?}"
            );
        }
    }
}
