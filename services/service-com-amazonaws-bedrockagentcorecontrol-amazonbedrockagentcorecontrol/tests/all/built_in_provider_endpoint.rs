// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint a policy engine reports for the BUILT-IN guardrail provider, read where a
//! client reads it: off the `restJson1` wire.
//!
//! The rule under test: **the URL a read of a policy engine reports for the built-in
//! `BedrockGuardrails` provider is the endpoint this emulator answers Amazon Bedrock's
//! runtime on FOR THAT CALLER — the address the request reached this emulator at, for a
//! caller that reached one of this emulator's own addresses, and the regional runtime
//! endpoint of AWS's own for a caller that resolves AWS's names. An endpoint nothing the
//! caller can reach answers is not an address.**
//!
//! The reading is the tree's one reading of the question
//! (`service_common::data_plane_addressing::reached_emulator_endpoint` /
//! `served_endpoint_authority`), which is also what this service's `gatewayUrl` is published
//! from, so the two cannot drift.
//!
//! The rows span what the reported URL varies with:
//!
//! * the authority the asking request reached, and whether it is one of THIS emulator's own:
//!   a loopback address with a port, a bracketed IPv6 literal with one, the loopback zone,
//!   this service's own AWS endpoint host, a container host that names a service, and no
//!   `Host` at all;
//! * the Region the engine was created in, which is what the published form carries;
//! * the FACE that reports it — the create, the read, the listing entry, the CHANGE and the
//!   delete — since every one of them projects the same stored engine.
//!
//! The change is in the table because `UpdatePolicyEngine` reports the engine the same way
//! the other four faces do: its answer carries the provider map, the description the request
//! just wrote (`UpdatePolicyEngineResponse$description` targets `Description`,
//! `@length(1, 4096)`), and — the change being metadata only, which needs no asynchronous
//! work — the SETTLED status, which is what a client polling the modelled status field waits
//! for. So each row also asserts that the engine the update answered about is the engine the
//! following read reports.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The provider ID of the built-in guardrail provider, keyed into the map every read reports.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";

/// The first label of Amazon Bedrock's runtime endpoint, which is the endpoint the built-in
/// provider is called at.
const BEDROCK_RUNTIME_PREFIX: &str = "bedrock-runtime";

/// The status a policy engine whose own asynchronous work is done reports, and the one a
/// change to its metadata leaves it in (`PolicyEngineStatus` is `CREATING | ACTIVE |
/// UPDATING | DELETING | CREATE_FAILED | UPDATE_FAILED | DELETE_FAILED`).
const STATUS_ACTIVE: &str = "ACTIVE";

/// How long a row waits for the create's own clock-owed transition to `ACTIVE` before it
/// gives up. The span itself is the policy plane's; this only bounds a hang, so it is
/// generous.
const SETTLE_DEADLINE: Duration = Duration::from_secs(15);

/// How long the poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`: what the router routes on
/// when the `Host` names no service of its own, and what the handlers read the Region from.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// Send one request that arrived at `host` — `None` for an in-process caller that states no
/// `Host` at all.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    host: Option<&str>,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(region));
    if let Some(host) = host {
        request = request.header("host", host);
    }
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Send one request and require it to have succeeded.
async fn ok(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    host: Option<&str>,
    body: Option<&Value>,
) -> Value {
    let (status, answer) = send(router, method, uri, region, host, body).await;
    assert!(
        (200..300).contains(&status),
        "{method} {uri} at {host:?} must succeed for this suite to say anything, got {status} \
         with {answer}"
    );
    answer
}

/// The URL `body` reports for the built-in provider.
fn built_in_url(case: &str, body: &Value) -> String {
    body.pointer(&format!(
        "/policyInformationProviderConfiguration/{BUILT_IN_PROVIDER}/url"
    ))
    .and_then(Value::as_str)
    .unwrap_or_else(|| panic!("case {case:?}: no built-in provider URL in {body}"))
    .to_string()
}

/// The text `body` reports for `member`, or `None` when the member is absent.
fn text(body: &Value, member: &str) -> Option<String> {
    body.get(member).and_then(Value::as_str).map(str::to_string)
}

/// One row: the `Host` a request arrived with, and the authority the reported URL then names
/// — `None` where the caller reached no address of this emulator's own, which is the
/// published regional endpoint of AWS's own.
struct Row {
    case: &'static str,
    host: Option<&'static str>,
    reached: Option<&'static str>,
}

/// The rows: the forms an authority takes, and which of them are addresses of THIS emulator.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a loopback address with a port",
            host: Some("127.0.0.1:9297"),
            reached: Some("127.0.0.1:9297"),
        },
        Row {
            case: "a bracketed IPv6 address with a port",
            host: Some("[::1]:9297"),
            reached: Some("[::1]:9297"),
        },
        Row {
            case: "the loopback zone",
            host: Some("localhost:9297"),
            reached: Some("localhost:9297"),
        },
        Row {
            case: "this service's own AWS endpoint host",
            host: Some("bedrock-agentcore-control.amazonaws.com"),
            reached: None,
        },
        Row {
            case: "a container host that names a service",
            host: Some("emulator.internal:8080"),
            reached: None,
        },
        Row {
            case: "no Host at all, which only an in-process caller sends",
            host: None,
            reached: None,
        },
    ]
}

/// One row's engine, created and awaiting the clock-owed transition its create started.
struct Engine {
    case: String,
    host: Option<&'static str>,
    region: &'static str,
    /// The store this row's engine lives in, one per row, so one row's engine cannot explain
    /// another's.
    router: MultiServiceRouter,
    policy_engine_id: String,
    /// The URL every face of this engine must report for the built-in provider.
    expected_url: String,
    /// The create's own answer, which is the first face of the five.
    created: Value,
}

/// Look again until the engine reports the settled status, which is what a caller polling the
/// status field does. The deadline only catches an engine that never settles at all.
async fn poll_until_active(engine: &Engine) {
    let started = Instant::now();
    loop {
        let (status, body) = send(
            &engine.router,
            "GET",
            &format!("/policy-engines/{}", engine.policy_engine_id),
            engine.region,
            engine.host,
            None,
        )
        .await;
        if status == 200 && text(&body, "status").as_deref() == Some(STATUS_ACTIVE) {
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {:?}: the engine never reached {STATUS_ACTIVE}, last answer {status} ({body})",
            engine.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every face of a policy engine reports the built-in provider at the endpoint the asking
/// call reached, over every form an authority takes and in more than one Region — and the
/// change among those faces reports, beside that provider map, the description it just wrote
/// and the settled status, which the following read then repeats.
#[tokio::test]
async fn the_built_in_provider_is_reported_at_the_endpoint_the_call_reached() {
    // The description each row's change writes. `Description` is `@length(1, 4096)`, so this
    // is a value the member admits, and it is the value the update's answer and every later
    // read of that engine must carry.
    const WRITTEN_DESCRIPTION: &str = "calls the built-in guardrails provider";

    // Every row's engine is created first, so the rows share the one clock-owed create span
    // instead of waiting out one each.
    let mut engines = Vec::new();
    for region in ["us-east-1", "eu-west-1"] {
        let published = format!("https://{BEDROCK_RUNTIME_PREFIX}.{region}.amazonaws.com");
        for (index, row) in rows().into_iter().enumerate() {
            let router = router();
            let case = format!("{} in {region}", row.case);
            let expected_url = match row.reached {
                Some(authority) => format!("https://{authority}"),
                None => published.clone(),
            };

            let created = ok(
                &router,
                "POST",
                "/policy-engines",
                region,
                row.host,
                Some(&json!({ "name": format!("EndpointEngine{index}") })),
            )
            .await;
            let policy_engine_id = created
                .get("policyEngineId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: the create reports no id, got {created}"))
                .to_string();

            engines.push(Engine {
                case,
                host: row.host,
                region,
                router,
                policy_engine_id,
                expected_url,
                created,
            });
        }
    }
    for engine in &engines {
        poll_until_active(engine).await;
    }

    for engine in &engines {
        let Engine {
            case,
            host,
            region,
            router,
            policy_engine_id,
            expected_url,
            created,
        } = engine;

        let read = ok(
            router,
            "GET",
            &format!("/policy-engines/{policy_engine_id}"),
            region,
            *host,
            None,
        )
        .await;
        let listed = ok(
            router,
            "GET",
            "/policy-engines?maxResults=100",
            region,
            *host,
            None,
        )
        .await;
        let entry = listed
            .pointer("/policyEngines")
            .and_then(Value::as_array)
            .and_then(|engines| {
                engines.iter().find(|entry| {
                    entry.get("policyEngineId").and_then(Value::as_str)
                        == Some(policy_engine_id.as_str())
                })
            })
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the page holds no engine, got {listed}"));
        let updated = ok(
            router,
            "PATCH",
            &format!("/policy-engines/{policy_engine_id}"),
            region,
            *host,
            Some(&json!({ "description": { "optionalValue": WRITTEN_DESCRIPTION } })),
        )
        .await;
        // What the change left behind, read back through the engine's own read: the metadata
        // it reported is stored metadata and not a value invented for that one answer.
        let read_after_update = ok(
            router,
            "GET",
            &format!("/policy-engines/{policy_engine_id}"),
            region,
            *host,
            None,
        )
        .await;
        let deleted = ok(
            router,
            "DELETE",
            &format!("/policy-engines/{policy_engine_id}"),
            region,
            *host,
            None,
        )
        .await;

        for (face, body) in [
            ("CreatePolicyEngine", created),
            ("GetPolicyEngine", &read),
            ("ListPolicyEngines entry", &entry),
            ("UpdatePolicyEngine", &updated),
            ("GetPolicyEngine after the change", &read_after_update),
            ("DeletePolicyEngine", &deleted),
        ] {
            let row_case = format!("{case} through {face}");
            let reported = built_in_url(&row_case, body);
            assert_eq!(
                &reported, expected_url,
                "case {row_case:?}: expected the built-in provider at {expected_url:?}, got \
                 {reported:?}"
            );
        }

        // The change needs no asynchronous work, so it is complete when it answers: the
        // status it reports is the settled one a client polls for, and the description it was
        // handed is the one it reports and the one the next read reports.
        for (face, body) in [
            ("UpdatePolicyEngine", &updated),
            ("GetPolicyEngine after the change", &read_after_update),
        ] {
            assert_eq!(
                text(body, "status").as_deref(),
                Some(STATUS_ACTIVE),
                "case {case:?}: {face} reports the settled status for a metadata-only change, \
                 got {body}"
            );
            assert_eq!(
                text(body, "description").as_deref(),
                Some(WRITTEN_DESCRIPTION),
                "case {case:?}: {face} reports the description the change wrote, got {body}"
            );
        }
    }
}

/// The URL is never a host of AWS's own for a caller that reached one of this emulator's
/// addresses: such a caller resolves nothing but the address it is already talking to, so a
/// URL naming `bedrock-runtime.<region>.amazonaws.com` would name an endpoint it could not
/// reach.
#[tokio::test]
async fn a_caller_on_this_emulators_endpoint_is_never_told_an_aws_host() {
    let region = "us-west-2";
    for host in ["127.0.0.1:9297", "[::1]:9297", "localhost:9297"] {
        let router = router();
        let created = ok(
            &router,
            "POST",
            "/policy-engines",
            region,
            Some(host),
            Some(&json!({ "name": "OwnEndpointEngine" })),
        )
        .await;
        let reported = built_in_url(host, &created);
        assert!(
            !reported.contains("amazonaws.com"),
            "case {host:?}: expected an address this caller can reach, got {reported:?}"
        );
        assert_eq!(
            reported,
            format!("https://{host}"),
            "case {host:?}: expected the endpoint the call reached, got {reported:?}"
        );
    }
}
