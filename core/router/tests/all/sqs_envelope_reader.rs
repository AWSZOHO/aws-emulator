// SPDX-License-Identifier: CC0-1.0

//! The ONE reader of a queue the suites of this target drain, shared by every suite that
//! watches a delivery land on an Amazon SQS queue.
//!
//! What it is for: the suites that assert a delivery each took the same page off the queue the
//! same way — `ReceiveMessage` for up to a full batch, `DeleteMessage` for each envelope taken,
//! and the envelope read out of the message's `Body` — and each carried its own copy of that
//! walk. One integration-test target links every service crate of this workspace at once and
//! inlines nothing, so each copy of a two-call async walk is compiled code of its own in the
//! binary the merge gate has to link. The walk lives here once instead, and a suite that drains
//! a queue calls it.
//!
//! It takes the queue's own URL and reads the Region out of it, so a suite in any Region drains
//! through the same reader: a queue URL is
//! `https://sqs.<region>.amazonaws.com/<account>/<name>`, and the Region is what the request's
//! credential scope and host have to name for the router to reach that queue's service.
//!
//! The request is signed the way every suite of this target signs one: a SigV4 `Authorization`
//! whose credential scope names the service, which is what ROUTES the request. The signature
//! itself is never checked, because these suites' routers run with request authentication off.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Every envelope now waiting on the queue at `url`, taken off it.
///
/// One `ReceiveMessage` for up to a whole batch, each message it answers deleted so a later
/// reading of the same queue reports what arrived AFTER this one, and each envelope read out of
/// the message `Body` as the JSON document a publisher put there (`Value::Null` for a body that
/// is no JSON document at all, so a malformed delivery is reported rather than panicked on).
pub(crate) async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        url,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::new();
    for message in messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                case,
                url,
                "DeleteMessage",
                &json!({"QueueUrl": url, "ReceiptHandle": handle}),
            )
            .await;
        }
        let raw = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(raw).unwrap_or(Value::Null));
    }
    envelopes
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) against the Region the queue at
/// `url` lives in, which must answer 200.
async fn sqs(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let region = region_of(url);
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/sqs/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|fault| {
            panic!(
                "case {case:?}: sqs {operation} on {url} answered a body that is no JSON \
                 document: {fault}"
            )
        })
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from sqs {operation} on {url}, got {status} with \
         {parsed}"
    );
    parsed
}

/// The Region the queue at `url` lives in, read off the URL's own host — the Region a request
/// about that queue has to be addressed in.
///
/// A value that is no queue URL names no Region, and a request addressed in a Region a suite
/// never used would be answered for a queue that does not exist — an absence a row could then
/// assert for the wrong reason — so the harness states the value at fault instead of guessing,
/// the way it states a call that did not answer 200.
fn region_of(url: &str) -> &str {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split('/')
        .next()
        .and_then(|host| host.strip_prefix("sqs."))
        .and_then(|rest| rest.strip_suffix(".amazonaws.com"))
        .unwrap_or_else(|| {
            panic!("{url:?} is no queue URL of the form https://sqs.<region>.amazonaws.com/…")
        })
}
