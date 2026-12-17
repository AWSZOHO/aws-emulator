// SPDX-License-Identifier: CC0-1.0

//! What a POLICY resource reports in `statusReasons`.
//!
//! The rule under test, one sentence: a policy resource reports in
//! `statusReasons` the caller-requested change it is in the MIDDLE of — the
//! deletion while it reports `DELETING`, the modification while it reports
//! `UPDATING` — and nothing for a status that is not one of those, because a
//! resource at rest has failed in no way and so carries no reason beside the
//! status itself (`Policy$statusReasons` is "additional information about the
//! policy status", `smithy_query shape=Policy`).
//!
//! The rows span what the rule generalises over: which resource of the plane is
//! in the status (a policy and the engine that holds it), which call put it
//! there (the create, the update, the delete, and the clock's own transition
//! back to rest), and which answer reports it (the mutation's own envelope and
//! the read that follows it).
//!
//! Each test drives the service the way the router does: an `http::Request`
//! through [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`),
//! the boundary constraint walk and the handlers are exercised over the one
//! shared engine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// How long a row waits for a clock-owed transition before it gives up. It only bounds a
/// hang, so it is generous: a loaded host still passes.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll loop waits before looking again. Never asserted on.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The two sentences this plane states a caller-requested change in flight with. Fixed
/// text: neither depends on which resource the caller asked to change.
const UPDATE_INITIATED_REASON: &str = "Update initiated by user";
const DELETION_INITIATED_REASON: &str = "Deletion initiated by user";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A Cedar definition: `CedarPolicy$statement` is 35..10000 characters and its resource
/// position is CONSTRAINED to a resource type, which a policy of this plane has to
/// constrain (`smithy_query shape=CedarPolicy`).
fn cedar_definition(action: &str) -> Value {
    json!({"cedar": {
        "statement": format!(
            "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
        ),
    }})
}

/// The `statusReasons` and the `status` an answer reports, as the pair a row asserts on.
fn status_and_reasons(body: &Value) -> (String, Vec<String>) {
    let reasons = body
        .get("statusReasons")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    (text(body, "status"), reasons)
}

/// Look again until the resource `read` addresses reports `ACTIVE`, which is what a caller
/// polling the status field does, and answer that read.
async fn poll_until_active<F, Fut>(case: &str, read: F) -> Answer
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Answer>,
{
    let started = Instant::now();
    loop {
        let answer = read().await;
        if answer.status == 200 && text(&answer.body, "status") == "ACTIVE" {
            return answer;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the resource never reached ACTIVE, last answer {} ({})",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A policy reports the change in flight while it is in it, and nothing once the clock has
/// brought it back to rest.
#[tokio::test]
async fn a_policy_reports_the_change_it_is_in_the_middle_of() {
    let router = router();

    let engine = send(&router, "POST", "/policy-engines", Some(&json!({"name": "Reason_engine"})))
        .await;
    assert_eq!(
        engine.status, 202,
        "case \"the engine the policies live in\": expected HTTP 202, got {} ({})",
        engine.status, engine.body
    );
    let engine_id = text(&engine.body, "policyEngineId");

    // The create: the policy is `CREATING`, and the recorded create reports no reason —
    // what a client polls for is the status, and nothing about the create has failed.
    let created = send(
        &router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        Some(&json!({
            "name": "Reason_policy",
            "definition": cedar_definition("invokeTool"),
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case \"the created policy\": expected HTTP 202, got {} ({})",
        created.status, created.body
    );
    let policy_id = text(&created.body, "policyId");
    assert_eq!(
        status_and_reasons(&created.body),
        ("CREATING".to_string(), Vec::new()),
        "case \"the created policy\": expected CREATING with no reason, got {}",
        created.body
    );

    let read_policy = || {
        let router = &router;
        let engine_id = engine_id.clone();
        let policy_id = policy_id.clone();
        async move {
            send(
                router,
                "GET",
                &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
                None,
            )
            .await
        }
    };

    // At rest: the clock brought it to `ACTIVE`, which carries no reason.
    let active = poll_until_active("the policy at rest", read_policy).await;
    assert_eq!(
        status_and_reasons(&active.body),
        ("ACTIVE".to_string(), Vec::new()),
        "case \"the policy at rest\": expected ACTIVE with no reason, got {}",
        active.body
    );

    // The update: the policy is `UPDATING`, and both the update's own envelope and a read
    // taken while it is still in that status report the change the caller asked for.
    let updated = send(
        &router,
        "PATCH",
        &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
        Some(&json!({"enforcementMode": "LOG_ONLY"})),
    )
    .await;
    assert_eq!(
        status_and_reasons(&updated.body),
        (
            "UPDATING".to_string(),
            vec![UPDATE_INITIATED_REASON.to_string()]
        ),
        "case \"the updated policy\": expected UPDATING with the update's own reason, got {} \
         ({})",
        updated.status,
        updated.body
    );
    let polled = read_policy().await;
    let (status, reasons) = status_and_reasons(&polled.body);
    if status == "UPDATING" {
        assert_eq!(
            reasons,
            vec![UPDATE_INITIATED_REASON.to_string()],
            "case \"a read while the update is in flight\": expected the update's own reason, \
             got {}",
            polled.body
        );
    }

    // And once the clock has brought it back to `ACTIVE` there is nothing in flight to
    // report, so the reason is gone with the status that carried it.
    let settled = poll_until_active("the policy after the update", read_policy).await;
    assert_eq!(
        status_and_reasons(&settled.body),
        ("ACTIVE".to_string(), Vec::new()),
        "case \"the policy after the update\": expected ACTIVE with no reason, got {}",
        settled.body
    );

    // The delete: the policy is `DELETING`, which reports the deletion the caller asked
    // for — the other half of the same rule.
    let deleted = send(
        &router,
        "DELETE",
        &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
        None,
    )
    .await;
    assert_eq!(
        status_and_reasons(&deleted.body),
        (
            "DELETING".to_string(),
            vec![DELETION_INITIATED_REASON.to_string()]
        ),
        "case \"the deleted policy\": expected DELETING with the deletion's own reason, got {} \
         ({})",
        deleted.status,
        deleted.body
    );
}

/// The engine that holds the policies follows the same rule: its own deletion is reported
/// while it is `DELETING`, and an update that completes within the call leaves it `ACTIVE`
/// with nothing in flight to report.
#[tokio::test]
async fn the_policy_engine_reports_the_change_it_is_in_the_middle_of() {
    let router = router();

    let created = send(
        &router,
        "POST",
        "/policy-engines",
        Some(&json!({"name": "Reason_engine_2", "description": "as created"})),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case \"the created engine\": expected HTTP 202, got {} ({})",
        created.status, created.body
    );
    let engine_id = text(&created.body, "policyEngineId");
    assert_eq!(
        status_and_reasons(&created.body),
        ("CREATING".to_string(), Vec::new()),
        "case \"the created engine\": expected CREATING with no reason, got {}",
        created.body
    );

    let read_engine = || {
        let router = &router;
        let engine_id = engine_id.clone();
        async move { send(router, "GET", &format!("/policy-engines/{engine_id}"), None).await }
    };
    poll_until_active("the engine at rest", read_engine).await;

    // An engine update rewrites stored metadata and nothing is left for a caller to poll
    // for, so the engine stays `ACTIVE` — and a resource at rest reports no reason.
    let updated = send(
        &router,
        "PATCH",
        &format!("/policy-engines/{engine_id}"),
        Some(&json!({"description": {"optionalValue": "updated"}})),
    )
    .await;
    assert_eq!(
        status_and_reasons(&updated.body),
        ("ACTIVE".to_string(), Vec::new()),
        "case \"the updated engine\": expected ACTIVE with no reason, got {} ({})",
        updated.status,
        updated.body
    );

    let deleted = send(
        &router,
        "DELETE",
        &format!("/policy-engines/{engine_id}"),
        None,
    )
    .await;
    assert_eq!(
        status_and_reasons(&deleted.body),
        (
            "DELETING".to_string(),
            vec![DELETION_INITIATED_REASON.to_string()]
        ),
        "case \"the deleted engine\": expected DELETING with the deletion's own reason, got {} \
         ({})",
        deleted.status,
        deleted.body
    );
}
