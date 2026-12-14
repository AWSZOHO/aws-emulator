// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the AgentCore recommendation surface — `StartRecommendation` and
//! `GetRecommendation`.
//!
//! The rules under test:
//!
//! * a started recommendation is a RESOURCE of this service, so every member of the
//!   starting request reads back through `GetRecommendation` — whatever shape of
//!   optimization was asked for — under an id and an ARN this emulator minted for it;
//! * `createdAt` and `updatedAt` carry `@timestampFormat("date-time")`, so both are RFC 3339
//!   date-time STRINGS on this service's restJson1 wire, never the epoch number the protocol
//!   defaults to;
//! * `RecommendationStatus` is read off the CLOCK: `PENDING` until the job starts running,
//!   `IN_PROGRESS` while it is and `COMPLETED` once it has run to its end, so reading the job
//!   advances nothing and `updatedAt` names the instant of the transition that was last due;
//! * no recommendation is reported for a job: an optimized system prompt or tool description
//!   is a generative model's output and no model runs in this emulator, so
//!   `recommendationResult` is the output of the RUN, so a job reports one once the clock has
//!   carried it to its end and none before that;
//! * `clientToken` is an `@idempotencyToken`, which identifies one REQUEST: a token
//!   replayed beside the same payload answers with the job it already started, the same
//!   token beside a DIFFERENT payload is refused 409 `ConflictException` rather than
//!   starting a second job, and two starts carrying different tokens are two jobs even under
//!   one `name`;
//! * `DeleteRecommendation` takes the job out of this plane: it answers 202 with the
//!   `DELETING` status of the deletion it accepted, every later read of that id is the 404,
//!   and the `clientToken` that started it no longer answers with it;
//! * a `recommendationId` no job is held for is refused 404 `ResourceNotFoundException`
//!   naming the recommendation that did not resolve.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the routes, status codes, `restJson1` bodies and modelled error codes are
//! exercised and not just the handler functions.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// A `clientToken` of the modelled length (33..256) and pattern.
const CLIENT_TOKEN: &str = "recommendationclienttoken00000001";
/// A second `clientToken`, so a case can tell a replay from a fresh call.
const OTHER_CLIENT_TOKEN: &str = "recommendationclienttoken00000002";

/// A KMS key, in the form `KmsKeyArn` publishes as its pattern (source: smithy_query
/// query="operation" operation="StartRecommendation").
const KMS_KEY_ARN: &str =
    "arn:aws:kms:us-east-1:123456789012:key/0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d";

/// A configuration bundle, in the form `ConfigurationBundleArn` publishes as its pattern
/// (source: smithy_query query="shape" shape="SystemPromptConfigurationBundle").
const CONFIGURATION_BUNDLE_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:123456789012:configuration-bundle/prompts-0a1b2c3d4e";

/// A completed batch evaluation used as a trace source, in the form this service spells one.
const BATCH_EVALUATION_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:123456789012:batch-evaluate/traces-0a1b2c3d4e";

/// A built-in evaluator, in the second alternative `EvaluatorArn` publishes as its pattern
/// (source: smithy_query query="shape" shape="RecommendationEvaluatorReference").
const EVALUATOR_ARN: &str = "arn:aws:bedrock-agentcore:::evaluator/Builtin.Correctness";

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can age a stored job's clock without sleeping.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `StartRecommendation`: `POST /recommendations`.
async fn start_recommendation(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    send(router, "POST", "/recommendations", Some(body)).await
}

/// `GetRecommendation`: `GET /recommendations/{recommendationId}`. The `@httpLabel` needs no
/// escaping — `RecommendationId` admits only letters, digits, `-` and `_`.
async fn get_recommendation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(router, "GET", &format!("/recommendations/{id}"), None).await
}

/// `DeleteRecommendation`: `DELETE /recommendations/{recommendationId}`.
async fn delete_recommendation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(router, "DELETE", &format!("/recommendations/{id}"), None).await
}

/// One member of a JSON object, or `Value::Null` when it is absent.
fn member<'a>(body: &'a Value, name: &str) -> &'a Value {
    body.get(name).unwrap_or(&Value::Null)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    member(body, name).as_str().unwrap_or("")
}

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// `RecommendationId`'s modelled pattern, `^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$`, checked
/// without a regex dependency: the discriminator is the last ten characters after the final
/// `-`, uppercase alphanumerics only, and everything before it is an identifier the pattern
/// admits.
fn is_modelled_recommendation_id(id: &str) -> bool {
    let Some((prefix, suffix)) = id.rsplit_once('-') else {
        return false;
    };
    suffix.len() == 10
        && suffix
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        && (1..=48).contains(&prefix.len())
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A recommendation ARN as `RecommendationArn`'s pattern spells one: the partition, this
/// service's namespace, the region the request was signed for, the twelve-digit account and
/// the `recommendation/<recommendationId>` resource segment.
fn is_recommendation_arn(arn: &str, id: &str) -> bool {
    let segments: Vec<&str> = arn.splitn(6, ':').collect();
    segments.len() == 6
        && segments[0] == "arn"
        && segments[1].starts_with("aws")
        && segments[2] == "bedrock-agentcore"
        && segments[3] == "us-east-1"
        && segments[4].len() == 12
        && segments[4].bytes().all(|b| b.is_ascii_digit())
        && segments[5] == format!("recommendation/{id}")
}

/// A reported timestamp as the instant it names, insisting on the modelled `date-time`
/// STRING: an epoch number is not a value a client of this API can read.
fn instant_of(case: &str, label: &str, body: &Value) -> f64 {
    let value = member(body, label);
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {label} as an RFC 3339 date-time string, got {value:?}")
    });
    DateTime::from_str(rendered, Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {label} to parse as a date-time, got {rendered:?} ({error})")
        })
        .as_secs_f64()
}

/// Move a stored job's lifecycle clock `by` further into the past — the instant it was
/// started — so a case can reach the far side of a lifecycle span without sleeping for it.
/// This is the test reaching into the store the handlers share, not an emulator behaviour.
fn age_recommendation(engine: &engine::InMemoryEngine, id: &str, by: Duration) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .recommendations
        .get_mut(id)
        .expect("the recommendation that was just started");
    job.created_at -= by;
}

/// How many recommendation jobs this emulator holds — the check that a replayed start wrote
/// nothing new.
fn recommendation_count(engine: &engine::InMemoryEngine) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store.recommendations.len()
}

/// Agent traces given inline, as `AgentTracesConfig`'s `sessionSpans` member carries them:
/// OpenTelemetry spans, which the model types as documents.
fn session_spans(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "name": format!("agent.turn.{index}"),
                    "traceId": format!("{index:032x}"),
                    "attributes": {"gen_ai.system": "bedrock-agentcore"},
                })
            })
            .collect(),
    )
}

/// The smallest `StartRecommendation` request the model admits for a system-prompt
/// optimization: every `@required` member and nothing else.
fn minimal_system_prompt_request(name: &str) -> Value {
    json!({
        "name": name,
        "type": "SYSTEM_PROMPT_RECOMMENDATION",
        "recommendationConfig": {"systemPromptRecommendationConfig": {
            "systemPrompt": {"text": "You are a careful checkout assistant."},
            "agentTraces": {"sessionSpans": session_spans(1)},
        }},
    })
}

/// The round-trip table: a row per shape of recommendation a caller can ask for. Rows differ
/// along the `RecommendationType` and the member of `RecommendationConfig` that goes with it,
/// the member of `SystemPromptConfig` / `ToolDescriptionSource` the thing to optimize is
/// given as, the member of `AgentTracesConfig` the traces come from and how many spans it
/// carries, whether an evaluation configuration was asked for, the name's length
/// (`RecommendationName` is `^[a-zA-Z][a-zA-Z0-9_-]{0,47}$`, so one character and 48 are its
/// bounds), the description (absent, one character and the 4096 `RecommendationDescription`
/// admits), and whether tags and a KMS key were supplied.
fn round_trip_cases() -> Vec<(&'static str, Value)> {
    let longest_name = format!("r{}", "o".repeat(47));
    let longest_description = "d".repeat(4096);
    vec![
        (
            "system-prompt-required-members-only",
            minimal_system_prompt_request("checkout_flow"),
        ),
        (
            "system-prompt-from-a-bundle-evaluated-and-fully-filled-in",
            json!({
                "name": longest_name,
                "description": longest_description,
                "type": "SYSTEM_PROMPT_RECOMMENDATION",
                "recommendationConfig": {"systemPromptRecommendationConfig": {
                    "systemPrompt": {"configurationBundle": {
                        "bundleArn": CONFIGURATION_BUNDLE_ARN,
                        "versionId": "1",
                        "systemPromptJsonPath": "$.agent.systemPrompt",
                    }},
                    "agentTraces": {"batchEvaluation": {"batchEvaluationArn": BATCH_EVALUATION_ARN}},
                    "evaluationConfig": {"evaluators": [{"evaluatorArn": EVALUATOR_ARN}]},
                }},
                "kmsKeyArn": KMS_KEY_ARN,
                "tags": {"team": "checkout", "env": "test"},
            }),
        ),
        (
            "tool-descriptions-inline-shortest-name-and-description",
            json!({
                "name": "r",
                "description": "d",
                "type": "TOOL_DESCRIPTION_RECOMMENDATION",
                "recommendationConfig": {"toolDescriptionRecommendationConfig": {
                    "toolDescription": {"toolDescriptionText": {"tools": [
                        {"toolName": "place_order", "toolDescription": {"text": "Places an order."}},
                        {"toolName": "cancel_order", "toolDescription": {"text": "Cancels an order."}},
                    ]}},
                    "agentTraces": {"sessionSpans": session_spans(3)},
                }},
                "tags": {},
            }),
        ),
        (
            "tool-descriptions-from-a-bundle-over-batch-evaluation-traces",
            json!({
                "name": "tool-descriptions_v2",
                "type": "TOOL_DESCRIPTION_RECOMMENDATION",
                "recommendationConfig": {"toolDescriptionRecommendationConfig": {
                    "toolDescription": {"configurationBundle": {
                        "bundleArn": CONFIGURATION_BUNDLE_ARN,
                        "versionId": "7",
                        "tools": [{"toolName": "place_order", "toolDescriptionJsonPath": "$.tools[0].description"}],
                    }},
                    "agentTraces": {"batchEvaluation": {"batchEvaluationArn": BATCH_EVALUATION_ARN}},
                }},
            }),
        ),
    ]
}

/// Every member of a start reads back through `GetRecommendation`, under an id and an ARN
/// this emulator minted, with both timestamps in the modelled `date-time` form.
#[tokio::test]
async fn a_started_recommendation_reads_back_as_it_was_started() {
    let (router, _engine) = emulator();
    let mut minted: BTreeSet<String> = BTreeSet::new();

    for (case, request) in round_trip_cases() {
        let (status, started) = start_recommendation(&router, request.clone()).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from StartRecommendation, got {status} with {started:?}"
        );

        let requested_name = request["name"].as_str().unwrap_or_default();
        let id = text(&started, "recommendationId").to_string();
        assert!(
            is_modelled_recommendation_id(&id),
            "case {case:?}: expected a modelled recommendationId, got {id:?}"
        );
        assert!(
            id.starts_with(&format!("{requested_name}-")),
            "case {case:?}: expected the id to be minted from the name {requested_name:?}, got {id:?}"
        );
        assert!(
            minted.insert(id.clone()),
            "case {case:?}: expected a recommendationId no earlier start minted, got {id:?}"
        );
        let arn = text(&started, "recommendationArn").to_string();
        assert!(
            is_recommendation_arn(&arn, &id),
            "case {case:?}: expected an ARN addressing {id:?} in the signed region, got {arn:?}"
        );
        assert_eq!(
            text(&started, "name"),
            requested_name,
            "case {case:?}: expected the name the request asked for, got {started:?}"
        );
        assert_eq!(
            text(&started, "status"),
            "PENDING",
            "case {case:?}: expected a just-started job to be PENDING, got {started:?}"
        );
        // The two timestamps are `date-time` members, so each is an RFC 3339 string; a job
        // that has not transitioned yet last changed when it was started.
        let created_at = instant_of(case, "createdAt", &started);
        let updated_at = instant_of(case, "updatedAt", &started);
        assert!(
            (updated_at - created_at).abs() < f64::EPSILON,
            "case {case:?}: expected updatedAt to be the start instant {created_at} while the job is PENDING, got {updated_at}"
        );
        // Every member the start echoes is the one the request asked for.
        for name in ["description", "type", "recommendationConfig"] {
            assert_eq!(
                member(&started, name),
                request.get(name).unwrap_or(&Value::Null),
                "case {case:?}: expected StartRecommendation to echo {name} as the request asked for it, got {started:?}"
            );
        }

        // The read reports the record that was just stored.
        let (status, read) = get_recommendation(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetRecommendation, got {status} with {read:?}"
        );
        assert_eq!(
            text(&read, "recommendationId"),
            id,
            "case {case:?}: expected the id the start minted, got {read:?}"
        );
        assert_eq!(
            text(&read, "recommendationArn"),
            arn,
            "case {case:?}: expected the ARN the start minted, got {read:?}"
        );
        assert_eq!(
            member(&read, "createdAt"),
            member(&started, "createdAt"),
            "case {case:?}: expected the createdAt the start reported, got {read:?}"
        );
        assert_eq!(
            text(&read, "status"),
            "PENDING",
            "case {case:?}: expected the read to report the job as PENDING, got {read:?}"
        );
        for name in [
            "name",
            "description",
            "type",
            "recommendationConfig",
            "kmsKeyArn",
        ] {
            assert_eq!(
                member(&read, name),
                request.get(name).unwrap_or(&Value::Null),
                "case {case:?}: expected GetRecommendation to report {name} as the request asked for it, got {read:?}"
            );
        }
        // A job that has not run to its end has produced nothing yet.
        assert_eq!(
            member(&read, "recommendationResult"),
            &Value::Null,
            "case {case:?}: expected no recommendationResult for a job that has not run yet, got {read:?}"
        );
    }
}

/// `RecommendationStatus` is read off the clock, and reading a job advances nothing: a row
/// per point of the lifecycle, each asserted on two consecutive reads.
#[tokio::test]
async fn a_recommendation_s_status_follows_the_clock() {
    // How far past the start instant each row reads the job, what the lifecycle says it is
    // then, and how long after the start the transition it last made was due: the span is
    // 3 s per step, so the bounds of each step and one point past the last are all
    // exercised.
    let cases: [(&str, u64, &str, u64); 6] = [
        ("just started", 0, "PENDING", 0),
        ("one second in, still pending", 1, "PENDING", 0),
        ("at the first span, running", 3, "IN_PROGRESS", 3),
        ("inside the run", 5, "IN_PROGRESS", 3),
        ("at the second span, finished", 6, "COMPLETED", 6),
        ("long past the run", 600, "COMPLETED", 6),
    ];

    for (case, aged_seconds, expected_status, expected_update_offset) in cases {
        let (router, engine) = emulator();
        let (status, started) =
            start_recommendation(&router, minimal_system_prompt_request("clock_probe")).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from StartRecommendation, got {status} with {started:?}"
        );
        let id = text(&started, "recommendationId").to_string();
        let created_at = instant_of(case, "createdAt", &started);

        age_recommendation(&engine, &id, Duration::from_secs(aged_seconds));

        for read_number in 1..=2 {
            let (status, read) = get_recommendation(&router, &id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from read {read_number}, got {status} with {read:?}"
            );
            assert_eq!(
                text(&read, "status"),
                expected_status,
                "case {case:?}: expected status {expected_status} on read {read_number} at {aged_seconds}s past the start, got {read:?}"
            );
            // `createdAt` is the instant the job was started, whatever the clock has since
            // made due; the aged record's start instant is the reported one.
            let reported_created = instant_of(case, "createdAt", &read);
            let expected_created = created_at - aged_seconds as f64;
            assert!(
                (reported_created - expected_created).abs() < 1.0,
                "case {case:?}: expected createdAt near {expected_created} on read {read_number}, got {reported_created}"
            );
            let reported_updated = instant_of(case, "updatedAt", &read);
            let expected_updated = expected_created + expected_update_offset as f64;
            assert!(
                (reported_updated - expected_updated).abs() < 1.0,
                "case {case:?}: expected updatedAt near {expected_updated} (the last transition the clock made due) on read {read_number}, got {reported_updated}"
            );
            // The result is the OUTPUT of the run, so it appears exactly once the clock has
            // carried the job to its end and not before (what it carries is the
            // `recommendation_results` suite's own case).
            let result = member(&read, "recommendationResult");
            if expected_status == "COMPLETED" {
                assert!(
                    result.is_object(),
                    "case {case:?}: expected a recommendationResult on read {read_number} of a job that has run to its end, got {read:?}"
                );
            } else {
                assert_eq!(
                    result,
                    &Value::Null,
                    "case {case:?}: expected no recommendationResult on read {read_number} of a {expected_status} job, got {read:?}"
                );
            }
        }
    }
}

/// A replayed `clientToken` answers with the job it already started, and two starts that
/// carry different tokens are two jobs even under one name.
#[tokio::test]
async fn a_replayed_client_token_answers_with_the_job_it_already_started() {
    let (router, engine) = emulator();

    let mut request = minimal_system_prompt_request("duplicate_name");
    request["clientToken"] = json!(CLIENT_TOKEN);
    let (status, first) = start_recommendation(&router, request.clone()).await;
    assert_eq!(
        status, 202,
        "first start: expected HTTP 202, got {status} with {first:?}"
    );
    let first_id = text(&first, "recommendationId").to_string();

    // The SAME token: the service ignores the request rather than starting a second job.
    let (status, replayed) = start_recommendation(&router, request.clone()).await;
    assert_eq!(
        status, 202,
        "replayed token: expected HTTP 202, got {status} with {replayed:?}"
    );
    assert_eq!(
        text(&replayed, "recommendationId"),
        first_id,
        "replayed token: expected the job the first start made, got {replayed:?}"
    );
    assert_eq!(
        recommendation_count(&engine),
        1,
        "replayed token: expected the replay to have started no second job"
    );

    // A DIFFERENT token under the same name: its own job, with its own id.
    request["clientToken"] = json!(OTHER_CLIENT_TOKEN);
    let (status, second) = start_recommendation(&router, request).await;
    assert_eq!(
        status, 202,
        "second token: expected HTTP 202, got {status} with {second:?}"
    );
    let second_id = text(&second, "recommendationId").to_string();
    assert_ne!(
        second_id, first_id,
        "second token: expected a job of its own, got {second:?}"
    );
    assert_eq!(
        recommendation_count(&engine),
        2,
        "second token: expected two jobs to be held"
    );
    for id in [&first_id, &second_id] {
        let (status, read) = get_recommendation(&router, id).await;
        assert_eq!(
            status, 200,
            "reading {id}: expected HTTP 200, got {status} with {read:?}"
        );
        assert_eq!(
            text(&read, "recommendationId"),
            id.as_str(),
            "reading {id}: expected the job addressed, got {read:?}"
        );
    }
}

/// A `recommendationId` this emulator holds no job for is refused 404
/// `ResourceNotFoundException`, naming the recommendation that did not resolve.
#[tokio::test]
async fn a_recommendation_id_no_job_is_held_for_is_refused_as_not_found() {
    let (router, _engine) = emulator();

    // One id this emulator never minted, and one minted for a job of a DIFFERENT store, so
    // both the never-written and the not-here case are refused the same way.
    let (status, started) =
        start_recommendation(&router, minimal_system_prompt_request("held_job")).await;
    assert_eq!(
        status, 202,
        "setup: expected HTTP 202 from StartRecommendation, got {status} with {started:?}"
    );
    let held_id = text(&started, "recommendationId").to_string();

    let (other_router, _other_engine) = emulator();
    let (status, elsewhere) =
        start_recommendation(&other_router, minimal_system_prompt_request("other_job")).await;
    assert_eq!(
        status, 202,
        "setup: expected HTTP 202 from the other emulator, got {status} with {elsewhere:?}"
    );
    let elsewhere_id = text(&elsewhere, "recommendationId").to_string();

    let cases: [(&str, String); 3] = [
        ("never minted", "absent_job-0A1B2C3D4E".to_string()),
        ("minted elsewhere", elsewhere_id),
        (
            "one character off a held id",
            format!("{}X", &held_id[..held_id.len() - 1]),
        ),
    ];

    for (case, missing_id) in cases {
        let (status, refused) = get_recommendation(&router, &missing_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 for {missing_id:?}, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused:?}"
        );
        assert_eq!(
            text(&refused, "message"),
            format!("Recommendation not found: recommendationId={missing_id}"),
            "case {case:?}: expected the missing recommendation to be named, got {refused:?}"
        );
    }

    // The held job is still readable: a missed lookup changed nothing.
    let (status, read) = get_recommendation(&router, &held_id).await;
    assert_eq!(
        status, 200,
        "the held job: expected HTTP 200, got {status} with {read:?}"
    );
}

/// The `ConflictException` message AWS refuses a reused `clientToken` with. Fixed text with
/// no variable part: it states what is wrong with the pair, not what either side carried.
const CLIENT_TOKEN_PAYLOAD_DIFFERS: &str = "Client token exists but request payload differs";

/// A tool-description optimization, the other member of `RecommendationConfig`, used by the
/// row whose replay asks for another KIND of optimization altogether.
fn tool_description_config() -> Value {
    json!({"toolDescriptionRecommendationConfig": {
        "toolDescription": {"toolDescriptionText": {"tools": [
            {"toolName": "place_order", "toolDescription": {"text": "Places the order."}},
        ]}},
        "agentTraces": {"sessionSpans": session_spans(1)},
    }})
}

/// `base` with `member` set to `value` — one payload differing from another in exactly one
/// place.
fn differing(base: &Value, member: &str, value: Value) -> Value {
    let mut changed = base.clone();
    changed[member] = value;
    changed
}

/// A `clientToken` identifies one REQUEST: replaying it beside a payload that differs from
/// the one it started is refused 409 `ConflictException` and starts no second job, while
/// replaying it beside the same payload still answers with the job it started.
///
/// The rows span what "the payload differs" generalises over: every member of
/// `StartRecommendation`'s own payload, including one that was ABSENT in the first request,
/// one nested deep inside `recommendationConfig`, the inline traces the configuration
/// carries, the KIND of optimization asked for, and the tags beside it.
#[tokio::test]
async fn a_client_token_replayed_with_a_different_payload_is_refused_as_a_conflict() {
    let base = minimal_system_prompt_request("conflict_probe");
    let tagged = differing(&base, "tags", json!({"team": "checkout"}));

    // (case, the request the token first started, the request it comes back with)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "another name",
            base.clone(),
            differing(&base, "name", json!("conflict_probe_two")),
        ),
        (
            "a description the first request did not carry",
            base.clone(),
            differing(&base, "description", json!("optimize the checkout prompt")),
        ),
        (
            "another system prompt, nested inside the configuration",
            base.clone(),
            differing(
                &base,
                "recommendationConfig",
                json!({"systemPromptRecommendationConfig": {
                    "systemPrompt": {"text": "You are a terse checkout assistant."},
                    "agentTraces": {"sessionSpans": session_spans(1)},
                }}),
            ),
        ),
        (
            "more inline traces to read the optimization from",
            base.clone(),
            differing(
                &base,
                "recommendationConfig",
                json!({"systemPromptRecommendationConfig": {
                    "systemPrompt": {"text": "You are a careful checkout assistant."},
                    "agentTraces": {"sessionSpans": session_spans(3)},
                }}),
            ),
        ),
        (
            "another kind of optimization",
            base.clone(),
            {
                let mut changed =
                    differing(&base, "recommendationConfig", tool_description_config());
                changed["type"] = json!("TOOL_DESCRIPTION_RECOMMENDATION");
                changed
            },
        ),
        (
            "a kms key the first request did not carry",
            base.clone(),
            differing(&base, "kmsKeyArn", json!(KMS_KEY_ARN)),
        ),
        (
            "another value under the same tag key",
            tagged.clone(),
            differing(&tagged, "tags", json!({"team": "payments"})),
        ),
        (
            "the tags dropped altogether",
            tagged.clone(),
            base.clone(),
        ),
    ];

    for (index, (case, first, replayed)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        // A token of the modelled length and pattern, distinct per row.
        let token = format!("conflictprobetoken{index:016}");

        let (status, started) =
            start_recommendation(&router, differing(&first, "clientToken", json!(token))).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from the first start, got {status} with {started:?}"
        );
        let started_id = text(&started, "recommendationId").to_string();

        let (status, refused) =
            start_recommendation(&router, differing(&replayed, "clientToken", json!(token))).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409 for the token beside another payload, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {refused:?}"
        );
        assert_eq!(
            text(&refused, "message"),
            CLIENT_TOKEN_PAYLOAD_DIFFERS,
            "case {case:?}: expected the fixed conflict sentence, got {refused:?}"
        );
        assert_eq!(
            recommendation_count(&engine),
            1,
            "case {case:?}: expected the refusal to have started no second job"
        );

        // The same token beside the SAME payload is still a replay of the job it started.
        let (status, replay) =
            start_recommendation(&router, differing(&first, "clientToken", json!(token))).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from the unchanged replay, got {status} with {replay:?}"
        );
        assert_eq!(
            text(&replay, "recommendationId"),
            started_id,
            "case {case:?}: expected the replay to answer with the job the token started, got {replay:?}"
        );
        assert_eq!(
            recommendation_count(&engine),
            1,
            "case {case:?}: expected the unchanged replay to have started no second job"
        );
    }
}

/// `DeleteRecommendation` takes the job out of this plane: it answers 202 with the status of
/// the deletion it accepted, every later read of that id is the modelled 404, a second delete
/// is refused the same way, and the `clientToken` that started the job no longer answers with
/// it — while a job started beside it stays readable.
///
/// The rows span how far the CLOCK has carried the job when the delete arrives, since its
/// status is read off the clock: accepted, running, and run to its end.
#[tokio::test]
async fn a_deleted_recommendation_is_gone_from_every_later_read() {
    for (case, aged) in [
        ("just accepted", Duration::from_secs(0)),
        ("running", Duration::from_secs(4)),
        ("run to its end", Duration::from_secs(8)),
    ] {
        let (router, engine) = emulator();
        let request = differing(
            &minimal_system_prompt_request("deleted_job"),
            "clientToken",
            json!(CLIENT_TOKEN),
        );
        let (status, started) = start_recommendation(&router, request.clone()).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from the start, got {status} with {started:?}"
        );
        let deleted_id = text(&started, "recommendationId").to_string();

        // A second job, started beside it, which the delete must leave alone.
        let (status, kept) =
            start_recommendation(&router, minimal_system_prompt_request("kept_job")).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from the second start, got {status} with {kept:?}"
        );
        let kept_id = text(&kept, "recommendationId").to_string();

        age_recommendation(&engine, &deleted_id, aged);

        let (status, accepted) = delete_recommendation(&router, &deleted_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from the delete, got {status} with {accepted:?}"
        );
        assert_eq!(
            text(&accepted, "recommendationId"),
            deleted_id.as_str(),
            "case {case:?}: expected the delete to name the job it accepted, got {accepted:?}"
        );
        assert_eq!(
            text(&accepted, "status"),
            "DELETING",
            "case {case:?}: expected the status of the deletion, got {accepted:?}"
        );

        let (status, read) = get_recommendation(&router, &deleted_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 reading the deleted job, got {status} with {read:?}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {read:?}"
        );
        assert_eq!(
            text(&read, "message"),
            format!("Recommendation not found: recommendationId={deleted_id}"),
            "case {case:?}: expected the deleted recommendation to be named, got {read:?}"
        );

        let (status, again) = delete_recommendation(&router, &deleted_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 from a second delete, got {status} with {again:?}"
        );

        let (status, other) = get_recommendation(&router, &kept_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the job started beside it to stay readable, got {status} with {other:?}"
        );

        // The token that started the deleted job has no job to answer with: it starts one.
        let (status, retried) = start_recommendation(&router, request).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 replaying the token of a deleted job, got {status} with {retried:?}"
        );
        assert_ne!(
            text(&retried, "recommendationId"),
            deleted_id.as_str(),
            "case {case:?}: expected a job of its own, got {retried:?}"
        );
        assert_eq!(
            recommendation_count(&engine),
            2,
            "case {case:?}: expected the kept job and the newly started one to be all this plane holds"
        );
    }
}
