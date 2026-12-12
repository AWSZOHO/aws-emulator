// SPDX-License-Identifier: CC0-1.0

//! The VERSIONS a harness publishes, and what a request naming one of them gets — driven end
//! to end over the wire path (a `restJson1` request through the multi-service router into the
//! mounted service), so what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST, read off the model rather than off any one recorded request: a
//! harness KEEPS every version it publishes — the create publishes the first and each served
//! update the next — so a request naming one of those numbers is answered FROM that version.
//! `GetHarness`'s `harnessVersion` reports the harness as the publish of that version stored
//! it, `ListHarnessVersions` reports one summary per published version in ascending order,
//! and an endpoint's `targetVersion` pins the endpoint to any published version and then
//! serves it. A number the harness never published is no version of it: named as the read's
//! `@httpQuery` it is the modelled `ResourceNotFoundException` (404), and named as a request
//! MEMBER of an endpoint — where the harness itself is there and only the version is not — it
//! is the modelled `ValidationException` (400), naming the version asked for and the harness
//! it was asked of.
//!
//! Sources: `smithy_query(query="operation",operation="GetHarness,UpdateHarness,\
//! ListHarnessVersions,CreateHarnessEndpoint,UpdateHarnessEndpoint,GetHarnessEndpoint",\
//! model_path="services/\
//! service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/\
//! com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")` for the
//! routes, the success statuses, the members and the errors, and
//! `smithy_query(query="shape",shape="Harness,HarnessVersion,HarnessVersionSummary,\
//! HarnessEndpoint,HarnessStatus")` for the members, the version grammar and the status
//! values asserted below.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/HarnessRole";

/// How long a row waits for a clock-owed transition before giving up, and how long it waits
/// between two looks. Generous: a row waits for the CONDITION, so it finishes as soon as the
/// transition is due and the deadline only catches one that never comes.
const READY_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The settled `HarnessEndpointStatus` this emulator drives an endpoint to.
const READY: &str = "READY";

/// Every `HarnessStatus` value (`smithy_query shape=HarnessStatus`).
const HARNESS_STATUS_VALUES: [&str; 7] = [
    "CREATING",
    "CREATE_FAILED",
    "UPDATING",
    "UPDATE_FAILED",
    "READY",
    "DELETING",
    "DELETE_FAILED",
];

/// The highest version `HarnessVersion`'s pattern `^([1-9][0-9]{0,4})$` admits, and the first
/// number past it — which that pattern itself refuses.
const HIGHEST_VERSION: &str = "99999";
const PAST_HIGHEST_VERSION: &str = "100000";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service: what the router routes on, and what the
/// handlers read the ARN region from.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the status, the `x-amzn-errortype` header and the parsed body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Answer {
        status: response.status().as_u16(),
        code,
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The member at `pointer`, or `Value::Null` when the body carries none.
fn at(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// The member at `pointer` as a string, empty when the body carries none.
fn text(body: &Value, pointer: &str) -> String {
    at(body, pointer).as_str().unwrap_or_default().to_string()
}

/// A `CreateHarness` body: the two `@required` members plus whatever the row configures.
fn harness_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "harnessName": name,
        "executionRoleArn": ROLE_ARN,
        "model": {"bedrockModelConfig": {"modelId": "amazon.nova-pro-v1:0"}},
    });
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            body[key] = value;
        }
    }
    body
}

/// Create one harness and hand back its `harnessId` and the `harness` the create reported.
async fn create(router: &MultiServiceRouter, name: &str, extra: Value) -> (String, Value) {
    let answer = send(router, "POST", "/harnesses", Some(&harness_body(name, extra))).await;
    assert_eq!(
        answer.status, 201,
        "setup: creating {name:?} must succeed for this suite to say anything, got {} with {}",
        answer.status, answer.body
    );
    let harness = at(&answer.body, "/harness");
    (text(&harness, "/harnessId"), harness)
}

/// `PATCH /harnesses/{harnessId}` — the route the model binds `UpdateHarness` at. Hands back
/// the version the served update published.
async fn publish(router: &MultiServiceRouter, id: &str, body: &Value) -> String {
    let answer = send(router, "PATCH", &format!("/harnesses/{id}"), Some(body)).await;
    assert_eq!(
        answer.status, 200,
        "setup: the update must be served for this suite to say anything, got {} with {}",
        answer.status, answer.body
    );
    text(&answer.body, "/harness/harnessVersion")
}

/// `GET /harnesses/{harnessId}{query}` — the route the model binds `GetHarness` at.
async fn read(router: &MultiServiceRouter, id: &str, query: &str) -> Answer {
    send(router, "GET", &format!("/harnesses/{id}{query}"), None).await
}

/// `GET /harnesses/{harnessId}/versions` — the route the model binds `ListHarnessVersions`
/// at.
async fn list_versions(router: &MultiServiceRouter, id: &str) -> Answer {
    send(router, "GET", &format!("/harnesses/{id}/versions"), None).await
}

/// `POST /harnesses/{harnessId}/endpoints` — the route the model binds
/// `CreateHarnessEndpoint` at.
async fn create_endpoint(router: &MultiServiceRouter, id: &str, body: &Value) -> Answer {
    send(
        router,
        "POST",
        &format!("/harnesses/{id}/endpoints"),
        Some(body),
    )
    .await
}

/// `GET /harnesses/{harnessId}/endpoints/{endpointName}`.
async fn read_endpoint(router: &MultiServiceRouter, id: &str, name: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/harnesses/{id}/endpoints/{name}"),
        None,
    )
    .await
}

/// `PATCH /harnesses/{harnessId}/endpoints/{endpointName}`.
async fn update_endpoint(
    router: &MultiServiceRouter,
    id: &str,
    name: &str,
    body: &Value,
) -> Answer {
    send(
        router,
        "PATCH",
        &format!("/harnesses/{id}/endpoints/{name}"),
        Some(body),
    )
    .await
}

/// Read the endpoint again until it reports `READY`, or a generous deadline passes, and hand
/// back the `endpoint` the last look saw.
///
/// What is waited for is the CONDITION the clock makes true — the transition the create owes
/// the endpoint — never an elapsed time, so nothing here sleeps for a span and then asserts.
async fn endpoint_until_ready(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    name: &str,
) -> Value {
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let answer = read_endpoint(router, id, name).await;
        let endpoint = at(&answer.body, "/endpoint");
        if text(&endpoint, "/status") == READY {
            return endpoint;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for the endpoint {name:?} to reach {READY}; last \
             saw {endpoint}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A read pinned with `harnessVersion` reports the harness as the publish of THAT version
/// stored it, while the identity the harness is addressed by stays the same across every
/// version.
///
/// The rows span the versions a harness holds after three publishes — the first, one in the
/// middle, the one it holds now, and no version named at all, which is that same latest one —
/// because the rule is about which publish answers, not about how many there are.
#[tokio::test]
async fn a_pinned_read_reports_the_version_that_publish_stored() {
    let router = router();
    let (id, created) = create(
        &router,
        "pinnedHarness",
        json!({"maxTokens": 100, "systemPrompt": [{"text": "the first prompt"}]}),
    )
    .await;

    // Each publish stores a configuration of its own, so a row that reads the wrong version
    // cannot pass by accident.
    let second = publish(
        &router,
        &id,
        &json!({"maxTokens": 200, "systemPrompt": [{"text": "the second prompt"}]}),
    )
    .await;
    let third = publish(
        &router,
        &id,
        &json!({"maxTokens": 300, "systemPrompt": [{"text": "the third prompt"}]}),
    )
    .await;
    assert_eq!(
        (second.as_str(), third.as_str()),
        ("2", "3"),
        "setup: each served update publishes the next version, got {second:?} and {third:?}"
    );

    // (case, the query the read carries, the version owed, the maxTokens that publish stored,
    //  the prompt it stored)
    let rows: Vec<(&str, &str, &str, i64, &str)> = vec![
        (
            "the first version, superseded twice",
            "?harnessVersion=1",
            "1",
            100,
            "the first prompt",
        ),
        (
            "a version in the middle",
            "?harnessVersion=2",
            "2",
            200,
            "the second prompt",
        ),
        (
            "the version the harness holds now",
            "?harnessVersion=3",
            "3",
            300,
            "the third prompt",
        ),
        (
            "no version named, which is the latest",
            "",
            "3",
            300,
            "the third prompt",
        ),
    ];

    for (case, query, version, max_tokens, prompt) in rows {
        let answer = read(&router, &id, query).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a version the harness published reads back, got {} {:?} with {}",
            answer.status, answer.code, answer.body
        );
        let harness = at(&answer.body, "/harness");
        assert_eq!(
            text(&harness, "/harnessVersion"),
            version,
            "case {case:?}: the read reports the version it was pinned to, got {harness}"
        );
        assert_eq!(
            at(&harness, "/maxTokens"),
            json!(max_tokens),
            "case {case:?}: the read reports the maxTokens that publish stored, got {harness}"
        );
        assert_eq!(
            text(&harness, "/systemPrompt/0/text"),
            prompt,
            "case {case:?}: the read reports the systemPrompt that publish stored, got {harness}"
        );
        // The identity is the harness's own, so pinning a version changes none of it.
        for member in ["harnessId", "harnessName", "arn", "createdAt", "executionRoleArn"] {
            assert_eq!(
                at(&harness, &format!("/{member}")),
                at(&created, &format!("/{member}")),
                "case {case:?}: the {member} of a pinned read is the harness's own, got {harness}"
            );
        }
        let status = text(&harness, "/status");
        assert!(
            HARNESS_STATUS_VALUES.contains(&status.as_str()),
            "case {case:?}: the status is a HarnessStatus value, got {status:?}"
        );
    }
}

/// A number the harness never published is no version of it: the read is the modelled 404 in
/// the harness family's own sentence, and the version it DOES hold still reads.
///
/// The rows span the shape of the number asked for: the next one nothing published, one well
/// past that, the highest the modelled pattern admits, and — refused by that pattern rather
/// than by the store — one past the pattern's bound and zero.
#[tokio::test]
async fn a_number_the_harness_never_published_is_no_version_of_it() {
    let router = router();
    let (id, _) = create(&router, "unpublishedVersions", json!({})).await;
    let second = publish(&router, &id, &json!({"maxTokens": 16})).await;
    assert_eq!(
        second, "2",
        "setup: the harness publishes a second version, got {second:?}"
    );

    // (case, the version asked for, the status owed, the errortype owed)
    let rows: Vec<(&str, &str, u16, &str)> = vec![
        (
            "the next number nothing published",
            "3",
            404,
            "ResourceNotFoundException",
        ),
        (
            "a number well past every publish",
            "9",
            404,
            "ResourceNotFoundException",
        ),
        (
            "the highest number the pattern admits",
            HIGHEST_VERSION,
            404,
            "ResourceNotFoundException",
        ),
        (
            "one past that bound, which the @pattern itself refuses",
            PAST_HIGHEST_VERSION,
            400,
            "ValidationException",
        ),
        (
            "zero, which the @pattern itself refuses",
            "0",
            400,
            "ValidationException",
        ),
    ];

    for (case, version, status, code) in rows {
        let answer = read(&router, &id, &format!("?harnessVersion={version}")).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code:?} for harnessVersion {version:?}, got \
             {} {:?} with {}",
            answer.status,
            answer.code,
            answer.body
        );
        if code == "ResourceNotFoundException" {
            assert_eq!(
                at(&answer.body, "/message"),
                json!(format!("Agent with name {id} not found.")),
                "case {case:?}: the refusal names the identifier the request carried, got {}",
                answer.body
            );
        }
    }

    // The versions the harness DOES hold still read, so each row above refuses the number it
    // named rather than the query parameter.
    for version in ["1", "2"] {
        let held = read(&router, &id, &format!("?harnessVersion={version}")).await;
        assert_eq!(
            (held.status, text(&held.body, "/harness/harnessVersion")),
            (200, version.to_string()),
            "case \"a version the harness published\": expected version {version:?}, got {} with \
             {}",
            held.status,
            held.body
        );
    }
}

/// A listing of versions reports one summary per version the harness published, in ascending
/// version order.
///
/// The rows differ along how many publishes the harness has behind it — just the create, one
/// update, and several — because the rule is one summary per PUBLISHED version, whatever the
/// count.
#[tokio::test]
async fn every_published_version_is_listed_in_ascending_order() {
    let router = router();

    // (case, harnessName, how many versions the harness publishes)
    let rows: Vec<(&str, &str, usize)> = vec![
        ("the create alone", "listedOnce", 1),
        ("the create and one update", "listedTwice", 2),
        ("the create and four updates", "listedFiveTimes", 5),
    ];

    for (case, name, publishes) in rows {
        let (id, _) = create(&router, name, json!({"maxTokens": 8})).await;
        for publish_index in 2..=publishes {
            let published = publish(
                &router,
                &id,
                &json!({"maxTokens": i64::try_from(publish_index).unwrap_or_default() * 8}),
            )
            .await;
            assert_eq!(
                published,
                publish_index.to_string(),
                "case {case:?}: publish {publish_index} carries its own version, got \
                 {published:?}"
            );
        }

        let answer = list_versions(&router, &id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: listing the versions of a stored harness is HTTP 200, got {} with {}",
            answer.status, answer.body
        );
        let listed: Vec<String> = at(&answer.body, "/harnessVersions")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|summary| text(summary, "/harnessVersion"))
            .collect();
        let expected: Vec<String> = (1..=publishes).map(|version| version.to_string()).collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: the listing reports every published version in ascending order, got \
             {}",
            answer.body
        );
        for summary in at(&answer.body, "/harnessVersions")
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            assert_eq!(
                text(&summary, "/harnessId"),
                id,
                "case {case:?}: every summary is the addressed harness's, got {summary}"
            );
        }
    }
}

/// An endpoint pins ANY version the harness published — not only the one it holds now — and
/// once the clock owes it `READY` it serves exactly that version.
///
/// The rows span which published version the create names: the oldest (superseded twice), one
/// in the middle, the current one, and none at all, which pins the version the harness holds.
#[tokio::test]
async fn an_endpoint_pins_any_published_version_and_serves_it() {
    let router = router();
    let (id, _) = create(&router, "endpointPinHarness", json!({"maxTokens": 100})).await;
    publish(&router, &id, &json!({"maxTokens": 200})).await;
    publish(&router, &id, &json!({"maxTokens": 300})).await;

    // (case, the targetVersion the create names, the version the endpoint owes)
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        ("the first version, superseded twice", Some("1"), "1"),
        ("a version in the middle", Some("2"), "2"),
        ("the version the harness holds now", Some("3"), "3"),
        ("no targetVersion named", None, "3"),
    ];

    for (index, (case, target_version, version)) in rows.into_iter().enumerate() {
        let name = format!("pinned{index}");
        let mut body = json!({"endpointName": name});
        if let Some(target_version) = target_version {
            body["targetVersion"] = json!(target_version);
        }
        let created = create_endpoint(&router, &id, &body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: an endpoint onto a published version is created, got {} {:?} with {}",
            created.status, created.code, created.body
        );
        assert_eq!(
            text(&created.body, "/endpoint/targetVersion"),
            version,
            "case {case:?}: the create reports the version it pinned, got {}",
            created.body
        );
        assert_eq!(
            at(&created.body, "/endpoint/liveVersion"),
            Value::Null,
            "case {case:?}: nothing is served behind the name until the endpoint settles, got {}",
            created.body
        );

        // The round trip: the read reports the version the create persisted.
        let got = read_endpoint(&router, &id, &name).await;
        assert_eq!(
            (got.status, text(&got.body, "/endpoint/targetVersion")),
            (200, version.to_string()),
            "case {case:?}: the read reports the pinned version, got {} with {}",
            got.status,
            got.body
        );

        let settled = endpoint_until_ready(&router, case, &id, &name).await;
        assert_eq!(
            text(&settled, "/liveVersion"),
            version,
            "case {case:?}: a settled endpoint serves the version it points at, got {settled}"
        );
    }
}

/// An endpoint cannot be pointed at a version the harness never published: the create and the
/// update are each the modelled 400 naming that version and the harness, and neither writes
/// anything.
///
/// The rows span the number asked for: the next one nothing published, one well past that,
/// and the highest the modelled pattern admits.
#[tokio::test]
async fn an_endpoint_cannot_pin_a_version_the_harness_never_published() {
    let router = router();
    let (id, _) = create(&router, "endpointPinRefusals", json!({})).await;
    publish(&router, &id, &json!({"maxTokens": 24})).await;

    for (case, version) in [
        ("the next number nothing published", "3"),
        ("a number well past every publish", "9"),
        ("the highest number the pattern admits", HIGHEST_VERSION),
    ] {
        let name = format!("unpinnable{version}");
        let answer = create_endpoint(
            &router,
            &id,
            &json!({"endpointName": name, "targetVersion": version}),
        )
        .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled 400 for targetVersion {version:?}, got {} {:?} \
             with {}",
            answer.status,
            answer.code,
            answer.body
        );
        assert_eq!(
            at(&answer.body, "/message"),
            json!(format!("Version {version} not found for harness {id}.")),
            "case {case:?}: the refusal names the version and the harness, got {}",
            answer.body
        );
        let absent = read_endpoint(&router, &id, &name).await;
        assert_eq!(
            absent.status, 404,
            "case {case:?}: the refused create persisted no endpoint, got {} with {}",
            absent.status, absent.body
        );
    }

    // The same rule on the UPDATE of an endpoint: it is refused in that same sentence, and
    // the endpoint keeps serving the version it was pinned to.
    let created = create_endpoint(
        &router,
        &id,
        &json!({"endpointName": "pinnedToTheFirst", "targetVersion": "1"}),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the endpoint must be created for the update rows to say anything, got {} with {}",
        created.status, created.body
    );

    let refused = update_endpoint(
        &router,
        &id,
        "pinnedToTheFirst",
        &json!({"targetVersion": "9"}),
    )
    .await;
    assert_eq!(
        (refused.status, refused.code.as_str()),
        (400, "ValidationException"),
        "case \"an update onto a version nothing published\": expected the modelled 400, got {} \
         {:?} with {}",
        refused.status,
        refused.code,
        refused.body
    );
    assert_eq!(
        at(&refused.body, "/message"),
        json!(format!("Version 9 not found for harness {id}.")),
        "case \"an update onto a version nothing published\": the refusal names the version and \
         the harness, got {}",
        refused.body
    );
    let unchanged = read_endpoint(&router, &id, "pinnedToTheFirst").await;
    assert_eq!(
        text(&unchanged.body, "/endpoint/targetVersion"),
        "1",
        "case \"an update onto a version nothing published\": the refused update moved nothing, \
         got {}",
        unchanged.body
    );

    // A version the harness DID publish is accepted, so the refusals above are about the
    // number asked for rather than about the update. The shift is asked for once the endpoint
    // has settled, because a change asked of one in flight is the modelled conflict.
    endpoint_until_ready(
        &router,
        "an update onto a published version",
        &id,
        "pinnedToTheFirst",
    )
    .await;
    let served = update_endpoint(
        &router,
        &id,
        "pinnedToTheFirst",
        &json!({"targetVersion": "2"}),
    )
    .await;
    assert_eq!(
        (served.status, text(&served.body, "/endpoint/targetVersion")),
        (200, "2".to_string()),
        "case \"an update onto a published version\": expected the shift to be accepted, got {} \
         with {}",
        served.status,
        served.body
    );
}
