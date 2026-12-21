// SPDX-License-Identifier: CC0-1.0

//! The LENGTH a media type of an agent-runtime INVOCATION is admitted at.
//!
//! THE RULE under test: the media types a call states — what its payload is in
//! (`Content-Type`) and what it will read the answer in (`Accept`) — are the HTTP exchange's own
//! metadata, carried in the header fields HTTP defines for them, and the invocation is
//! delivered whatever length the caller's header value has: the `@length` the model declares on
//! the members bound to those two headers is NOT applied to a request, and the value the caller
//! sent reaches the deployed code as it stands. Every other member of the operation — the
//! session id, the trace context, the account and the payload — is held to its own bound.
//!
//! The bound is the model's (source: `smithy_query(query="operation",
//! operation="InvokeAgentRuntime")`): `contentType` -> `@httpHeader("Content-Type")` and
//! `accept` -> `@httpHeader("Accept")`, both targeting `MimeType` with `@length` 1..256, beside
//! `runtimeSessionId` -> `@httpHeader("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id")` with
//! `@length` 33..256 — the header-bound member whose own bound this operation DOES apply.
//!
//! The rows span what the rule generalises over: WHICH of the two headers carries the media
//! type (either, or both at once), its LENGTH (the declared minimum, below it, the declared
//! maximum, one past it and far past it) and its FORM (a parameterised vendor media type padded
//! out to the length, not a run of one letter).
//!
//! The agent is a real deployment: its module is stored in object storage, read back out of it
//! by the control plane that owns the artifact, and RUN in the contained interpreter — and what
//! it answers with is the media types IT observed on the request it was delivered, so a row can
//! only pass if the caller's own header reached the deployed code.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every call signs for.
const REGION: &str = "us-east-1";

/// The bucket the agent's code is stored in, and the prefix under it.
const BUCKET: &str = "agent-code";
/// See [`BUCKET`].
const PREFIX: &str = "media-type-probe/";

/// The `AgentManagedRuntimeType` the deployment names.
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// The role the created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The header the session an invocation runs in travels in.
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// The maximum the model declares for `contentType` and `accept`.
const MEDIA_TYPE_MAXIMUM: usize = 256;

/// The maximum the model declares for `runtimeSessionId`, the header-bound member whose own
/// bound this operation applies.
const SESSION_ID_MAXIMUM: usize = 256;

/// The deployed agent: it serves the invocation route itself, so the request AWS delivers to a
/// runtime reaches it as an HTTP request, and answers with the media types it OBSERVED on that
/// request beside the marker the caller sent.
const AGENT_SOURCE: &str = r#"
"""A probe agent that reports the media types the invocation reached it with."""

import json
from http.server import BaseHTTPRequestHandler, HTTPServer


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        length = int(self.headers.get("Content-Length") or 0)
        asked = json.loads(self.rfile.read(length) or b"{}")
        content_type = self.headers.get("Content-Type") or ""
        accept = self.headers.get("Accept") or ""
        answer = json.dumps(
            {
                "marker": asked.get("marker") or "",
                "contentType": content_type,
                "accept": accept,
                "contentTypeLength": len(content_type),
                "acceptLength": len(accept),
            }
        ).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    def log_message(self, template, *held):
        return None


if __name__ == "__main__":
    HTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
"#;

/// One HTTP exchange.
struct Call {
    status: u16,
    body: bytes::Bytes,
}

impl Call {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn message(&self) -> String {
        self.json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator: both AgentCore planes and the object storage the artifact lives in, over one
/// shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One request, signed for `signing_name`.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Call {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("build the request"),
        )
        .await;
    Call {
        status: response.status().as_u16(),
        body: response.body().clone(),
    }
}

/// Store the agent's module in object storage, the way a deployment's artifact is stored.
async fn given_artifact(router: &MultiServiceRouter) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let created = send(router, "s3", &host, "PUT", &format!("/{BUCKET}"), &[], &[]).await;
    assert!(
        created.status == 200 || created.status == 409,
        "setup: expected 200 or 409 from CreateBucket, got {}",
        created.status
    );
    let stored = send(
        router,
        "s3",
        &host,
        "PUT",
        &format!("/{BUCKET}/{PREFIX}main.py"),
        &[("content-type", "text/x-python")],
        AGENT_SOURCE.as_bytes(),
    )
    .await;
    assert_eq!(
        stored.status,
        200,
        "setup: expected 200 from PutObject, got {} with {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
}

/// `PUT /runtimes/` on the CONTROL plane, and the ARN it minted.
async fn create_runtime(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[("content-type", "application/json")],
        json!({
            "agentRuntimeName": name,
            "roleArn": ROLE_ARN,
            "agentRuntimeArtifact": {
                "codeConfiguration": {
                    "code": {"s3": {"bucket": BUCKET, "prefix": PREFIX}},
                    "runtime": PYTHON_RUNTIME,
                    "entryPoint": ["main.py"],
                }
            },
            "networkConfiguration": {"networkMode": "PUBLIC"},
        })
        .to_string()
        .as_bytes(),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: CreateAgentRuntime({name:?}) must be accepted, got {} with {:?}",
        created.status,
        created.json()
    );
    created.json()["agentRuntimeArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: CreateAgentRuntime answered no ARN: {:?}",
                created.json()
            )
        })
        .to_string()
}

/// `POST /runtimes/{agentRuntimeArn}/invocations`, with the media-type headers the row states.
async fn invoke(
    router: &MultiServiceRouter,
    runtime: &str,
    session: &str,
    content_type: &str,
    accept: &str,
    marker: &str,
) -> Call {
    send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/invocations", label(runtime)),
        &[
            ("content-type", content_type),
            ("accept", accept),
            (SESSION_HEADER, session),
        ],
        json!({ "marker": marker }).to_string().as_bytes(),
    )
    .await
}

/// A media type of exactly `length` characters: a vendor type whose SUBTYPE is padded out to
/// the length, so the value under test is a media type a client really sends rather than a run
/// of one letter. Below the shortest such type it is the leading characters of one, and the
/// empty value for a length of none.
fn media_type_of(length: usize) -> String {
    const PREFIX: &str = "application/vnd.agentcore.";
    const SUFFIX: &str = "+json";
    if length <= PREFIX.len() + SUFFIX.len() {
        return PREFIX.chars().chain(SUFFIX.chars()).take(length).collect();
    }
    let padding = length - PREFIX.len() - SUFFIX.len();
    format!("{PREFIX}{}{SUFFIX}", "p".repeat(padding))
}

/// One row: the lengths the two media types arrive with, and what the agent must observe.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    content_type_length: usize,
    accept_length: usize,
    /// What the deployed code must report the `Accept` it was delivered as. A request that
    /// states none is delivered with none, so the agent observes nothing there.
    observed_accept_length: usize,
}

/// How many rows are delivered at once: each invocation holds one of the service's run slots
/// while the deployed code runs, and the service holds more slots than this, so every row of a
/// wave takes a slot straight away — no row waits on another, whatever this host's speed.
const ROWS_AT_ONCE: usize = 3;

/// A media type at, below, past and far past the bound the model declares for it is ADMITTED:
/// the invocation is delivered to the deployed agent, which observes the caller's own header
/// value, and the answer is that agent's own.
#[tokio::test]
async fn a_media_type_outside_the_modelled_bound_is_delivered_to_the_agent() {
    let router = Arc::new(emulator());
    given_artifact(&router).await;
    let runtime = create_runtime(&router, "invocationMediaTypeProbe").await;

    let rows = [
        Row {
            case: "both media types at the declared maximum",
            content_type_length: MEDIA_TYPE_MAXIMUM,
            accept_length: MEDIA_TYPE_MAXIMUM,
            observed_accept_length: MEDIA_TYPE_MAXIMUM,
        },
        Row {
            case: "the content type one character past the maximum",
            content_type_length: MEDIA_TYPE_MAXIMUM + 1,
            accept_length: 16,
            observed_accept_length: 16,
        },
        Row {
            case: "the accept one character past the maximum",
            content_type_length: 16,
            accept_length: MEDIA_TYPE_MAXIMUM + 1,
            observed_accept_length: MEDIA_TYPE_MAXIMUM + 1,
        },
        Row {
            case: "both media types far past the maximum",
            content_type_length: 8 * MEDIA_TYPE_MAXIMUM,
            accept_length: 4 * MEDIA_TYPE_MAXIMUM,
            observed_accept_length: 4 * MEDIA_TYPE_MAXIMUM,
        },
        Row {
            case: "both media types at the declared minimum",
            content_type_length: 1,
            accept_length: 1,
            observed_accept_length: 1,
        },
        Row {
            case: "an accept below the declared minimum",
            content_type_length: 32,
            accept_length: 0,
            // An invocation that states no media type to read the answer in is delivered
            // without one, so the agent observes no `Accept` at all.
            observed_accept_length: 0,
        },
    ];

    // The rows of one wave are delivered together, so the suite costs about one invocation's
    // host time per wave rather than one per row ([`ROWS_AT_ONCE`]).
    let mut index = 0usize;
    for wave in rows.chunks(ROWS_AT_ONCE) {
        let mut running = Vec::new();
        for row in wave {
            let row = *row;
            let content_type = media_type_of(row.content_type_length);
            let accept = media_type_of(row.accept_length);
            // One session per row, so what a row is answered is its own invocation's doing.
            // `SessionType` is 33..256 characters.
            let session = format!("media-type-invocation-session-{index:0>12}");
            let marker = format!("marker-{index}");
            index += 1;
            let driving = Arc::clone(&router);
            let addressed = runtime.clone();
            let sent = marker.clone();
            let stated = content_type.clone();
            let invoking = ::tokio::spawn(async move {
                invoke(&driving, &addressed, &session, &stated, &accept, &sent).await
            });
            running.push((row, marker, content_type, invoking));
        }

        for (row, marker, content_type, invoking) in running {
            let Row {
                case,
                content_type_length,
                observed_accept_length,
                ..
            } = row;
            let call = invoking.await.expect("the invocation's task ended");
            assert_eq!(
                call.status,
                200,
                "case {case:?}: expected HTTP 200 for a content type of {content_type_length} \
                 characters, got {} with {:?}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            let answered = call.json();
            assert_eq!(
                answered.get("marker").and_then(Value::as_str),
                Some(marker.as_str()),
                "case {case:?}: expected the answer the deployed code made of {marker:?}, got \
                 {answered:?}"
            );
            assert_eq!(
                answered
                    .get("contentTypeLength")
                    .and_then(Value::as_u64)
                    .map(usize::try_from),
                Some(Ok(content_type_length)),
                "case {case:?}: expected the agent to observe a content type of \
                 {content_type_length} characters, got {answered:?}"
            );
            assert_eq!(
                answered
                    .get("acceptLength")
                    .and_then(Value::as_u64)
                    .map(usize::try_from),
                Some(Ok(observed_accept_length)),
                "case {case:?}: expected the agent to observe an accept of \
                 {observed_accept_length} characters, got {answered:?}"
            );
            assert_eq!(
                answered.get("contentType").and_then(Value::as_str),
                Some(content_type.as_str()),
                "case {case:?}: expected the caller's own content type to reach the agent, got \
                 {answered:?}"
            );
        }
    }
}

/// The media types are the ONLY members whose declared length this operation does not apply: a
/// header-bound member with a bound of its own is still refused past it, with the modelled
/// `ValidationException` naming that member — and a request breaking both is refused on the
/// applied one alone.
#[tokio::test]
async fn another_header_bound_member_is_still_held_to_its_own_length() {
    let router = emulator();
    given_artifact(&router).await;
    let runtime = create_runtime(&router, "invocationMediaTypeScopeProbe").await;

    // (case, the session id the request carries, the content type it carries, the member the
    //  refusal must name)
    let rows: [(&str, String, String, &str); 2] = [
        (
            "a session id one character past its maximum",
            "s".repeat(SESSION_ID_MAXIMUM + 1),
            media_type_of(16),
            "runtimeSessionId",
        ),
        (
            "a session id past its maximum beside a media type past its own",
            "s".repeat(SESSION_ID_MAXIMUM + 1),
            media_type_of(MEDIA_TYPE_MAXIMUM + 1),
            "runtimeSessionId",
        ),
    ];

    for (case, session, content_type, member) in rows {
        let call = invoke(
            &router,
            &runtime,
            &session,
            &content_type,
            &media_type_of(16),
            "refused",
        )
        .await;
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            call.status,
            call.json()
        );
        let message = call.message();
        assert!(
            message.contains(&format!("'{member}'")),
            "case {case:?}: the refusal must state the member {member:?}, got {message:?}"
        );
        assert!(
            !message.contains("contentType") && !message.contains("accept"),
            "case {case:?}: the refusal must state nothing about the media types, got {message:?}"
        );
    }
}
