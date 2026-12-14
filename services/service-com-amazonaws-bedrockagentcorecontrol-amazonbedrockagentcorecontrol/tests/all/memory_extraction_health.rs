// SPDX-License-Identifier: CC0-1.0

//! The extraction health every answer carrying a memory reports — end to end over HTTP.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers all run, against the one shared engine — so what a
//! create wrote is what the later read reports.
//!
//! The rule under test: every answer that carries a `Memory` reports that memory's extraction
//! health, and the health of each strategy it lists, as a structure whose
//! `failedMemoryExtractionJobCount` is the number of extraction jobs that have failed — `0`
//! while none has, and never an absent member, so a client can tell "healthy, zero failures"
//! from "the service reported no health at all". The memory's own count is the total over the
//! strategies it holds, so the two levels cannot disagree.
//!
//! The model declares the member on neither `Memory` nor `MemoryStrategy`
//! (`smithy_query(query="shape",shape="Memory,MemoryStrategy")`), so it is recorded behaviour
//! and its wire form is `src/ops/types/memory_extraction_health.rs`'s.
//!
//! The rows differ along how many strategies the memory holds and of which kind, along how
//! they got there (minted by the create, added by an update), and along which operation
//! answered — because the rule is about every answer that carries a memory, not about one of
//! them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the tests sign for.
const REGION: &str = "us-east-1";

/// The health a memory nothing has failed for reports, at both levels.
fn healthy() -> Value {
    json!({"failedMemoryExtractionJobCount": 0})
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service: what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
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

/// `CreateMemory`: `POST /memories/create`.
async fn create_memory(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    send(router, "POST", "/memories/create", Some(body)).await
}

/// `UpdateMemory`: `PUT /memories/{memoryId}/update`.
async fn update_memory(router: &MultiServiceRouter, id: &str, body: &Value) -> (u16, Value) {
    send(router, "PUT", &format!("/memories/{id}/update"), Some(body)).await
}

/// `GetMemory`: `GET /memories/{memoryId}/details`.
async fn get_memory(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(router, "GET", &format!("/memories/{id}/details"), None).await
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The strategies a memory reports, in the order it reports them.
fn strategies(memory: &Value) -> Vec<Value> {
    memory["strategies"].as_array().cloned().unwrap_or_default()
}

/// Read the memory until it reports `ACTIVE` — the transition the clock owes a create — or
/// fail once a generous deadline passes. The loop waits for the CONDITION and not for a span.
async fn read_until_active(router: &MultiServiceRouter, case: &str, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (status, body) = get_memory(router, id).await;
        if status == 200 && text(&body["memory"], "status") == "ACTIVE" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the memory never reached ACTIVE, last answer {status} ({body})"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The memory, and each strategy it lists, reports a zero failure count.
fn assert_healthy(case: &str, answered_by: &str, memory: &Value, strategies_held: usize) {
    assert_eq!(
        memory["extractionHealth"],
        healthy(),
        "case {case:?}: {answered_by} must report the memory's extraction health, got {memory}"
    );
    let listed = strategies(memory);
    assert_eq!(
        listed.len(),
        strategies_held,
        "case {case:?}: {answered_by} must list {strategies_held} strategies, got {memory}"
    );
    for strategy in listed {
        assert_eq!(
            strategy["extractionHealth"],
            healthy(),
            "case {case:?}: {answered_by} must report the extraction health of strategy {}, \
             got {strategy}",
            text(&strategy, "strategyId")
        );
    }
}

/// One memory configuration: the strategies the create mints and the strategies an update
/// adds afterwards.
struct Row {
    case: &'static str,
    created_with: Vec<Value>,
    added_by_update: Vec<Value>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a memory with no strategy at all",
            created_with: vec![],
            added_by_update: vec![],
        },
        Row {
            case: "a memory with one strategy the create minted",
            created_with: vec![json!({"semanticMemoryStrategy": {"name": "facts"}})],
            added_by_update: vec![],
        },
        Row {
            case: "a memory with three strategies of three kinds",
            created_with: vec![
                json!({"semanticMemoryStrategy": {"name": "facts"}}),
                json!({"summaryMemoryStrategy": {"name": "digest"}}),
                json!({"userPreferenceMemoryStrategy": {"name": "preferences"}}),
            ],
            added_by_update: vec![],
        },
        Row {
            case: "a memory whose only strategy an update added",
            created_with: vec![],
            added_by_update: vec![json!({"episodicMemoryStrategy": {"name": "episodes"}})],
        },
        Row {
            case: "a memory an update added a second strategy to",
            created_with: vec![json!({"semanticMemoryStrategy": {"name": "facts"}})],
            added_by_update: vec![json!({"summaryMemoryStrategy": {"name": "digest"}})],
        },
    ]
}

/// Every answer that carries a memory reports extraction health, on the memory and on each
/// strategy it lists.
#[tokio::test]
async fn every_answer_carrying_a_memory_reports_its_extraction_health() {
    let router = router();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let mut create = json!({
            "name": format!("health{index}"),
            "eventExpiryDuration": 30,
        });
        if !row.created_with.is_empty() {
            create["memoryStrategies"] = Value::Array(row.created_with.clone());
        }

        let (status, created) = create_memory(&router, &create).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from CreateMemory, got {status} ({created})"
        );
        assert_healthy(
            case,
            "the create's own answer",
            &created["memory"],
            row.created_with.len(),
        );
        let id = text(&created["memory"], "id");

        // A read inside the span the clock still owes the memory reports the same health as
        // one after it.
        let (status, creating) = get_memory(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetMemory, got {status} ({creating})"
        );
        assert_healthy(
            case,
            "a read inside the CREATING span",
            &creating["memory"],
            row.created_with.len(),
        );

        read_until_active(&router, case, &id).await;
        let held = row.created_with.len() + row.added_by_update.len();
        if !row.added_by_update.is_empty() {
            let (status, updated) = update_memory(
                &router,
                &id,
                &json!({"memoryStrategies": {"addMemoryStrategies": row.added_by_update.clone()}}),
            )
            .await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected HTTP 202 from UpdateMemory, got {status} ({updated})"
            );
            assert_healthy(case, "the update's own answer", &updated["memory"], held);
        }

        let (status, fetched) = get_memory(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetMemory, got {status} ({fetched})"
        );
        assert_healthy(case, "a later read", &fetched["memory"], held);
    }
}

/// An update that touches no strategy still reports health, and a strategy a removal has
/// settled is counted by neither level afterwards.
#[tokio::test]
async fn extraction_health_follows_the_strategies_the_memory_still_holds() {
    let router = router();
    let case = "a memory whose second strategy is removed";

    let (status, created) = create_memory(
        &router,
        &json!({
            "name": "healthRemoval",
            "eventExpiryDuration": 30,
            "memoryStrategies": [
                {"semanticMemoryStrategy": {"name": "facts"}},
                {"summaryMemoryStrategy": {"name": "digest"}}
            ]
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: expected HTTP 202 from CreateMemory, got {status} ({created})"
    );
    let id = text(&created["memory"], "id");
    read_until_active(&router, case, &id).await;

    let (status, before) = get_memory(&router, &id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetMemory, got {status} ({before})"
    );
    assert_healthy(case, "the read before the removal", &before["memory"], 2);
    let digest = strategies(&before["memory"])
        .into_iter()
        .find(|strategy| text(strategy, "name") == "digest")
        .map(|strategy| text(&strategy, "strategyId"))
        .unwrap_or_default();
    assert!(
        !digest.is_empty(),
        "case {case:?}: the memory must list the strategy the removal names, got {before}"
    );

    let (status, updated) = update_memory(
        &router,
        &id,
        &json!({"memoryStrategies": {"deleteMemoryStrategies": [
            {"memoryStrategyId": digest}
        ]}}),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from UpdateMemory, got {status} ({updated})"
    );
    // The removal is under way, so the strategy is still listed — and still reports its own
    // health, like every other strategy a read lists.
    assert_healthy(case, "the update's own answer", &updated["memory"], 2);

    // Once the clock owes the removal, one strategy is left and both levels agree on it.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (status, fetched) = get_memory(&router, &id).await;
        if status == 200 && strategies(&fetched["memory"]).len() == 1 {
            assert_healthy(case, "the read after the removal", &fetched["memory"], 1);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the removed strategy was still listed, last answer {status} \
             ({fetched})"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
