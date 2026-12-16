// SPDX-License-Identifier: CC0-1.0

//! The bounds the TRACE-CONTEXT headers of the runtime plane are admitted under.
//!
//! THE RULE: a header-bound member is admitted up to the `@length` maximum ITS OWN
//! operation declares for it and refused one character past that maximum, as the modelled
//! `ValidationException` (HTTP 400) naming the MEMBER and the requirement it broke and no
//! value — so the same header name can carry a different maximum at two operations, and each
//! operation enforces its own. The bounds are the model's (source: `smithy_query(query="operation",
//! operation="InvokeAgentRuntime,InvokeAgentRuntimeCommand")`): the invocation admits 128
//! characters of `X-Amzn-Trace-Id` and of `traceparent` while the command invocation admits
//! 1024 of each, and both admit 512 of `tracestate` and 8192 of `baggage`. None of these
//! members targets a shape that declares a bound of its own, so the member's own `@length`
//! is the whole of what is in force for it.
//!
//! The rows span what the rule generalises over: the operation (the invocation and the
//! command invocation of a runtime), the header the value arrives in, the maximum that
//! header declares there, and the value's SIZE — one value of exactly the maximum and one of
//! a single character more. A value at the maximum is shown to have been admitted by what
//! answers it: the request reaches the handler, which finds no runtime of that id and
//! answers the modelled `ResourceNotFoundException` (HTTP 404) with no member named at
//! fault.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so what is asserted is what a client parses.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The modelled error code a value past a member's bound is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled error code a well formed call addressing no runtime is answered with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The account the label's bare id is resolved against, so that what the request addresses
/// is well formed and only the trace header under test can be at fault.
const ACCOUNT_ID: &str = "000000000000";

/// Which of the two runtime calls a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuntimeCall {
    Invocation,
    Command,
}

impl RuntimeCall {
    /// The path segment after the label, which is what tells the two routes apart.
    fn segment(self) -> &'static str {
        match self {
            Self::Invocation => "invocations",
            Self::Command => "commands",
        }
    }

    /// A body the operation accepts: the invocation's payload is an opaque blob, the
    /// command's is a structure naming the command line.
    fn body(self) -> Value {
        match self {
            Self::Invocation => json!({"prompt": "hello"}),
            Self::Command => json!({"command": "echo hello"}),
        }
    }
}

/// One HTTP exchange: the status, the response headers and the body as received.
struct Exchange {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Exchange {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The wire error code: the `x-amzn-errortype` header restJson1 sets, else the body's
    /// own `__type`.
    fn error_code(&self) -> String {
        let header = self
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let code = if header.is_empty() {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            header
        };
        code.rsplit(['#', '/']).next().unwrap_or_default().to_string()
    }
}

/// The emulator: the runtime DATA plane under test plus the CONTROL plane that owns agent
/// runtimes, over one shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one runtime call carrying `header` set to `value`, with every other member of the
/// request well formed.
async fn send(
    router: &MultiServiceRouter,
    call: RuntimeCall,
    header: &str,
    value: &str,
) -> Exchange {
    let host = format!("bedrock-agentcore.{REGION}.amazonaws.com");
    let path = format!(
        "/runtimes/agentRuntimeProbe/{}?accountId={ACCOUNT_ID}",
        call.segment()
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .header(header, value)
        .body(bytes::Bytes::from(call.body().to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Exchange {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One trace-context member of one operation, with the maximum that operation declares for
/// it.
struct Bound {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// Which runtime call carries the header.
    call: RuntimeCall,
    /// The header the value arrives in.
    header: &'static str,
    /// The MODELLED member name the header binds, which is the name a refusal states it by.
    member: &'static str,
    /// The most characters the member admits at this operation.
    maximum: usize,
}

/// Every trace-context member, at both runtime calls, with the maximum the model declares
/// for it THERE — including the two whose maximum differs between the two calls.
fn bounds() -> Vec<Bound> {
    vec![
        Bound {
            case: "invocation-trace-id",
            call: RuntimeCall::Invocation,
            header: "X-Amzn-Trace-Id",
            member: "traceId",
            maximum: 128,
        },
        Bound {
            case: "invocation-traceparent",
            call: RuntimeCall::Invocation,
            header: "traceparent",
            member: "traceParent",
            maximum: 128,
        },
        Bound {
            case: "invocation-tracestate",
            call: RuntimeCall::Invocation,
            header: "tracestate",
            member: "traceState",
            maximum: 512,
        },
        Bound {
            case: "invocation-baggage",
            call: RuntimeCall::Invocation,
            header: "baggage",
            member: "baggage",
            maximum: 8192,
        },
        Bound {
            case: "command-trace-id",
            call: RuntimeCall::Command,
            header: "X-Amzn-Trace-Id",
            member: "traceId",
            maximum: 1024,
        },
        Bound {
            case: "command-traceparent",
            call: RuntimeCall::Command,
            header: "traceparent",
            member: "traceParent",
            maximum: 1024,
        },
        Bound {
            case: "command-tracestate",
            call: RuntimeCall::Command,
            header: "tracestate",
            member: "traceState",
            maximum: 512,
        },
        Bound {
            case: "command-baggage",
            call: RuntimeCall::Command,
            header: "baggage",
            member: "baggage",
            maximum: 8192,
        },
    ]
}

/// A value of exactly the maximum the member declares is admitted: it reaches the handler,
/// which answers for the runtime the call addresses rather than for a member at fault.
#[tokio::test]
async fn a_trace_header_at_the_maximum_its_operation_declares_is_admitted() {
    let router = emulator();

    for Bound {
        case,
        call,
        header,
        member: _,
        maximum,
    } in bounds()
    {
        let value = "a".repeat(maximum);
        let answered = send(&router, call, header, &value).await;
        let body = answered.json();

        assert_eq!(
            answered.status, 404,
            "case {case:?}: expected HTTP 404 for a value of {maximum} characters the member \
             admits, got {} with {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            RESOURCE_NOT_FOUND,
            "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {:?} with {body:?}",
            answered.error_code()
        );
        assert!(
            body.get("reason").is_none(),
            "case {case:?}: a value the member admits names no member at fault, got {body:?}"
        );
    }
}

/// One character past that maximum is refused as the modelled `ValidationException`, which
/// states the member and the requirement it broke and quotes no value.
#[tokio::test]
async fn a_trace_header_one_character_past_that_maximum_is_refused() {
    let router = emulator();

    for Bound {
        case,
        call,
        header,
        member,
        maximum,
    } in bounds()
    {
        let value = "a".repeat(maximum + 1);
        let refused = send(&router, call, header, &value).await;
        let body = refused.json();

        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 for a value of {} characters, one past the \
             maximum {maximum} the member admits, got {} with {body:?}",
            maximum + 1,
            refused.status
        );
        assert_eq!(
            refused.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} with {body:?}",
            refused.error_code()
        );
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            message.contains(&format!("'{member}'")),
            "case {case:?}: the refusal must state the member {member:?}, got {message:?}"
        );
        assert!(
            message.contains(&format!("less than or equal to {maximum}")),
            "case {case:?}: the refusal must state the maximum {maximum}, got {message:?}"
        );
        assert!(
            !message.contains(&value),
            "case {case:?}: the refusal must quote no value, got {message:?}"
        );
    }
}
