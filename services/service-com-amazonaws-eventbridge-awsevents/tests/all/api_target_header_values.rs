// SPDX-License-Identifier: CC0-1.0

//! What the VALUES of a target's `HttpParameters$HeaderParameters` are held to, end to end
//! over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through
//! the real `MultiServiceRouter`.
//!
//! The RULE asserted here: EventBridge does not hold the VALUE of a header parameter to the
//! constraints `HeaderValue` declares — a value past that shape's `@length` maximum and one
//! carrying a character its `@pattern` does not admit are both TAKEN, each `PutTargets`
//! answering 200 with `FailedEntryCount` 0 and no failed entry, and a later read of the rule's
//! targets reports the header map back entry for entry, verbatim. The value travels as the
//! caller sent it, because a header is something the caller's own API is to receive.
//!
//! What that leaves standing is asserted beside it, so the rule is about the header VALUE and
//! not about this block or about maps in general: the block itself still belongs to a target
//! of the class it configures (an API Gateway invocation or an EventBridge ApiDestination) and
//! a target of any other class is still refused for it; the KEYS of the same map are still
//! held to `HeaderKey`'s bounds and grammar; and the values of the QUERY STRING map beside it
//! are still held to `QueryStringValue`'s.
//!
//! The rows span the class rather than one case: they differ along the target CLASS carrying
//! the block (an `execute-api` API Gateway stage and an API destination of this service), along
//! WHAT makes the value one the shape would refuse (a value one character past the maximum, a
//! value far past it, a trailing control character, a control character in the middle), along
//! the number of entries the map holds and along the position of the target in the request.
//!
//! The bounds and expressions the controls expect are the MODEL's, written out here rather
//! than imported, each cited on the constant that carries it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The error code every refused input member of this service answers under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The event pattern every rule below carries.
const PATTERN: &str = r#"{"source":["com.demo.orders"]}"#;

/// `HeaderValue`: `@length 0..512` over the printable-ASCII expression
/// `^[ \t]*[\x20-\x7E]+([ \t]+[\x20-\x7E]+)*[ \t]*$` — `smithy_query(query="shape",
/// shape="HeaderParametersMap,HeaderValue")`. Neither reaches a request: the rows below send
/// values outside both and assert they are taken.
const HEADER_VALUE_MAX: usize = 512;

/// `HeaderKey`: `@length 0..512`, `@pattern ^[!#$%&'*+-.^_`|~0-9a-zA-Z]+$` —
/// `smithy_query(query="shape", shape="HeaderParametersMap,HeaderKey")`. This service
/// publishes that expression exactly as the model declares it, the whole-value pair included
/// (`tests/all/published_pattern_expression.rs` is that rule's own suite).
const HEADER_KEY_MAX: usize = 512;
const HEADER_KEY_MIN: usize = 0;
const HEADER_KEY_PATTERN: &str = r"^[!#$%&'*+-.^_`|~0-9a-zA-Z]+$";

/// `QueryStringValue`: `@length 0..512`, `@pattern ^[^\x00-\x09\x0B\x0C\x0E-\x1F\x7F]+$` —
/// `smithy_query(query="shape", shape="QueryStringParametersMap,QueryStringValue")`. The
/// control row holds a query-string value to all three.
const QUERY_VALUE_MAX: usize = 512;
const QUERY_VALUE_MIN: usize = 0;
const QUERY_VALUE_PATTERN_BODY: &str = r"[^\x00-\x09\x0B\x0C\x0E-\x1F\x7F]+";

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to this service.
async fn events(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body (`__type` on awsJson), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
        .unwrap_or_default()
}

/// The `message` a failure body carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The account every ARN below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The ARN of an API Gateway stage invocation — the `execute-api` class `HttpParameters`
/// configures a delivery to.
fn api_gateway_arn() -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{}:abc123/prod/POST/orders",
        account()
    )
}

/// The ARN of an API destination of this service — the other class that block configures.
fn api_destination_arn() -> String {
    format!(
        "arn:aws:events:{REGION}:{}:api-destination/orders/11111111-2222-3333-4444-555555555555",
        account()
    )
}

/// The role a target EventBridge invokes by making an API call hands over.
fn invoke_role() -> String {
    format!("arn:aws:iam::{}:role/events-invoke", account())
}

/// A rule on the default bus carrying [`PATTERN`], asserted to be accepted.
async fn given_rule(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, body) = events(
        router,
        "PutRule",
        &json!({ "Name": name, "EventPattern": PATTERN }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRule {name} answered {status} {body}"
    );
}

/// The stored target `id` of `rule`, as a read of the rule's targets reports it.
async fn listed_target(router: &MultiServiceRouter, case: &str, rule: &str, id: &str) -> Value {
    let (status, body) = events(router, "ListTargetsByRule", &json!({ "Rule": rule })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTargetsByRule answered {status} {body}"
    );
    body["Targets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|target| target["Id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: the rule carries no target {id:?}: {body}"))
}

/// A header value one character past `HeaderValue`'s maximum, and one far past it.
fn over_long(extra: usize) -> String {
    "w".repeat(HEADER_VALUE_MAX + extra)
}

/// One row of the table below: what the target carries and where it sits in the request.
struct HeaderRow {
    case: &'static str,
    /// The target's ARN, which decides the class the block belongs to.
    arn: String,
    /// Whether that class is one EventBridge invokes by making an API call, which hands over
    /// an invocation role.
    role: bool,
    /// The header entries the target carries.
    entries: Vec<(String, String)>,
    /// How many sound targets precede the one carrying them, so the position is the
    /// request's.
    preceding: usize,
}

/// RULE: a header parameter's VALUE is taken whatever it holds, on every target class that
/// can carry the block, and comes back from a read of the rule's targets verbatim.
#[tokio::test]
async fn a_header_parameter_value_is_taken_and_read_back_verbatim() {
    let router = emulator();
    let gateway = api_gateway_arn();
    let destination = api_destination_arn();

    let rows: [HeaderRow; 7] = [
        HeaderRow {
            case: "an API Gateway target whose header value is one character past the maximum",
            arn: gateway.clone(),
            role: true,
            entries: vec![("x-audit".to_string(), over_long(1))],
            preceding: 0,
        },
        HeaderRow {
            case: "an API Gateway target whose header value ends in a control character",
            arn: gateway.clone(),
            role: true,
            entries: vec![("x-audit".to_string(), "trace-7\u{1}".to_string())],
            preceding: 0,
        },
        HeaderRow {
            case: "an API Gateway target whose header value carries a control character inside \
                   it",
            arn: gateway.clone(),
            role: true,
            entries: vec![("x-audit".to_string(), "trace\u{1}seven".to_string())],
            preceding: 0,
        },
        HeaderRow {
            case: "an API destination target whose header value is far past the maximum",
            arn: destination.clone(),
            role: false,
            entries: vec![("x-audit".to_string(), over_long(777))],
            preceding: 0,
        },
        HeaderRow {
            case: "an API destination target whose header value is a lone control character",
            arn: destination.clone(),
            role: false,
            entries: vec![("x-audit".to_string(), "\u{1}".to_string())],
            preceding: 0,
        },
        HeaderRow {
            case: "a sound value beside two the shape would refuse, in one map",
            arn: destination,
            role: false,
            entries: vec![
                ("x-audit".to_string(), over_long(1)),
                ("x-trace".to_string(), "trace-7\u{1}".to_string()),
                ("x-plain".to_string(), "plain".to_string()),
            ],
            preceding: 0,
        },
        HeaderRow {
            case: "the offending target SECOND in the request",
            arn: gateway,
            role: true,
            entries: vec![("x-audit".to_string(), over_long(1))],
            preceding: 1,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let HeaderRow {
            case,
            arn,
            role,
            entries,
            preceding,
        } = row;
        let rule = format!("header-value-{index}");
        given_rule(&router, case, &rule).await;
        let id = "offending-target";
        let map: Value = entries
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect::<serde_json::Map<String, Value>>()
            .into();
        let mut target = json!({
            "Id": id,
            "Arn": arn,
            "HttpParameters": { "HeaderParameters": map },
        });
        if *role {
            target["RoleArn"] = json!(invoke_role());
        }
        let mut targets: Vec<Value> = (0..*preceding)
            .map(|position| {
                json!({
                    "Id": format!("sound-{position}"),
                    "Arn": format!("arn:aws:sqs:{REGION}:{}:sound-{position}", account()),
                })
            })
            .collect();
        targets.push(target);

        let (status, body) = events(
            &router,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": targets }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the target to be taken, got {status} {body}"
        );
        assert_eq!(
            body["FailedEntryCount"],
            json!(0),
            "case {case:?}: expected FailedEntryCount 0, got {body}"
        );
        assert_eq!(
            body["FailedEntries"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected no failed entry, got {body}"
        );

        // The map that was taken is the map a reader gets back, entry for entry.
        let stored = listed_target(&router, case, &rule, id).await;
        let read = &stored["HttpParameters"]["HeaderParameters"];
        for (key, sent) in entries {
            let actual = read.get(key).and_then(Value::as_str);
            assert_eq!(
                actual,
                Some(sent.as_str()),
                "case {case:?}: expected the header {key:?} back verbatim, got {actual:?}"
            );
        }
        assert_eq!(
            read.as_object().map(serde_json::Map::len),
            Some(entries.len()),
            "case {case:?}: expected exactly the entries sent, got {stored}"
        );
    }
}

/// The controls: what the rule above leaves standing — the block still belongs to the class
/// it configures, the same map's KEYS are still held to their shape, and the query string's
/// values are still held to theirs.
#[tokio::test]
async fn the_members_beside_a_header_value_keep_every_requirement_they_had() {
    let router = emulator();
    let queue = format!("arn:aws:sqs:{REGION}:{}:orders", account());
    let over_long_value = over_long(1);
    let over_long_key = "k".repeat(HEADER_KEY_MAX + 1);
    let key_set = format!(
        "Map keys must satisfy constraint: [Member must have length less than or equal to \
         {HEADER_KEY_MAX}, Member must have length greater than or equal to {HEADER_KEY_MIN}, \
         Member must satisfy regular expression pattern: {HEADER_KEY_PATTERN}]"
    );
    let query_value_set = format!(
        "Map value must satisfy constraint: [Member must have length less than or equal to \
         {QUERY_VALUE_MAX}, Member must have length greater than or equal to \
         {QUERY_VALUE_MIN}, Member must satisfy regular expression pattern: \
         {QUERY_VALUE_PATTERN_BODY}]"
    );

    // (case, the target, the whole refusal it earns)
    let rows: [(&str, Value, String); 4] = [
        (
            "a queue target carrying HttpParameters at all, over-long header value and all",
            json!({
                "Id": "offending-target",
                "Arn": queue,
                "HttpParameters": { "HeaderParameters": { "x-audit": over_long_value.clone() } },
            }),
            "Parameter(s) HttpParameters not supported for target: offending-target."
                .to_string(),
        ),
        (
            "a header KEY outside its own grammar beside a value the shape would refuse",
            json!({
                "Id": "offending-target",
                "Arn": api_destination_arn(),
                "HttpParameters": {
                    "HeaderParameters": { "bad header": over_long_value.clone() },
                },
            }),
            format!(
                "1 validation error detected: Value '{{bad header={over_long_value}}}' at \
                 'targets.1.member.httpParameters.headerParameters' failed to satisfy \
                 constraint: {key_set}"
            ),
        ),
        (
            "a header KEY past its own maximum",
            json!({
                "Id": "offending-target",
                "Arn": api_destination_arn(),
                "HttpParameters": { "HeaderParameters": { &over_long_key: "plain" } },
            }),
            format!(
                "1 validation error detected: Value '{{{over_long_key}=plain}}' at \
                 'targets.1.member.httpParameters.headerParameters' failed to satisfy \
                 constraint: {key_set}"
            ),
        ),
        (
            "a QUERY STRING value carrying the control character a header value may carry",
            json!({
                "Id": "offending-target",
                "Arn": api_destination_arn(),
                "HttpParameters": { "QueryStringParameters": { "tenant": "acme\u{1}" } },
            }),
            format!(
                "1 validation error detected: Value '{{tenant=acme\u{1}}}' at \
                 'targets.1.member.httpParameters.queryStringParameters' failed to satisfy \
                 constraint: {query_value_set}"
            ),
        ),
    ];

    for (index, (case, target, expected)) in rows.iter().enumerate() {
        let rule = format!("header-control-{index}");
        given_rule(&router, case, &rule).await;
        let (status, body) = events(
            &router,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": [target] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let actual = error_message(&body);
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
