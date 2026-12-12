// SPDX-License-Identifier: CC0-1.0

//! The bound on the INLINE agent traces a recommendation job may be started with.
//!
//! The rule under test: `AgentTracesConfig$sessionSpans` targets `Spans`, a `@length(1..20000)`
//! list of `Span` documents (source: `smithy_query(query="shape",
//! shape="AgentTracesConfig,Spans")`), so a start carrying between one and twenty thousand
//! inline spans is accepted and answered 202 with the job it persisted — whatever that count
//! is, the call stores what it was handed and analyses nothing — and the job is then reported
//! by the listing and read back under the id it minted, like any other.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The published bounds of `AgentTracesConfig$sessionSpans` (`@length(1..20000)`).
const FEWEST_SPANS: usize = 1;
/// See [`FEWEST_SPANS`].
const MOST_SPANS: usize = 20_000;

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `count` agent traces in the OpenTelemetry form the member carries them in: spans with the
/// log records of the turn attached to them, which the model types as documents.
fn session_spans(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "name": format!("invoke_agent Support {index}"),
                    "spanId": format!("{index:016x}"),
                    "traceId": format!("{index:032x}"),
                    "startTimeUnixNano": "1700000000000000000",
                    "logRecords": [
                        {"eventName": "gen_ai.user.message", "body": {"content": "where is my order"}},
                    ],
                })
            })
            .collect(),
    )
}

/// The `StartRecommendation` body of a job whose traces are `spans` inline spans.
fn start_body(name: &str, spans: usize) -> Value {
    json!({
        "name": name,
        "type": "SYSTEM_PROMPT_RECOMMENDATION",
        "recommendationConfig": {"systemPromptRecommendationConfig": {
            "systemPrompt": {"text": "You are a careful checkout assistant."},
            "agentTraces": {"sessionSpans": session_spans(spans)},
            "evaluationConfig": {"evaluators": [
                {"evaluatorArn": "arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness"}
            ]},
        }},
    })
}

/// A start at either published bound of its inline traces is accepted, and the job it
/// persisted is then reported by the listing and by a read of the job.
///
/// The rows are the published bounds themselves — the fewest spans the member admits and the
/// most — so what is covered is the whole span count the model allows rather than one size
/// that happens to work.
#[tokio::test]
async fn a_start_at_either_published_bound_of_its_inline_traces_holds_the_job() {
    let router = emulator();

    // (case, how many inline spans the start carries)
    let cases: [(&str, usize); 2] = [
        ("the fewest spans the member admits", FEWEST_SPANS),
        ("the most spans the member admits", MOST_SPANS),
    ];

    let mut accepted: Vec<String> = Vec::new();
    for (case, spans) in cases {
        let name = format!("traces_{spans}");
        let (status, body) =
            send(&router, "POST", "/recommendations", Some(start_body(&name, spans))).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 for {spans} inline spans, got {status}"
        );
        let id = body["recommendationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a minted id"))
            .to_string();
        accepted.push(id);
    }

    // Each accepted job is reported by the listing and reads back under its own id, so what
    // was accepted is what is held.
    let (status, listed) = send(&router, "GET", "/recommendations?maxResults=100", None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListRecommendations, got {status}"
    );
    let reported: Vec<&str> = listed["recommendationSummaries"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["recommendationId"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        reported.len(),
        accepted.len(),
        "expected the accepted jobs to be the ones held, got {reported:?}"
    );
    for id in &accepted {
        assert!(
            reported.contains(&id.as_str()),
            "expected the accepted job {id:?} to be listed, got {reported:?}"
        );
        let (status, read) = send(&router, "GET", &format!("/recommendations/{id}"), None).await;
        assert_eq!(
            status, 200,
            "expected HTTP 200 from GetRecommendation for {id:?}, got {status}"
        );
        assert_eq!(
            read["recommendationId"].as_str(),
            Some(id.as_str()),
            "expected the job that was started, got another"
        );
    }
}
