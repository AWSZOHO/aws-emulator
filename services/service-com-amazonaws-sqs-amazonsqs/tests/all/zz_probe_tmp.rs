// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN THE QUEUE A REQUEST ADDRESSES IS RESOLVED, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: **a request that addresses a queue this endpoint does not hold is
//! refused for that queue — `QueueDoesNotExist` at HTTP 400 with "The specified queue does not
//! exist." — before any value the request itself carries is judged, whichever operation it
//! named; the same request against a queue that IS there still draws the refusal its own value
//! earns.** A `QueueUrl` is the queue's whole address, so a request naming no queue of this
//! endpoint is about nothing there is to judge: a caller polling a queue that is gone has to be
//! told the queue is gone rather than told to fix a batch size it would then retry with.
//!
//! The table spans what the rule generalises over: the OPERATION (every kind that addresses a
//! queue by url — a read of its configuration, a write of it, a receive, a send, a visibility
//! change), the FAULT the request carries beside the missing queue (a parameter outside a
//! published range, an attribute name that does not exist, an attribute value the attribute does
//! not take, a receipt handle of no message), and whether the queue is ABSENT or there — so a
//! service that answered the queue refusal unconditionally would fail the table too.

use serde_json::{json, Value};

use super::support::{call, create_ok, emulator, error_code, expected_url, message_of};

/// The class and sentence a request naming no queue of this endpoint is refused with.
const QUEUE_DOES_NOT_EXIST: &str = "QueueDoesNotExist";
const NO_SUCH_QUEUE: &str = "The specified queue does not exist.";

/// Every operation that addresses a queue by url, with a request carrying a fault of its own
/// beside the address, and the refusal class that fault earns once the queue IS there.
fn addressed_requests(url: &str) -> Vec<(&'static str, Value, &'static str)> {
    vec![
        (
            "ReceiveMessage",
            json!({"QueueUrl": url, "MaxNumberOfMessages": 11}),
            "InvalidParameterValue",
        ),
        (
            "GetQueueAttributes",
            json!({"QueueUrl": url, "AttributeNames": ["Bogus"]}),
            "InvalidAttributeName",
        ),
        (
            "SetQueueAttributes",
            json!({"QueueUrl": url, "Attributes": {"Bogus": "x"}}),
            "InvalidAttributeName",
        ),
        (
            "SetQueueAttributes",
            json!({"QueueUrl": url, "Attributes": {"VisibilityTimeout": "43201"}}),
            "InvalidAttributeValue",
        ),
        (
            "ChangeMessageVisibility",
            json!({"QueueUrl": url, "ReceiptHandle": "not-a-handle", "VisibilityTimeout": 30}),
            "ReceiptHandleIsInvalid",
        ),
        (
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": "one", "DelaySeconds": 901}),
            "InvalidParameterValue",
        ),
    ]
}

/// A request naming no queue of this endpoint is refused for the queue, whatever else it got
/// wrong; the same requests against a queue that is there are refused for what they carry.
#[tokio::test]
async fn a_request_naming_no_queue_is_refused_for_the_queue_before_its_own_values() {
    let router = emulator();

    let absent = expected_url("never-created");
    for (operation, body, _) in addressed_requests(&absent) {
        let (status, parsed) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, QUEUE_DOES_NOT_EXIST, NO_SUCH_QUEUE.to_string()),
            "case {operation} on a queue that does not exist: expected the queue refusal, got \
             {status} with {parsed}"
        );
    }

    // The same requests against a queue that IS there: the precedence is over the request's own
    // values, and it is not a blanket answer.
    let url = create_ok(&router, "addressed", &json!({})).await;
    for (operation, body, expected) in addressed_requests(&url) {
        let (_, parsed) = call(&router, operation, &body).await;
        assert_eq!(
            error_code(&parsed),
            expected,
            "case {operation} on a queue that is there: expected the request's own refusal, got \
             {parsed}"
        );
    }
}
