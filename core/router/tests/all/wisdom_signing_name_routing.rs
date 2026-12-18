// SPDX-License-Identifier: CC0-1.0

//! The `wisdom` endpoint with BOTH of its emulated views mounted: how the endpoint words
//! a refusal, whichever view answers the request.
//!
//! Amazon Connect Wisdom and Amazon Q in Connect are two models of ONE AWS endpoint
//! (`smithy_query(query="service_info")` on both: the same service shape `WisdomService`
//! version 2020-10-19, the same `restJson1` protocol, the same sigv4Name/arnNamespace
//! `wisdom`, the same endpoint templates `https://wisdom.{Region}.{dnsSuffix}`, differing
//! only in sdkId `Wisdom` vs `QConnect`), and this repo carries a crate for each. Both
//! resolve to the routing key `wisdom`, so a service claiming on the signing name alone
//! claims the other's traffic too and the router — which refuses to pick — answers every
//! request to the endpoint `500 AmbiguousService`, a code no AWS model declares.
//!
//! WHICH of the two claims a request, route by route, and that a `wisdom`-signed request
//! is dispatched rather than refused, are pinned in
//! `wisdom_qconnect_signing_name_routing.rs`; this suite does not restate them. What it
//! adds is the ONE endpoint-wide property neither that suite nor a service-level suite
//! asserts, because it needs both registrations mounted at once: the endpoint words a
//! refusal identically whichever view answers the request — the shared endpoint name's or
//! the legacy model's own registration key's. One rule per layer:
//!
//! * a value the request carries in its BODY that is outside an enumerated type's value set
//!   or a `@length` bound is refused by the layer ahead of the handlers, with HTTP 400, the
//!   code [`BAD_REQUEST`] — which neither model declares — and the one fixed sentence
//!   [`INVALID_REQUEST_BODY`], naming neither the member, the value nor the admissible set,
//!   so the two views cannot differ in the set they would have listed;
//! * every other refusal is the serving model's own, with HTTP 400, the modelled code
//!   `ValidationException` and AWS's constraint-violation sentence — the violation count,
//!   the value submitted, the member path it sat at and the requirement it broke.
//!
//! Rows span the keys a request can resolve to, the enumerations the two models declare
//! (one shared by both, one only the superset model has), an implemented and a scaffolded
//! operation, and the other constraint classes.
//!
//! The mounted router and the one call through it are the sibling suite's
//! ([`crate::wisdom_qconnect_signing_name_routing`]), which holds them `pub(crate)` for
//! exactly this reason: both suites address the same two mounted views the same way, so
//! how this endpoint is reached is written once.

use serde_json::{json, Value};

use crate::wisdom_qconnect_signing_name_routing::{body_code, call, router_with_both, Signing};

/// An example `UuidOrArn` path label: the form every id label in both models takes.
const ID: &str = "11111111-1111-1111-1111-111111111111";

/// `Name`'s published maximum, which both models declare
/// (`smithy_query(query="shape",shape="Name")`: `len 1..255`).
const NAME_MAX: usize = 255;

/// The error code the SERVICE itself refuses input with: the one both models declare for
/// input an operation will not accept, and the only constraint-refusal code either declares.
const VALIDATION: &str = "ValidationException";

/// The code and the sentence the layer ahead of either view's handlers refuses a request
/// BODY with. It is in NEITHER model, which is what tells a client that the layer that
/// refused its body is not the service.
const BAD_REQUEST: &str = "BadRequestException";
const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// One row: the case, the method, the URI, how the request is signed — which is which key
/// its credential scope resolves to — the JSON body, the expected status and error code, and
/// the whole message the refusal states (`None` where only the class is asserted).
type RefusalRow = (
    &'static str,
    &'static str,
    String,
    Signing,
    Value,
    u16,
    &'static str,
    Option<String>,
);

#[tokio::test]
async fn a_body_outside_a_modelled_bound_is_refused_the_same_way_by_either_view() {
    let router = router_with_both();

    // (case, method, uri, how the request is signed, body, expected status, expected code,
    // expected message)
    //
    // The same class of input under both keys: the enumerations both models declare
    // (`AssistantType` [AGENT], `KnowledgeBaseType` [EXTERNAL, CUSTOM, QUICK_RESPONSES, …])
    // and one only the superset model declares (`AIAgentType`), on an implemented and on a
    // scaffolded operation, against the controls — the other constraint classes, which the
    // serving model refuses itself with its own requirement stated.
    //
    // `KnowledgeBaseType` is declared with FEWER values in the legacy model than in the
    // superset one (it has no MESSAGE_TEMPLATES or MANAGED), and the refusal of a value
    // outside it states NEITHER set: the layer that refuses the body names no member, value
    // or set at all, so the one fact about this class the two models do not share cannot
    // reach a client either way.
    let rows: Vec<RefusalRow> = vec![
        (
            "CreateAssistant with a type outside AssistantType, shared endpoint name",
            "POST",
            "/assistants".to_string(),
            Signing::Header,
            json!({"name": "enum-1", "type": "NOT_A_REAL_ASSISTANT_TYPE"}),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        (
            "CreateAssistant with a type outside AssistantType, legacy registration key",
            "POST",
            "/assistants".to_string(),
            Signing::LegacyHeader,
            json!({"name": "enum-2", "type": "NOT_A_REAL_ASSISTANT_TYPE"}),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        (
            "CreateKnowledgeBase with a knowledgeBaseType outside KnowledgeBaseType, \
             shared endpoint name",
            "POST",
            "/knowledgeBases".to_string(),
            Signing::Header,
            json!({"name": "enum-3", "knowledgeBaseType": "NOT_A_KNOWLEDGE_BASE_TYPE"}),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        (
            "CreateKnowledgeBase with a knowledgeBaseType outside KnowledgeBaseType, \
             legacy registration key",
            "POST",
            "/knowledgeBases".to_string(),
            Signing::LegacyHeader,
            json!({"name": "enum-4", "knowledgeBaseType": "NOT_A_KNOWLEDGE_BASE_TYPE"}),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        (
            "CreateAIAgent with a type outside AIAgentType — an enum only the superset \
             model declares",
            "POST",
            format!("/assistants/{ID}/aiagents"),
            Signing::Header,
            json!({
                "name": "enum-5",
                "type": "NOT_AN_AI_AGENT_TYPE",
                "visibilityStatus": "SAVED",
                "configuration": {"manualSearchAIAgentConfiguration": {}}
            }),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        (
            "CreateAssistant with a name past the Name maximum, shared endpoint name",
            "POST",
            "/assistants".to_string(),
            Signing::Header,
            json!({"name": "x".repeat(NAME_MAX + 1), "type": "AGENT"}),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        (
            "CreateAssistant with a name past the Name maximum, legacy registration key",
            "POST",
            "/assistants".to_string(),
            Signing::LegacyHeader,
            json!({"name": "x".repeat(NAME_MAX + 1), "type": "AGENT"}),
            400,
            BAD_REQUEST,
            Some(INVALID_REQUEST_BODY.to_string()),
        ),
        // Controls: the classes the body layer does not answer for are the serving model's
        // own refusal, which states its requirement rather than that layer's sentence.
        (
            "CreateAssistant with a name outside the modelled Name pattern, shared \
             endpoint name",
            "POST",
            "/assistants".to_string(),
            Signing::Header,
            json!({"name": "!!!", "type": "AGENT"}),
            400,
            VALIDATION,
            None,
        ),
        (
            "CreateAssistant with a name outside the modelled Name pattern, legacy \
             registration key",
            "POST",
            "/assistants".to_string(),
            Signing::LegacyHeader,
            json!({"name": "!!!", "type": "AGENT"}),
            400,
            VALIDATION,
            None,
        ),
        (
            "CreateAssistant with the required name absent, shared endpoint name",
            "POST",
            "/assistants".to_string(),
            Signing::Header,
            json!({"type": "AGENT"}),
            400,
            VALIDATION,
            None,
        ),
        (
            "CreateAssistant with the required name absent, legacy registration key",
            "POST",
            "/assistants".to_string(),
            Signing::LegacyHeader,
            json!({"type": "AGENT"}),
            400,
            VALIDATION,
            None,
        ),
    ];

    for (case, method, uri, signing, body, expected_status, expected_code, expected_message) in rows
    {
        let answer = call(&router, signing, method, &uri, Some(body)).await;
        let code = body_code(&answer.body);
        assert_eq!(
            (answer.status, code.as_str()),
            (expected_status, expected_code),
            "case {case:?}: expected HTTP {expected_status} {expected_code:?}, got {} \
             {code:?} ({})",
            answer.status,
            answer.body
        );
        let message = answer
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match expected_message {
            // One endpoint, one sentence: it reads the same whichever view served the
            // request.
            Some(expected) => assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            ),
            None => assert!(
                message.contains("failed to satisfy constraint: ")
                    && message != INVALID_REQUEST_BODY,
                "case {case:?}: expected this class's own requirement stated, got {message:?}"
            ),
        }
    }
}
