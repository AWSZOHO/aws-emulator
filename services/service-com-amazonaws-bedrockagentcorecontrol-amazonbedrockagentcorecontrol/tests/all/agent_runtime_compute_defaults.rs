// SPDX-License-Identifier: CC0-1.0

//! The COMPUTE an agent runtime reports is the caller's request COMPLETED BY the service's
//! own defaults — driven end to end over the wire path (a `restJson1` request through the
//! multi-service router into the mounted service), so what is asserted is what a client
//! sees.
//!
//! THE RULE UNDER TEST: `GetAgentRuntimeResponse` reports `cpuConfigurations`,
//! `metadataConfiguration` and `platformVersion` while `CreateAgentRuntimeRequest` declares
//! no `metadataConfiguration` at all and leaves the other two optional
//! (`smithy_query(query="operation",operation="CreateAgentRuntime,UpdateAgentRuntime,\
//! GetAgentRuntime",model_path="services/\
//! service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/\
//! com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`), so a
//! compute member a write does not name is stored as the value the SERVICE resolves for it
//! and reported by every later read of that version; a member the write DOES name is
//! reported as the caller set it. The managed compute the runtime runs on is named by no
//! member of any operation, so every stored version reports the service's own.
//!
//! The rows span what the rule generalises over: which compute member the write names (none,
//! each one on its own, all of them), which value it names for it (each `architecture` the
//! enum publishes, a platform version of the caller's own, MMDSv2 switched off), whether the
//! list it names is empty, and whether the write is the create or the update — each of which
//! stores a whole configuration as a version of its own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRole";

/// How long a row waits for a clock-owed transition before giving up, and how long it waits
/// between two looks. Generous: a row waits for the CONDITION, so it finishes as soon as the
/// transition is due, and the deadline only catches one that never comes.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The status a runtime reports once the clock has owed it its transition.
const READY: &str = "READY";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service: what the router routes on, and what the
/// handlers read the ARN Region from.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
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

/// A container artifact whose URI satisfies `RuntimeContainerUri`'s ECR pattern.
fn container_artifact() -> Value {
    json!({"containerConfiguration": {
        "containerUri": "public.ecr.aws/agentcore/demo:v1"
    }})
}

/// `PUT /runtimes/` carrying `extra` beside the three `@required` members, answering with
/// the `agentRuntimeId` it minted.
async fn create(router: &MultiServiceRouter, case: &str, name: &str, extra: &Value) -> String {
    let mut body = json!({
        "agentRuntimeName": name,
        "agentRuntimeArtifact": container_artifact(),
        "roleArn": ROLE_ARN,
    });
    for (member, value) in extra.as_object().into_iter().flatten() {
        body[member] = value.clone();
    }
    let (status, created) = send(router, "PUT", "/runtimes/", Some(&body)).await;
    assert_eq!(
        status, 202,
        "case {case:?}: the create is served, got {status} with {created}"
    );
    created["agentRuntimeId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports an agentRuntimeId, got {created}"))
        .to_string()
}

/// `GET /runtimes/{id}/`.
async fn read(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = send(router, "GET", &format!("/runtimes/{id}/"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the stored runtime reads back, got {status} with {body}"
    );
    body
}

/// Read the runtime until the clock has owed it `READY`, so an update is not refused for a
/// change still in flight. Waits for the CONDITION, never for a fixed time.
async fn read_until_ready(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = read(router, case, id).await;
        if body["status"] == json!(READY) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the runtime never reached {READY}, last answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One write's row: what it carries beyond the `@required` members, and what every read of
/// the stored version must then report for each compute member.
struct Row {
    case: &'static str,
    name: &'static str,
    extra: fn() -> Value,
    expected: fn() -> Vec<(&'static str, Value)>,
}

/// The compute members every row is held to: the ones a read reports whether or not the
/// write named them. An expectation of `Value::Null` is "reported by nothing".
const COMPUTE_MEMBERS: [&str; 4] = [
    "cpuConfigurations",
    "metadataConfiguration",
    "platformVersion",
    "managedComputeConfiguration",
];

/// The rows, shared by the create and the update: each write stores a whole configuration as
/// a version of its own, so the same request members resolve the same way through both.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a write naming no compute member at all",
            name: "defaulted_agent",
            extra: || json!({}),
            expected: || {
                vec![
                    ("cpuConfigurations", json!([{"architecture": "ARM64"}])),
                    ("metadataConfiguration", json!({"requireMMDSV2": true})),
                    ("platformVersion", json!("V1")),
                    ("managedComputeConfiguration", json!({"version": "V1"})),
                ]
            },
        },
        Row {
            case: "a write naming the other architecture the enum publishes",
            name: "x86_agent",
            extra: || {
                json!({
                    "cpuConfigurations": [{"architecture": "X86_64"}],
                    "platformVersion": "V2",
                })
            },
            expected: || {
                vec![
                    ("cpuConfigurations", json!([{"architecture": "X86_64"}])),
                    // Still the service's: a write that names the architecture names no
                    // metadata configuration.
                    ("metadataConfiguration", json!({"requireMMDSV2": true})),
                    ("platformVersion", json!("V2")),
                    ("managedComputeConfiguration", json!({"version": "V1"})),
                ]
            },
        },
        Row {
            case: "a write naming a platform version of its own and nothing else",
            name: "platformed_agent",
            extra: || json!({"platformVersion": "V2"}),
            expected: || {
                vec![
                    ("cpuConfigurations", json!([{"architecture": "ARM64"}])),
                    ("metadataConfiguration", json!({"requireMMDSV2": true})),
                    ("platformVersion", json!("V2")),
                    ("managedComputeConfiguration", json!({"version": "V1"})),
                ]
            },
        },
        Row {
            case: "a write naming an EMPTY cpu list, which is the caller's own",
            name: "unconfigured_agent",
            extra: || json!({"cpuConfigurations": []}),
            expected: || {
                vec![
                    // An empty list carries no configuration to report, so the read reports
                    // none rather than the one the service resolves for a write that named
                    // the member nowhere.
                    ("cpuConfigurations", Value::Null),
                    ("metadataConfiguration", json!({"requireMMDSV2": true})),
                    ("platformVersion", json!("V1")),
                    ("managedComputeConfiguration", json!({"version": "V1"})),
                ]
            },
        },
    ]
}

/// RULE: a compute member a CREATE does not name is reported as the value the service
/// resolves for it, and one the create names is reported as the caller set it.
#[tokio::test]
async fn a_created_runtime_reports_the_compute_the_service_resolved() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let id = create(&router, case, row.name, &(row.extra)()).await;
        let stored = read(&router, case, &id).await;

        for (member, expected) in (row.expected)() {
            assert_eq!(
                stored.get(member).cloned().unwrap_or(Value::Null),
                expected,
                "case {case:?}: expected {member} to read back as {expected}, got {stored}"
            );
        }
    }
}

/// RULE: the same for an UPDATE, which publishes a whole configuration as the next version —
/// so a member it does not name is resolved for that version too, rather than carried over
/// or dropped.
#[tokio::test]
async fn an_updated_runtime_reports_the_compute_the_service_resolved() {
    for row in rows() {
        let case = row.case;
        let router = router();
        // The runtime starts life with compute of its own, so what the update's version
        // reports cannot be the create's values leaking through.
        let id = create(
            &router,
            case,
            row.name,
            &json!({
                "cpuConfigurations": [{"architecture": "X86_64"}],
                "platformVersion": "V9",
            }),
        )
        .await;
        read_until_ready(&router, case, &id).await;

        let mut body = json!({
            "agentRuntimeArtifact": container_artifact(),
            "roleArn": ROLE_ARN,
        });
        for (member, value) in (row.extra)().as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
        let (status, updated) =
            send(&router, "PUT", &format!("/runtimes/{id}/"), Some(&body)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: the update is served, got {status} with {updated}"
        );

        let stored = read(&router, case, &id).await;
        assert_eq!(
            stored["agentRuntimeVersion"],
            json!("2"),
            "case {case:?}: the read reports the version the update published, got {stored}"
        );
        for (member, expected) in (row.expected)() {
            assert_eq!(
                stored.get(member).cloned().unwrap_or(Value::Null),
                expected,
                "case {case:?}: expected {member} to read back as {expected}, got {stored}"
            );
        }
    }
}

/// RULE: a caller who switches MMDSv2 OFF keeps it off — the default completes a request
/// that named no metadata configuration, it does not overwrite one that did.
#[tokio::test]
async fn a_runtime_keeps_the_metadata_configuration_an_update_named() {
    let case = "MMDSv2 switched off by the caller";
    let router = router();
    let id = create(&router, case, "metadata_agent", &json!({})).await;
    read_until_ready(&router, case, &id).await;

    let (status, updated) = send(
        &router,
        "PUT",
        &format!("/runtimes/{id}/"),
        Some(&json!({
            "agentRuntimeArtifact": container_artifact(),
            "roleArn": ROLE_ARN,
            "metadataConfiguration": {"requireMMDSV2": false},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: the update is served, got {status} with {updated}"
    );

    let stored = read(&router, case, &id).await;
    assert_eq!(
        stored["metadataConfiguration"],
        json!({"requireMMDSV2": false}),
        "case {case:?}: the caller's metadata configuration is what the read reports, got \
         {stored}"
    );
    // The version the create published is readable at its own number, with the
    // configuration THAT write resolved.
    let (status, first) = send(
        &router,
        "GET",
        &format!("/runtimes/{id}/?version=1"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: version 1 reads back, got {status} with {first}"
    );
    assert_eq!(
        first["metadataConfiguration"],
        json!({"requireMMDSV2": true}),
        "case {case:?}: the version the create published keeps the configuration that write \
         resolved, got {first}"
    );
}

/// RULE: every member the compute rule covers is reported by the read of a runtime created
/// with none of them — the one answer a client reads them all off.
#[tokio::test]
async fn every_compute_member_is_reported_by_one_read() {
    let case = "a runtime created with no compute member";
    let router = router();
    let id = create(&router, case, "complete_agent", &json!({})).await;
    let stored = read(&router, case, &id).await;

    for member in COMPUTE_MEMBERS {
        assert!(
            stored.get(member).is_some_and(|value| !value.is_null()),
            "case {case:?}: expected the read to report {member}, got {stored}"
        );
    }
}
