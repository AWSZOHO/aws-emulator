// SPDX-License-Identifier: CC0-1.0

//! An accepted asynchronous invocation RUNS without anybody asking about it.
//!
//! The asynchronous surface exists so that the work happens while the client is away: a
//! caller submits an invocation, and its result is an artifact under the caller's own Amazon
//! S3 location rather than a response body. So the transition out of the one non-terminal
//! status the modelled `AsyncInvokeStatus` carries — and the delivery that transition owes —
//! are due a fixed span after the submitting call whether or not anybody polls: a client
//! that submits an invocation and then only collects its output out of its own bucket, or
//! that leaves the collecting to another component entirely, still gets the output.
//!
//! What every assertion below reads is therefore Amazon S3's OWN `ListObjectsV2`, with no
//! `GetAsyncInvoke` or `ListAsyncInvokes` call before it: the artifact has to be there with
//! nothing having read the invocation. Only once it is does each case read the record back,
//! which is what a client collecting the output would do next.
//!
//! The rows span the invoked model, WHICH published `modelInput` members the payload carries,
//! and the shape of the configured location — the rule holds for an accepted invocation
//! whatever it was submitted with, not for the one payload that showed it.
//!
//! Amazon S3 is mounted beside this service on one engine, the way `core/router` assembles
//! them, so the bucket the output is read back out of is the bucket the caller created.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;

use crate::bedrock_runtime_inference::{encode_path, get, post_json};
use crate::inference_input_limits::{create_bucket, emulator_with_object_store, s3_call, submit};

/// How long a case waits for an artifact to appear before it gives up.
///
/// Nothing the test does sleeps for the transition: it looks again until the artifact is
/// there. The budget is far above the span the transition is due after, so a loaded or a
/// faster machine changes nothing about the outcome.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits between two looks. It bounds nothing any case asserts.
const LOOK_INTERVAL: Duration = Duration::from_millis(20);

/// One invocation: the model it names, the `modelInput` that model's own published request
/// schema takes, and the location it configures its output under.
struct Row {
    case: &'static str,
    /// The bucket this row's output goes into — its own, so a listing under the bucket root
    /// reports this invocation's objects and no other case's.
    bucket: &'static str,
    model_id: &'static str,
    model_input: Value,
    /// The configured `s3Uri`.
    s3_uri: String,
    /// The key prefix that `s3Uri` addresses, empty for a location addressing the bucket
    /// root.
    prefix: &'static str,
}

/// The rows, differing along the invoked model, along which published payload members the
/// request carries (and whether it carries them at all), and along the SHAPE of the
/// configured location.
///
/// Members and values from the request tables in the Amazon Bedrock User Guide: "Luma AI Ray
/// v2" (`prompt`, `aspect_ratio`, `loop`, `duration`, `resolution`) and "Amazon Nova Reel"
/// (`taskType`, `textToVideoParams.text`, `videoGenerationConfig.durationSeconds` / `fps` /
/// `dimension`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Luma generation into the bucket root",
            bucket: "unpolled-root",
            model_id: "luma.ray-v2:0",
            model_input: json!({
                "prompt": "Closeup of a cute old steampunk robot. Camera zoom in.",
                "aspect_ratio": "16:9",
                "loop": false,
                "duration": "5s",
                "resolution": "540p",
            }),
            s3_uri: "s3://unpolled-root/".to_string(),
            prefix: "",
        },
        Row {
            case: "a Nova Reel single shot under one prefix segment",
            bucket: "unpolled-prefixed",
            model_id: "amazon.nova-reel-v1:0",
            model_input: json!({
                "taskType": "TEXT_VIDEO",
                "textToVideoParams": {"text": "A kite over a lake at dawn."},
                "videoGenerationConfig": {
                    "durationSeconds": 6,
                    "fps": 24,
                    "dimension": "1280x720",
                },
            }),
            s3_uri: "s3://unpolled-prefixed/renders".to_string(),
            prefix: "renders",
        },
        Row {
            case: "a Luma generation carrying only its prompt, under a deep prefix",
            bucket: "unpolled-deep",
            model_id: "luma.ray-v2:0",
            model_input: json!({"prompt": "A lantern rising over a field."}),
            s3_uri: "s3://unpolled-deep/renders/2026/january/".to_string(),
            prefix: "renders/2026/january",
        },
    ]
}

/// RULE: an accepted asynchronous invocation carries out the work it was accepted for as the
/// clock makes it due, with no read of the invocation behind it — so its output is in the
/// caller's bucket for a client that never polled, and the record it then reads is the
/// terminal one.
#[tokio::test]
async fn an_accepted_invocation_delivers_its_output_with_nothing_reading_it() {
    let router = emulator_with_object_store();
    for row in rows() {
        let case = row.case;
        create_bucket(&router, row.bucket).await;
        let arn = submit(&router, case, row.model_id, &row.model_input, &row.s3_uri).await;
        let invocation_id = invocation_id_of(&arn);
        let segment = join(row.prefix, &invocation_id);

        // NOTHING has read the invocation at this point, and nothing does until the artifact
        // is there: what is waited for is Amazon S3's own listing of the location the
        // submission configured.
        let objects = delivered_objects(&router, case, row.bucket, row.prefix).await;
        assert!(
            objects.iter().any(|(key, size)| key.starts_with(&segment) && *size > 0),
            "case {case:?}: expected a non-empty object under {segment:?} with nothing having \
             read the invocation, got {objects:?}"
        );
        assert!(
            objects
                .iter()
                .all(|(key, _)| key.starts_with(&format!("{segment}/"))),
            "case {case:?}: every object the invocation wrote belongs under {segment:?}, got \
             {objects:?}"
        );

        // Only now the record, which is what a client collecting the output reads next: the
        // invocation is already terminal, because the transition was owed at the instant the
        // clock made it due rather than at the instant of this read.
        let record = record_of(&router, case, &arn).await;
        assert_eq!(
            record["status"].as_str(),
            Some("Completed"),
            "case {case:?}: expected the invocation to have completed, got {record}"
        );
        assert!(
            record["failureMessage"].is_null(),
            "case {case:?}: a completed invocation carries no failure message, got {record}"
        );
        let submit_time = record["submitTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: every record states when it was submitted, got {record}")
        });
        let end_time = record["endTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: a terminal invocation states when it ended, got {record}")
        });
        assert!(
            end_time >= submit_time,
            "case {case:?}: the invocation cannot end before it was submitted, got {record}"
        );
        assert_eq!(
            record["outputDataConfig"]["s3OutputDataConfig"]["s3Uri"].as_str(),
            Some(format!("s3://{}/{segment}", row.bucket).as_str()),
            "case {case:?}: expected the configured location extended by the minted \
             invocation id, got {record}"
        );
    }
}

/// RULE, over a COUNT rather than over one invocation: every accepted invocation runs, so
/// several submitted one after another all deliver with nothing having read any of them.
#[tokio::test]
async fn every_accepted_invocation_runs_not_only_the_one_that_is_read() {
    let router = emulator_with_object_store();
    const BUCKET: &str = "unpolled-many";
    create_bucket(&router, BUCKET).await;

    let case = "three invocations submitted one after another";
    let mut segments = Vec::new();
    for shot in 1..=3 {
        let arn = submit(
            &router,
            case,
            "luma.ray-v2:0",
            &json!({"prompt": format!("Shot {shot} of a harbour at night."), "duration": "5s"}),
            &format!("s3://{BUCKET}/batch"),
        )
        .await;
        segments.push(join("batch", &invocation_id_of(&arn)));
    }

    // One wait for all three: the listing is read again until each invocation's own segment
    // holds a non-empty object, with no `GetAsyncInvoke` or `ListAsyncInvokes` call at all.
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let objects = listed_objects(&router, case, BUCKET, "batch").await;
        let delivered = segments
            .iter()
            .filter(|segment| {
                objects
                    .iter()
                    .any(|(key, size)| key.starts_with(segment.as_str()) && *size > 0)
            })
            .count();
        if delivered == segments.len() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: only {delivered} of {} invocations delivered with nothing having \
             read them, listing {objects:?}",
            segments.len()
        );
        ::tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// One key under `prefix`: the prefix, then `segment` — the one separator rule the layout of
/// an invocation's output is cut with, so a location addressing the bucket root contributes
/// no segment of its own.
fn join(prefix: &str, segment: &str) -> String {
    if prefix.is_empty() {
        segment.to_string()
    } else {
        format!("{prefix}/{segment}")
    }
}

/// The invocation id inside an `invocationArn`: its last path segment, which is the segment
/// the invocation's output lives under.
fn invocation_id_of(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// Look at the listing under `prefix` until it holds a non-empty object, and report it.
async fn delivered_objects(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    prefix: &str,
) -> Vec<(String, u64)> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let objects = listed_objects(router, case, bucket, prefix).await;
        if objects.iter().any(|(_, size)| *size > 0) {
            return objects;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no object appeared under {prefix:?} of {bucket:?} with nothing \
             having read the invocation, last listing {objects:?}"
        );
        ::tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The keys Amazon S3 reports under `prefix`, with the size it reports for each, read
/// through its own `ListObjectsV2` — the call a client collecting the output makes.
async fn listed_objects(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    prefix: &str,
) -> Vec<(String, u64)> {
    let call = s3_call(
        router,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={prefix}"),
        &[],
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "case {case:?}: listing {prefix:?} must answer 200, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    let body = String::from_utf8_lossy(&call.body).to_string();
    // The listing is read off the document Amazon S3's own serializer writes, so the document
    // itself is checked before its entries are: a body of another shape would otherwise
    // scrape as "no objects" rather than naming what was answered.
    assert!(
        body.contains("<ListBucketResult"),
        "case {case:?}: listing {prefix:?} must answer a ListObjectsV2 result, got {body}"
    );
    body.split("<Contents>")
        .skip(1)
        .filter_map(|entry| {
            let key = entry.split("<Key>").nth(1)?.split("</Key>").next()?;
            let size = entry
                .split("<Size>")
                .nth(1)
                .and_then(|tail| tail.split("</Size>").next())
                .and_then(|size| size.trim().parse::<u64>().ok())
                .unwrap_or_default();
            Some((key.to_string(), size))
        })
        .collect()
}

/// The record `GetAsyncInvoke` answers for `arn`.
async fn record_of(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let call = get(router, &format!("/async-invoke/{}", encode_path(arn))).await;
    assert_eq!(
        call.status,
        200,
        "case {case:?}: expected 200 from GetAsyncInvoke, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    call.json()
}

/// A second submission of an invocation whose output location names no bucket this account
/// holds is refused before anything is minted, so the clock is never asked to run work that
/// could not be delivered — asserted here because it is the one path on which an accepted
/// invocation does NOT appear.
#[tokio::test]
async fn an_invocation_whose_destination_cannot_be_written_is_never_accepted() {
    let router = emulator_with_object_store();
    let call = post_json(
        &router,
        "/async-invoke",
        &json!({
            "modelId": "luma.ray-v2:0",
            "modelInput": {"prompt": "A lantern rising over a field."},
            "outputDataConfig": {"s3OutputDataConfig": {"s3Uri": "s3://unpolled-absent/renders"}},
        }),
    )
    .await;
    assert_eq!(
        call.status,
        400,
        "an invocation configured to write where this account cannot is refused, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    let answer = call.json();
    assert_eq!(
        answer["__type"].as_str().map(shape_name),
        Some("ValidationException"),
        "the refusal is the modelled ValidationException, got {answer}"
    );
    assert_eq!(
        answer["message"].as_str(),
        Some(state::async_invoke_output::UNWRITABLE_OUTPUT_LOCATION_MESSAGE),
        "the refusal states what the service answers an output location it cannot write, got \
         {answer}"
    );
}

/// The shape name an error's `__type` states, which the protocol may qualify with the service
/// namespace.
fn shape_name(qualified: &str) -> &str {
    qualified.rsplit('#').next().unwrap_or(qualified)
}
