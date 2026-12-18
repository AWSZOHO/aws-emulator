// SPDX-License-Identifier: CC0-1.0

//! The QUEUE RECORD operations' own parameter bounds, end to end over the wire: how a request
//! outside one of them is refused.
//!
//! RULE: the operations that act on a queue's records — the five that carry a batch of `Entries`
//! and the two receives — declare no `ValidationException` in their own model
//! (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,…")`: each lists
//! `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`,
//! `ResourceNotFoundException` and `ThrottlingException`, the receives adding the KMS family), so
//! a request breaking one of their parameter bounds is refused HTTP 400 with the parameter error
//! they do declare, `InvalidArgumentException`, in AWS's sentence for that class of parameter:
//!
//! * a batch past the `Entries` member's `@length` maximum names the maximum and the number of
//!   entries the request sent, and a batch naming none says what it should have carried at least
//!   one of — never a clause quoting the entries;
//! * a receive parameter outside its `@range` names the value as submitted, the member as the API
//!   spells it and the interval the member admits;
//! * a `QueueARN` that is no well-formed queue ARN names the parameter and the part of the ARN
//!   grammar the value breaks.
//!
//! The operations of the queue CONTROL plane (`CreateQueue`, `DeleteQueue`, `DescribeQueue`,
//! `UpdateQueue`, `ListQueues`) declare `ValidationException` themselves and keep the shared
//! constraint envelope: they are the contrast rows below.
//!
//! The rows differ along what the rule generalises over: which operation carries the parameter,
//! how far past the bound the request is (one, two and many entries past the maximum), which
//! ranged member is outside its range, which end of the range it fell outside, and which part of
//! the ARN grammar a malformed identifier breaks.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses, codes
//! and messages asserted here are the ones a client sees. None of them needs a queue to exist:
//! every one is refused on the request itself, before any queue is resolved.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The parameter error every operation of this surface declares, and the one this surface answers
/// a broken parameter bound with.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The error code the queue CONTROL plane answers a broken constraint with, which its own model
/// declares and this surface's does not.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` maximum every batch member of this surface declares
/// (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords")`
/// -> `Entries` len 1..10).
const MAX_ENTRIES: usize = 10;

/// AWS's sentence for a batch naming no entry at all, which the whole surface shares.
pub(crate) const EMPTY_BATCH_MESSAGE: &str = "There should be at least one entry in the request.";

/// AWS's sentence for a batch naming more entries than one request may: the maximum, and how many
/// the request named.
fn entry_count_message(sent: usize) -> String {
    format!("Maximum number of entries per request are {MAX_ENTRIES}. You have sent {sent}.")
}

/// AWS's sentence for a parameter whose value its `@range` does not admit: the value as
/// submitted, the member as the API spells it, and the interval it admits.
fn range_message(parameter: &str, value: i64, min: i64, max: i64) -> String {
    format!(
        "Value {value} for parameter {parameter} is invalid. Reason: Must be between {min} and \
         {max}, if provided."
    )
}

/// AWS's sentence for a `QueueARN` refused on its form at the request BOUNDARY, where the member's
/// own `@length` or `@pattern` excludes the value: the parameter and the reason, with no value.
fn arn_form_message(reason: &str) -> String {
    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
}

/// A queue ARN in the form the model's own expression admits
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#QueueARN")`), so a request carrying
/// it breaks nothing but the bound its case is about.
fn queue_arn(name: &str) -> String {
    format!(
        "arn:aws:kinesis:{REGION}:{}:queue/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Every batch operation of the surface, with one entry of the shape its own entry list declares.
fn batch_operations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "AcknowledgeQueueRecords",
            json!({ "ReceiptHandle": "receipt-handle-1" }),
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            json!({ "ReceiptHandle": "receipt-handle-1" }),
        ),
        (
            "UpdateQueueRecordsVisibility",
            json!({ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "ReceiptHandle": "receipt-handle-1" }),
        ),
    ]
}

/// Both receive operations of the surface.
const RECEIVE_OPERATIONS: &[&str] = &["ReceiveQueueRecords", "ReceiveDeadLetterQueueRecords"];

/// A batch past the entry-count maximum is refused with the count sentence, over every batch
/// operation of the surface and every size past the bound.
#[tokio::test]
async fn a_batch_past_the_entry_count_is_refused_with_the_count_it_sent() {
    let emulator = Emulator::new();

    for (operation, entry) in batch_operations() {
        for sent in [MAX_ENTRIES + 1, MAX_ENTRIES + 2, 25] {
            let case = format!("{operation}/{sent}");
            let entries: Vec<Value> = (0..sent).map(|_| entry.clone()).collect();
            let (status, response) = emulator
                .call(
                    operation,
                    &json!({ "QueueARN": queue_arn("batch-bounds"), "Entries": entries }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = entry_count_message(sent);
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// A batch naming NO entry is refused with what it should have carried at least one of, over
/// every batch operation of the surface — the other end of the same bound.
#[tokio::test]
async fn an_empty_batch_is_refused_with_the_empty_batch_sentence() {
    let emulator = Emulator::new();

    for (operation, _) in batch_operations() {
        let (status, response) = emulator
            .call(
                operation,
                &json!({ "QueueARN": queue_arn("batch-bounds"), "Entries": [] }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {operation}: expected the parameter refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, INVALID_ARGUMENT_EXCEPTION,
            "case {operation}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
        );
        let message = error_message(&response);
        assert_eq!(
            message, EMPTY_BATCH_MESSAGE,
            "case {operation}: expected {EMPTY_BATCH_MESSAGE:?}, got {message:?}"
        );
    }
}

/// A batch AT the maximum breaks no bound of the surface, so no parameter refusal reaches the
/// caller whatever the operation then answers about the queue itself: the contrast with the row
/// above, on the same requests.
#[tokio::test]
async fn a_batch_at_the_entry_count_maximum_earns_no_parameter_refusal() {
    let emulator = Emulator::new();

    for (operation, entry) in batch_operations() {
        let entries: Vec<Value> = (0..MAX_ENTRIES).map(|_| entry.clone()).collect();
        let (_, response) = emulator
            .call(
                operation,
                &json!({ "QueueARN": queue_arn("batch-at-maximum"), "Entries": entries }),
            )
            .await;
        let message = error_message(&response);
        assert!(
            !message.contains("Maximum number of entries per request"),
            "case {operation}: expected no entry-count refusal at the maximum, got {message:?}"
        );
    }
}

/// A receive parameter outside its `@range` is refused with the value, the member as the API
/// spells it and the interval the member admits — over both receives, every ranged member, and
/// each end of every range.
///
/// The bounds are the model's (`smithy_query(query="operation",operation="ReceiveQueueRecords")`:
/// `Limit` range 1..10, `WaitTimeSeconds` range 1..20, `VisibilityTimeoutSeconds` range
/// 0..43200), and each published bound is served while the value one step outside it is refused.
#[tokio::test]
async fn a_receive_parameter_outside_its_range_is_refused_with_the_interval() {
    let emulator = Emulator::new();

    // Each row: the member as the API spells it, and the bounds its own `@range` declares.
    let members: &[(&str, i64, i64)] = &[
        ("Limit", 1, 10),
        ("WaitTimeSeconds", 1, 20),
        ("VisibilityTimeoutSeconds", 0, 43_200),
    ];
    for operation in RECEIVE_OPERATIONS {
        for (parameter, min, max) in members {
            for value in [min - 1, max + 1] {
                let case = format!("{operation}/{parameter}={value}");
                let mut body = json!({ "QueueARN": queue_arn("receive-bounds") });
                body[*parameter] = json!(value);
                let (status, response) = emulator.call(operation, &body).await;
                assert_eq!(
                    status, 400,
                    "case {case}: expected the parameter refusal, got {status} with body \
                     {response}"
                );
                let code = error_code(&response);
                assert_eq!(
                    code, INVALID_ARGUMENT_EXCEPTION,
                    "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in \
                     {response}"
                );
                let expected = range_message(parameter, value, *min, *max);
                let message = error_message(&response);
                assert_eq!(
                    message, expected,
                    "case {case}: expected {expected:?}, got {message:?}"
                );
            }
        }
    }
}

/// A `QueueARN` the member's own expression or length will not admit is refused with the part of
/// the queue ARN grammar it breaks, over both receives and every batch operation.
///
/// The rows differ along which part of the grammar is broken: the fixed segments every ARN
/// carries, the account id, and the queue name — each case a value the member's modelled
/// `@pattern` (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`) or its `@length` of 1..2048 excludes, so
/// every one is refused at the request boundary.
#[tokio::test]
async fn a_malformed_queue_arn_is_refused_with_the_part_of_the_grammar_it_breaks() {
    let emulator = Emulator::new();

    // Each row: the case, the ARN, and the reason clause AWS states for it.
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a value that is no ARN at all",
            "not-an-arn".to_string(),
            "invalid ARN.",
        ),
        (
            "another service's ARN",
            format!(
                "arn:aws:firehose:{REGION}:{}:queue/q",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "invalid ARN.",
        ),
        (
            "a resource that is not a queue",
            format!(
                "arn:aws:kinesis:{REGION}:{}:stream/s",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "invalid ARN.",
        ),
        (
            "an account id of thirteen digits",
            format!("arn:aws:kinesis:{REGION}:0000000000000:queue/q"),
            "account ID must be 12 digits.",
        ),
        (
            "an account id that is not digits",
            format!("arn:aws:kinesis:{REGION}:00000000000x:queue/q"),
            "account ID must be 12 digits.",
        ),
        (
            "a queue name carrying a separator",
            format!(
                "arn:aws:kinesis:{REGION}:{}:queue/a queue",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "queue name contains invalid characters.",
        ),
        (
            "a queue name padded past the member's own length",
            queue_arn(&"q".repeat(2048)),
            "queue name contains invalid characters.",
        ),
    ];
    for (case, arn, reason) in cases {
        for operation in RECEIVE_OPERATIONS {
            let case = format!("{operation}/{case}");
            let (status, response) = emulator.call(operation, &json!({ "QueueARN": arn })).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = arn_form_message(reason);
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
        for (operation, entry) in batch_operations() {
            let case = format!("{operation}/{case}");
            let (status, response) = emulator
                .call(
                    operation,
                    &json!({ "QueueARN": arn, "Entries": [entry.clone()] }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
        }
    }
}

/// The contrast: the queue CONTROL plane declares `ValidationException` itself, so a broken
/// constraint there keeps the shared constraint envelope rather than this surface's parameter
/// error — the rule follows the operation's own model, not the word "queue".
#[tokio::test]
async fn the_queue_control_plane_keeps_the_constraint_envelope() {
    let emulator = Emulator::new();

    // Each row: the case, the operation, and a request breaking one of its own constraints —
    // `ListQueues`'s `MaxResults` (`@range 1..10000`) and `DescribeQueue`'s `QueueARN`.
    let cases: &[(&str, &str, Value)] = &[
        (
            "a page size past its range",
            "ListQueues",
            json!({ "MaxResults": 10_001 }),
        ),
        (
            "a queue ARN outside its expression",
            "DescribeQueue",
            json!({ "QueueARN": "not-an-arn" }),
        ),
    ];
    for (case, operation, body) in cases {
        let (status, response) = emulator.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected the constraint refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code:?} in {response}"
        );
    }
}
