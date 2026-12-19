// SPDX-License-Identifier: CC0-1.0

//! The BOUNDS a batch read of data quality results holds its `ResultIds` to, end to end over
//! the wire.
//!
//! THE RULE: a batch read of data quality results refuses a `ResultIds` outside the bounds its
//! member declares with the operation's OWN modelled input error —
//! `InvalidInputException`, HTTP 400, carrying the error class alone — and not with the
//! cross-service `ValidationException` the constraint boundary answers with, which neither
//! batch read models at all. What is malformed is the request's `ResultIds`, so such a request
//! resolves nothing: no result is reported and no id is reported as missing. A `ResultIds`
//! INSIDE those bounds is served, however many of the ids it lists this account holds a result
//! under.
//!
//! The bounds are the model's own: `ResultIds` is `@required` with `@length min 1 max 100` on
//! both reads (`smithy_query(query="operation",
//! operation="BatchGetDataQualityResult,BatchGetDataQualityResultV2",
//! model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")`),
//! and neither operation models `ValidationException`.
//!
//! The rows differ along what the rule generalises over: which of the two batch reads is
//! called, how many ids the batch carries (an empty list, one, the published maximum, one past
//! it, and far past it), and whether the ids it carries address results this account really
//! holds.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and every result
//! this suite reads back was put there by a publish through Glue's own
//! `PublishDataQualityResultV2`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The fewest ids a batch may carry, and the most: the `@length` its `ResultIds` member
/// declares, written out here rather than read from the crate's own constants so this suite
/// pins the bounds.
const FEWEST_IDS: usize = 1;
const MOST_IDS: usize = 100;

/// The two batch reads of data quality results: the one that reads a published result's own
/// projection, and the one that reads the account's single data quality result namespace.
const BATCH_READS: [&str; 2] = ["BatchGetDataQualityResultV2", "BatchGetDataQualityResult"];

/// Publish one result under `context` and answer the id it was minted.
async fn publish(router: &MultiServiceRouter, context: &str) -> String {
    let published = ok(
        router,
        "PublishDataQualityResultV2",
        &json!({
            "ClientToken": format!("bounds-{context}"),
            "Dimensions": { "cluster": "bounds-cluster" },
            "EvaluationContext": context,
            "Score": 1.0,
            "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
        }),
    )
    .await;
    published
        .get("ResultId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a publish must answer a ResultId, got {published}"))
        .to_string()
}

/// A batch of `count` ids: the published one repeated to fill it, so every element of the batch
/// addresses a result this account really holds and nothing but the COUNT can refuse it.
fn batch_of(count: usize, known: &str) -> Value {
    json!(vec![known.to_string(); count])
}

/// A `ResultIds` outside the bounds its member declares is refused with the operation's own
/// `InvalidInputException` carrying the class alone, and one inside them is served — on both
/// batch reads.
#[tokio::test]
async fn a_batch_read_holds_its_result_ids_to_the_bounds_its_member_declares() {
    let router = emulator();
    let known = publish(&router, "bounds-known").await;

    // (case, how many ids the batch carries, whether the batch is served)
    let cases: [(&str, usize, bool); 5] = [
        ("an empty batch, below the published minimum", 0, false),
        ("one id, the published minimum", FEWEST_IDS, true),
        ("the published maximum", MOST_IDS, true),
        ("one past the published maximum", MOST_IDS + 1, false),
        ("far past the published maximum", MOST_IDS * 3, false),
    ];

    for operation in BATCH_READS {
        for (case, count, served) in cases {
            let body = json!({ "ResultIds": batch_of(count, &known) });
            let (status, answered) = call(&router, operation, &body).await;
            if served {
                assert_eq!(
                    status, 200,
                    "case {case:?} on {operation}: a batch inside the bounds is served, got \
                     {status} with {answered}"
                );
                let results = answered["Results"].as_array().cloned().unwrap_or_default();
                assert_eq!(
                    results.len(),
                    count,
                    "case {case:?} on {operation}: one answer per requested id, got {answered}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: a batch outside the bounds is refused, got \
                 {status} with {answered}"
            );
            assert!(
                error_code(&answered).ends_with("InvalidInputException"),
                "case {case:?} on {operation}: expected the operation's own modelled error, \
                 got {} in {answered}",
                error_code(&answered)
            );
            assert_eq!(
                error_message(&answered),
                "<no Message>",
                "case {case:?} on {operation}: the refusal carries the class alone, got \
                 {answered}"
            );
            assert!(
                answered.get("Results").is_none() && answered.get("ResultsNotFound").is_none(),
                "case {case:?} on {operation}: a refused batch resolves nothing, got {answered}"
            );
        }
    }

    // The result that IS there is still readable after every refused batch: a refusal of the
    // request wrote nothing.
    let read = ok(
        &router,
        "GetDataQualityResultV2",
        &json!({ "ResultId": known }),
    )
    .await;
    assert_eq!(
        read.get("ResultId").and_then(Value::as_str),
        Some(known.as_str()),
        "the published result survives every refused batch, got {read}"
    );
}
