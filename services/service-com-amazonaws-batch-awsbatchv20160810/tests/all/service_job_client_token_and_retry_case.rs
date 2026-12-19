// SPDX-License-Identifier: CC0-1.0

//! What a `SubmitServiceJob` request may carry on its idempotency token and on its retry
//! conditions, end to end over the wire.
//!
//! The rules under test:
//!
//! * **the token is read whatever its LENGTH.** `clientToken` targets `ClientRequestToken`,
//!   which carries `@length(min: 1, max: 64)`, but the token is the caller's own idempotency
//!   key and this plane holds it to no length: a submit carrying a longer one is accepted,
//!   the job it mints is keyed by that token, and the identical repeat under it is the SAME
//!   request. What the emulator STORES is still bounded by its own ceiling
//!   (`state::limits::MAX_CLIENT_TOKEN_BYTES`), far above the published maximum;
//! * **a token reused for a DIFFERENT request is refused** with the modelled
//!   `ClientException` (HTTP 400) carrying the fixed sentence this plane words that conflict
//!   with, which names no value of the call — not the token;
//! * **a retry condition's action is read in any case.** `EvaluateOnExit$action` — the job
//!   plane's spelling of the same structure — documents that "the values aren't case
//!   sensitive", so a submit naming its action in any case is accepted and the job reports it
//!   in the canonical case this API publishes.
//!
//! The rows vary what each rule generalises over: the length of the token (the published
//! maximum, one past it, and far past it), which member of the repeat differs, and the case
//! of each declared action.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::shared_types;
use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{error_code, error_message, Batch};
use crate::service_job_submission::{environment_and_queue, submitted};

/// The one error shape a client of this service branches on.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The longest token `ClientRequestToken` declares
/// (`smithy_query(query="shape", shape="ClientRequestToken")`: `@length(min: 1, max: 64)`).
const DECLARED_MAX_TOKEN_LEN: usize = 64;

/// A token of exactly `length` characters, which is what each row varies.
fn token(length: usize) -> String {
    "t".repeat(length)
}

/// A submit of `job_name` onto `queue`, carrying `extra` beside the required members.
fn submit_body(job_name: &str, queue: &str, extra: Value) -> Value {
    let mut body = json!({
        "jobName": job_name,
        "jobQueue": queue,
        "serviceJobType": "SAGEMAKER_TRAINING",
        "serviceRequestPayload": "{\"TrainingJobName\":\"sj-token\"}",
    });
    for (member, value) in extra.as_object().expect("an object") {
        body[member] = value.clone();
    }
    body
}

/// RULE: a token of any length is accepted, the job is keyed by it, and the identical repeat
/// under that token answers the SAME job rather than minting a second one.
#[tokio::test]
async fn a_client_token_of_any_length_keys_the_job_it_mints() {
    let batch = Batch::new();
    let (queue, _queue_arn) = environment_and_queue(&batch).await;

    for (case, length) in [
        ("the published maximum", DECLARED_MAX_TOKEN_LEN),
        ("one past the published maximum", DECLARED_MAX_TOKEN_LEN + 1),
        ("far past the published maximum", DECLARED_MAX_TOKEN_LEN * 4),
        (
            "the longest token this emulator stores",
            state::limits::MAX_CLIENT_TOKEN_BYTES,
        ),
    ] {
        let sent = token(length);
        let job_name = format!("sj-token-{length}");
        let body = submit_body(&job_name, &queue, json!({"clientToken": &sent}));
        let first = submitted(&batch, case, body.clone()).await;
        let job_id = first["jobId"].as_str().unwrap_or_default().to_string();
        assert!(
            !job_id.is_empty(),
            "case {case}: expected a minted job id, got {first}"
        );
        assert_eq!(
            first["jobName"],
            json!(&job_name),
            "case {case}: expected the submitted name echoed, got {first}"
        );

        // The identical repeat is the SAME request: it resolves to the job the token already
        // names and mints nothing.
        let repeat = submitted(&batch, case, body).await;
        assert_eq!(
            repeat["jobId"].as_str(),
            Some(job_id.as_str()),
            "case {case}: expected the token's own job, got {repeat}"
        );
        assert_eq!(
            repeat["jobArn"], first["jobArn"],
            "case {case}: expected the token's own job ARN, got {repeat}"
        );

        // And the job it keyed is real: the describe reads it back.
        let described = batch
            .ok("/v1/describeservicejob", json!({"jobId": &job_id}))
            .await;
        assert_eq!(
            described["jobName"],
            json!(&job_name),
            "case {case}: expected the stored job read back, got {described}"
        );
    }
}

/// RULE (what the emulator stores is bounded): a token past this service's own ceiling is
/// refused with the modelled `ClientException`, naming its size and the maximum, and mints
/// nothing — the model's published maximum is not what bounds this plane, but something does.
#[tokio::test]
async fn a_token_past_the_stored_ceiling_is_refused() {
    let batch = Batch::new();
    let (queue, _queue_arn) = environment_and_queue(&batch).await;
    let ceiling = state::limits::MAX_CLIENT_TOKEN_BYTES;

    for (case, length) in [
        ("one past the ceiling", ceiling + 1),
        ("far past the ceiling", ceiling * 8),
    ] {
        let sent = token(length);
        let (status, refused) = batch
            .call(
                "/v1/submitservicejob",
                submit_body("sj-token-ceiling", &queue, json!({"clientToken": &sent})),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message,
            format!("clientToken is {length} bytes: at most {ceiling} are stored"),
            "case {case}: expected the size and the ceiling named, got {message:?}"
        );
        assert!(
            !message.contains(&sent),
            "case {case}: the refusal states no token of the call, got a message of {} bytes",
            message.len()
        );
    }
}

/// RULE: the same token carrying a DIFFERENT request is refused with this plane's fixed
/// sentence, which names no value of the call, and mints nothing.
#[tokio::test]
async fn a_token_reused_for_another_request_is_refused_in_one_fixed_sentence() {
    let batch = Batch::new();
    let (queue, _queue_arn) = environment_and_queue(&batch).await;

    // The same token on every row, at a length past the published maximum as well as within
    // it, so the refusal is reached through both readings of the member.
    for (case, length, change) in [
        (
            "a different job name, under a token within the bound",
            DECLARED_MAX_TOKEN_LEN,
            json!({"jobName": "sj-token-other"}),
        ),
        (
            "a different payload, under a longer token",
            DECLARED_MAX_TOKEN_LEN + 1,
            json!({"serviceRequestPayload": "{\"TrainingJobName\":\"sj-token-other\"}"}),
        ),
        (
            "a different scheduling priority, under a longer token",
            DECLARED_MAX_TOKEN_LEN * 2,
            json!({"schedulingPriority": 7}),
        ),
    ] {
        let sent = token(length);
        let job_name = format!("sj-conflict-{length}");
        let first = submit_body(&job_name, &queue, json!({"clientToken": &sent}));
        submitted(&batch, case, first.clone()).await;

        let mut other = first;
        for (member, value) in change.as_object().expect("an object") {
            other[member] = value.clone();
        }
        let (status, refused) = batch.call("/v1/submitservicejob", other).await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message,
            state::SERVICE_JOB_TOKEN_CONFLICT,
            "case {case}: expected this plane's fixed sentence, got {message:?}"
        );
        assert!(
            !message.contains(&sent),
            "case {case}: the sentence states no value of the call, got {message:?}"
        );
    }
}

/// RULE: a retry condition's action is read in any case and the job reports it in the
/// canonical case this API publishes.
#[tokio::test]
async fn a_retry_conditions_action_is_read_in_any_case() {
    let batch = Batch::new();
    let (queue, _queue_arn) = environment_and_queue(&batch).await;

    for (index, declared) in shared_types::SERVICE_JOB_RETRY_ACTION_VALUES
        .iter()
        .enumerate()
    {
        // Every spelling of the declared action: the declared one, lower case, and one
        // capitalised.
        let mut capitalised = declared.to_lowercase();
        capitalised.replace_range(..1, &declared[..1].to_uppercase());
        for (position, spelled) in [
            (*declared).to_string(),
            declared.to_lowercase(),
            capitalised,
        ]
        .into_iter()
        .enumerate()
        {
            let case = format!("the action {spelled:?}");
            let job_name = format!("sj-action-{index}-{position}");
            let submitted_job = submitted(
                &batch,
                &case,
                submit_body(
                    &job_name,
                    &queue,
                    json!({
                        "retryStrategy": {
                            "attempts": 2,
                            "evaluateOnExit": [
                                {"action": &spelled, "onStatusReason": "AlgorithmError*"},
                            ],
                        },
                    }),
                ),
            )
            .await;
            let job_id = submitted_job["jobId"]
                .as_str()
                .unwrap_or_default()
                .to_string();

            let described = batch
                .ok("/v1/describeservicejob", json!({"jobId": &job_id}))
                .await;
            assert_eq!(
                described["retryStrategy"]["evaluateOnExit"],
                json!([{
                    "action": declared.to_lowercase(),
                    "onStatusReason": "AlgorithmError*",
                }]),
                "case {case}: expected the action reported in the canonical case, got \
                 {described}"
            );
        }
    }
}
