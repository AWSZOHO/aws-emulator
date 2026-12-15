// SPDX-License-Identifier: CC0-1.0

//! How a `SendMessageBatch` result entry words the refusal of a `DelaySeconds` outside the
//! range its member publishes, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! The rule: `SendMessageBatchRequestEntry$DelaySeconds` is "the length of time, in
//! seconds, for which a specific message is delayed. Valid values: 0 to 900", and a value
//! outside that range is refused — in the result entry as in a single send — with the whole
//! sentence `Value <value> for parameter DelaySeconds is invalid. Reason: DelaySeconds must
//! be >= 0 and <= 900.`, so the explanation names the member of the entry that was refused
//! and the value it carried. A batch whose EVERY entry is refused still answers 200 with
//! `Successful` omitted and one `BatchResultErrorEntry` per entry under its own `Id`.
//!
//! The rows span what the rule generalises over: which END of the range the value falls
//! outside, how far past it, and the value at each published bound (which is taken).

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::support::{
    attribute_count, call, create_ok, emulator, message_counts, message_of, ok, receive_until,
};

/// The bounds the member publishes: "Valid values: 0 to 900", from
/// `smithy_query(query="doc", shape="SendMessageBatchRequestEntry", member="DelaySeconds")`.
const MINIMUM_DELAY: i64 = 0;
const MAXIMUM_DELAY: i64 = 900;

/// How a refusal states that `value`, supplied for `DelaySeconds`, lies outside that range.
/// Written out here rather than imported so a wrong template in the service cannot make a
/// row pass.
fn refusal_for(value: i64) -> String {
    format!(
        "Value {value} for parameter DelaySeconds is invalid. Reason: DelaySeconds must be \
         >= {MINIMUM_DELAY} and <= {MAXIMUM_DELAY}."
    )
}

/// The `(Id, Code, SenderFault, Message)` of every `Failed` entry of a batch answer.
fn failures(answer: &Value) -> Vec<(String, String, bool, String)> {
    answer["Failed"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["Id"].as_str().unwrap_or_default().to_string(),
                entry["Code"].as_str().unwrap_or_default().to_string(),
                entry["SenderFault"].as_bool().unwrap_or_default(),
                entry["Message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every value outside the published range, each as its own entry of ONE batch: each is
/// reported under its own `Id` with the sentence naming the parameter and that entry's
/// value, and nothing is enqueued.
#[tokio::test]
async fn an_out_of_range_delay_is_reported_with_the_parameter_and_the_value() {
    let router = emulator();
    let url = create_ok(&router, "batch-delay-wording", &json!({})).await;

    // One past each published bound, and far past the top of the range.
    let refused: Vec<i64> = vec![MAXIMUM_DELAY + 1, MINIMUM_DELAY - 1, 86_400];
    let entries: Vec<Value> = refused
        .iter()
        .map(|delay| {
            json!({
                "Id": format!("delay-{delay}"),
                "MessageBody": "refused-delayed",
                "DelaySeconds": delay,
            })
        })
        .collect();

    let answer = ok(
        &router,
        "SendMessageBatch",
        json!({ "QueueUrl": &url, "Entries": entries }),
    )
    .await;

    assert!(
        answer.get("Successful").is_none()
            || answer["Successful"]
                .as_array()
                .is_none_or(|taken| taken.is_empty()),
        "case every entry refused: no entry may be reported as taken, got {answer}"
    );
    let expected: Vec<(String, String, bool, String)> = refused
        .iter()
        .map(|delay| {
            (
                format!("delay-{delay}"),
                "InvalidParameterValue".to_string(),
                true,
                refusal_for(*delay),
            )
        })
        .collect();
    assert_eq!(
        failures(&answer),
        expected,
        "case every entry refused: each entry must carry AWS's whole sentence, got {answer}"
    );

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case every entry refused: nothing may be enqueued, got {held}"
    );
}

/// The refusal a single send answers the SAME value with is the same sentence, so a caller
/// reading either form is told the same thing.
#[tokio::test]
async fn a_single_send_answers_the_same_sentence_as_the_entry() {
    let router = emulator();
    let url = create_ok(&router, "single-delay-wording", &json!({})).await;

    for delay in [MAXIMUM_DELAY + 1, MINIMUM_DELAY - 1] {
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({ "QueueUrl": &url, "MessageBody": "payload", "DelaySeconds": delay }),
        )
        .await;
        assert_eq!(
            (status, message_of(&answer)),
            (400, refusal_for(delay)),
            "case the single send of {delay}: expected AWS's sentence, got {status} with \
             {answer}"
        );
    }
}

/// The values AT the published bounds are taken, and a message delayed by the maximum is
/// held back rather than made visible: the range refusal above bounds the member, it does
/// not refuse the member.
#[tokio::test]
async fn the_published_bounds_are_taken_and_a_delayed_entry_is_held_back() {
    let router = emulator();
    let url = create_ok(&router, "batch-delay-bounds", &json!({})).await;

    let answer = ok(
        &router,
        "SendMessageBatch",
        json!({
            "QueueUrl": &url,
            "Entries": [
                { "Id": "immediate", "MessageBody": "visible", "DelaySeconds": MINIMUM_DELAY },
                { "Id": "latest", "MessageBody": "delayed", "DelaySeconds": MAXIMUM_DELAY },
            ],
        }),
    )
    .await;
    assert!(
        failures(&answer).is_empty(),
        "case the published bounds: both entries must be taken, got {answer}"
    );

    let delivered = receive_until(&router, &url, 1, Instant::now() + Duration::from_secs(30)).await;
    assert_eq!(
        delivered
            .iter()
            .map(|(_, body)| body.clone())
            .collect::<Vec<String>>(),
        vec!["visible".to_string()],
        "case the published bounds: only the undelayed entry may be handed over, got \
         {delivered:?}"
    );
    let (_, delayed, _) = message_counts(&router, &url).await;
    assert_eq!(
        delayed, 1,
        "case the published bounds: the entry delayed by the maximum must still be held \
         back, got {delayed}"
    );
}
