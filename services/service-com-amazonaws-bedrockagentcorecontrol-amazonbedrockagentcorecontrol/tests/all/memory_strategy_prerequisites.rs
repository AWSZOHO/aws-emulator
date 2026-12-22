// SPDX-License-Identifier: CC0-1.0

//! The PREREQUISITES a memory strategy puts on the memory that holds it, driven end to end
//! over the wire path.
//!
//! RULE: a memory is created only in a configuration its strategies could actually run in.
//! Two prerequisites follow from what a strategy IS, and both hold wherever a strategy list
//! is written — `CreateMemory` and the strategies `UpdateMemory` ADDS alike:
//!
//! * a strategy that has the service INVOKE A MODEL for the memory — a custom strategy whose
//!   configuration overrides the extraction, the consolidation or the reflection of what it
//!   keeps — is run AS the memory's execution role, so a memory holding one without a
//!   `memoryExecutionRoleArn` could never run it;
//! * a strategy whose records belong to ONE conversation — a summarization or an episodic
//!   one, the types the service itself scopes to the session — is keyed by that
//!   conversation, so every namespace template it is given has to resolve `{sessionId}`.
//!
//! The tables span what each rule generalises over: which override a custom configuration
//! carries (and the self-managed one, which has the CALLER do the work), and which
//! strategy type and template a namespace is given.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text};

/// `MemoryExecutionRoleArn`'s own ARN form: the role the service extracts as.
const EXECUTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/MemoryExecution";

/// `eventExpiryDuration` is `@required` on `CreateMemory` and is not what these rules read.
const EVENT_EXPIRY_DAYS: i64 = 30;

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
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A `CreateMemory` body carrying `strategies`, with the execution role only when the row
/// names one.
fn memory_body(name: &str, strategies: Value, role: Option<&str>) -> Value {
    let mut body = json!({
        "name": name,
        "eventExpiryDuration": EVENT_EXPIRY_DAYS,
        "memoryStrategies": strategies,
    });
    if let Some(role) = role {
        body["memoryExecutionRoleArn"] = json!(role);
    }
    body
}

/// A custom strategy carrying `configuration`.
fn custom(name: &str, configuration: Value) -> Value {
    json!({"customMemoryStrategy": {"name": name, "configuration": configuration}})
}

/// The prompt-and-model override a custom configuration carries under `member`.
fn model_override(member: &str, part: &str) -> Value {
    json!({member: {part: {"appendToPrompt": "be terse", "modelId": "amazon.nova-lite-v1:0"}}})
}

/// RULE: a strategy that has the service invoke a model FOR the memory needs the role the
/// service does it as, on the create and on the update alike.
#[tokio::test]
async fn a_strategy_that_invokes_a_model_needs_the_memorys_execution_role() {
    let router = router();

    // (case, the strategy the request carries, whether it needs an execution role)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a semantic override's extraction",
            custom("semanticExtract", model_override("semanticOverride", "extraction")),
            true,
        ),
        (
            "a semantic override's consolidation",
            custom(
                "semanticConsolidate",
                model_override("semanticOverride", "consolidation"),
            ),
            true,
        ),
        (
            "a user preference override's extraction",
            custom(
                "preferenceExtract",
                model_override("userPreferenceOverride", "extraction"),
            ),
            true,
        ),
        (
            "a summary override's consolidation",
            custom(
                "summaryConsolidate",
                model_override("summaryOverride", "consolidation"),
            ),
            true,
        ),
        (
            "an episodic override's reflection",
            custom(
                "episodicReflect",
                model_override("episodicOverride", "reflection"),
            ),
            true,
        ),
        (
            "a self-managed configuration, which the CALLER runs",
            custom(
                "selfManaged",
                json!({"selfManagedConfiguration": {
                    "triggerConditions": [{"messageBasedTrigger": {"messageCount": 4}}],
                    "invocationConfiguration": {
                        "topicArn": "arn:aws:sns:us-east-1:000000000000:memory-work",
                        "payloadDeliveryBucketName": "memory-payloads"
                    },
                    "historicalContextWindowSize": 10
                }}),
            ),
            false,
        ),
        (
            "a built-in semantic strategy, which runs under the service's own configuration",
            json!({"semanticMemoryStrategy": {"name": "facts"}}),
            false,
        ),
    ];

    for (index, (case, strategy, needs_role)) in rows.into_iter().enumerate() {
        // Without a role: refused for the strategies the service runs a model for.
        let name = format!("norole{index}");
        let body = memory_body(&name, json!([strategy.clone()]), None);
        let (status, answered) = send(&router, "POST", "/memories/create", Some(&body)).await;
        if needs_role {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the modelled 400 for a memory with no execution role, \
                 got {status} ({answered})"
            );
            assert!(
                text(&answered, "message").contains("memoryExecutionRoleArn"),
                "case {case:?}: the refusal must name the member that has to carry the role, \
                 got {}",
                text(&answered, "message")
            );
        } else {
            assert_eq!(
                status, 202,
                "case {case:?}: a strategy the service runs no model for needs no role, got \
                 {status} ({answered})"
            );
        }

        // With a role: accepted either way, so the rule is about the ROLE and not about the
        // strategy being rejected outright.
        let name = format!("withrole{index}");
        let body = memory_body(&name, json!([strategy]), Some(EXECUTION_ROLE_ARN));
        let (status, answered) = send(&router, "POST", "/memories/create", Some(&body)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: with the execution role named, the create is accepted, got {status} \
             ({answered})"
        );
    }
}

/// RULE again, on the UPDATE path: a strategy added to a memory that names no execution
/// role is refused, and the memory keeps the strategies it had; the same request against a
/// memory that does name one is served.
#[tokio::test]
async fn adding_a_model_invoking_strategy_needs_the_memorys_execution_role() {
    let router = router();
    let added = custom(
        "preferenceExtract",
        model_override("userPreferenceOverride", "extraction"),
    );

    // (case, the role the memory was created with, whether the update is served)
    let rows: [(&str, Option<&str>, bool); 2] = [
        ("a memory with no execution role", None, false),
        (
            "a memory created with an execution role",
            Some(EXECUTION_ROLE_ARN),
            true,
        ),
    ];

    for (index, (case, role, served)) in rows.into_iter().enumerate() {
        let name = format!("addrole{index}");
        let body = memory_body(&name, json!([{"semanticMemoryStrategy": {"name": "facts"}}]), role);
        let (status, created) = send(&router, "POST", "/memories/create", Some(&body)).await;
        assert_eq!(
            status, 202,
            "setup {case:?}: expected HTTP 202 from CreateMemory, got {status} ({created})"
        );
        let memory_id = text(&created["memory"], "id");
        wait_for_memory(&router, &memory_id, "ACTIVE").await;

        let update = json!({"memoryStrategies": {"addMemoryStrategies": [added.clone()]}});
        let (status, answered) = send(
            &router,
            "PUT",
            &format!("/memories/{memory_id}/update"),
            Some(&update),
        )
        .await;
        if served {
            assert_eq!(
                status, 202,
                "case {case:?}: the update is served, got {status} ({answered})"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the modelled 400, got {status} ({answered})"
            );
            let (_, read) = send(
                &router,
                "GET",
                &format!("/memories/{memory_id}/details"),
                None,
            )
            .await;
            let strategies = read["memory"]["strategies"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default();
            assert_eq!(
                strategies, 1,
                "case {case:?}: the refused update added nothing, got {read}"
            );
        }
    }
}

/// Read the memory until it reports `wanted`, or a generous deadline passes: the transition
/// is the clock's, so the wait looks for the CONDITION.
async fn wait_for_memory(router: &MultiServiceRouter, memory_id: &str, wanted: &str) {
    let started = std::time::Instant::now();
    loop {
        let (_, read) = send(router, "GET", &format!("/memories/{memory_id}/details"), None).await;
        if text(&read["memory"], "status") == wanted
            || started.elapsed() > std::time::Duration::from_secs(60)
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// RULE: a strategy whose records belong to one conversation must be keyed by it, so every
/// namespace template given to a summarization or an episodic strategy has to resolve
/// `{sessionId}`; a strategy whose records are facts about the actor is keyed by the actor
/// and takes any template.
#[tokio::test]
async fn a_session_scoped_strategys_namespace_must_resolve_the_session() {
    let router = router();

    // (case, the union member the strategy arrives under, the namespace template, whether
    // the create is accepted)
    let rows: [(&str, &str, &str, bool); 9] = [
        (
            "a summary scoped to the actor alone",
            "summaryMemoryStrategy",
            "/digest/{actorId}/",
            false,
        ),
        (
            "a summary scoped to nothing at all",
            "summaryMemoryStrategy",
            "/digest",
            false,
        ),
        (
            "a summary scoped to the session",
            "summaryMemoryStrategy",
            "/digest/{actorId}/{sessionId}",
            true,
        ),
        (
            "a summary scoped to the session alone",
            "summaryMemoryStrategy",
            "/{sessionId}",
            true,
        ),
        (
            "an episode scoped to the actor alone",
            "episodicMemoryStrategy",
            "/recaps/{actorId}/",
            false,
        ),
        (
            "an episode scoped to the session",
            "episodicMemoryStrategy",
            "/recaps/{actorId}/{sessionId}",
            true,
        ),
        (
            "facts about the actor, scoped to the actor",
            "semanticMemoryStrategy",
            "/facts/{actorId}/",
            true,
        ),
        (
            "a preference scoped to the actor",
            "userPreferenceMemoryStrategy",
            "/prefs/{actorId}/",
            true,
        ),
        (
            "a preference scoped to nothing at all",
            "userPreferenceMemoryStrategy",
            "/prefs",
            true,
        ),
    ];

    for (index, (case, member, template, accepted)) in rows.into_iter().enumerate() {
        let strategy = json!({member: {
            "name": format!("scoped{index}"),
            "namespaceTemplates": [template],
        }});
        let body = memory_body(&format!("scoped{index}"), json!([strategy]), None);
        let (status, answered) = send(&router, "POST", "/memories/create", Some(&body)).await;
        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the create to be accepted, got {status} ({answered})"
            );
            assert_eq!(
                answered["memory"]["strategies"][0]["namespaces"][0],
                json!(template),
                "case {case:?}: the stored strategy carries the template the request named, got {}",
                answered["memory"]["strategies"][0]["namespaces"][0]
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the modelled 400 for a template with no session, got \
                 {status} ({answered})"
            );
            assert!(
                text(&answered, "message").contains("sessionId"),
                "case {case:?}: the refusal must name the variable the template has to \
                 resolve, got {}",
                text(&answered, "message")
            );
        }
    }
}

/// RULE again, on the UPDATE path: a session-scoped strategy ADDED with a template that
/// resolves no session is refused and the memory keeps what it had.
#[tokio::test]
async fn adding_a_session_scoped_strategy_without_the_session_is_refused() {
    let router = router();
    let body = memory_body(
        "addscoped",
        json!([{"semanticMemoryStrategy": {"name": "facts"}}]),
        None,
    );
    let (status, created) = send(&router, "POST", "/memories/create", Some(&body)).await;
    assert_eq!(
        status, 202,
        "setup: expected HTTP 202 from CreateMemory, got {status} ({created})"
    );
    let memory_id = text(&created["memory"], "id");
    wait_for_memory(&router, &memory_id, "ACTIVE").await;

    let refused = json!({"memoryStrategies": {"addMemoryStrategies": [
        {"summaryMemoryStrategy": {"name": "runningRecap", "namespaceTemplates": ["/recaps/{actorId}/"]}}
    ]}});
    let (status, answered) = send(
        &router,
        "PUT",
        &format!("/memories/{memory_id}/update"),
        Some(&refused),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case \"a summary added without the session\": expected the modelled 400, got {status} \
         ({answered})"
    );
    let (_, read) = send(
        &router,
        "GET",
        &format!("/memories/{memory_id}/details"),
        None,
    )
    .await;
    assert_eq!(
        read["memory"]["strategies"].as_array().map(Vec::len),
        Some(1),
        "case \"a summary added without the session\": the refused update added nothing, got \
         {read}"
    );

    // The same add, scoped to the session, is served.
    let served = json!({"memoryStrategies": {"addMemoryStrategies": [
        {"summaryMemoryStrategy": {
            "name": "runningRecap",
            "namespaceTemplates": ["/recaps/{actorId}/{sessionId}"]
        }}
    ]}});
    let (status, answered) = send(
        &router,
        "PUT",
        &format!("/memories/{memory_id}/update"),
        Some(&served),
    )
    .await;
    assert_eq!(
        status, 202,
        "case \"the same add, scoped to the session\": expected HTTP 202, got {status} \
         ({answered})"
    );
}
