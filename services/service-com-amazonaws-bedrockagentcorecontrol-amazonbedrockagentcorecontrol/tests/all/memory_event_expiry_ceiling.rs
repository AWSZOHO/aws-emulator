// SPDX-License-Identifier: CC0-1.0

//! The retention window a memory may be configured with — end to end over HTTP.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers all run, against the one shared engine — so what a
//! refused request did NOT write is what the later read reports.
//!
//! The rule under test: each operation accepts the whole window IT enforces for
//! `eventExpiryDuration`, both bounds included, and refuses a value outside it with the
//! modelled `ValidationException` (HTTP 400, `x-amzn-errortype: ValidationException`) carrying
//! AWS's constraint clause for that member, writing nothing of the memory. `CreateMemory`
//! enforces its member's own `@range(min 3, max 3650)`
//! (`smithy_query(query="operation",operation="CreateMemory")`), whose maximum — like every
//! `@range` bound — is INCLUSIVE, so ten years of retention creates a memory; `UpdateMemory`
//! declares the same range but is on record holding the member to a tighter ceiling of 365
//! days (`state::MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS`), which belongs to that operation
//! alone.
//!
//! The rows differ along the value: each bound of the window under test and one past it,
//! values between them, and the largest an `Integer` holds — and along the operation that
//! carries it, because each operation's window is its own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the tests sign for.
const REGION: &str = "us-east-1";

/// The longest retention an UPDATE may set, from
/// `state::MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS`.
const UPDATE_CEILING: i64 = 365;

/// The shortest retention the modelled range admits (`range 3..3650`), which the boundary
/// walk enforces, and that range's own maximum — the longest retention a CREATE accepts.
const FLOOR: i64 = 3;
const MODELLED_MAXIMUM: i64 = 3650;

/// The retention the memory a row updates was created with, so a refused update can be shown
/// to have left the stored value alone.
const STORED: i64 = 60;

/// AWS's constraint clause for a value past the update's ceiling, as the memory family words
/// one: the fixed text, the member the request carried it under, and the limit the operation
/// enforces.
fn update_ceiling_clause() -> String {
    clause_for(UPDATE_CEILING)
}

/// The same clause for any maximum, which the boundary walk states for the looser bound the
/// model's own `@range` declares.
fn clause_for(maximum: i64) -> String {
    format!(
        "1 validation error detected: Value at 'eventExpiryDuration' failed to satisfy \
         constraint: Member must have value less than or equal to {maximum}"
    )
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

/// One answer: the status, the `x-amzn-errortype` header the protocol names a refusal in, and
/// the parsed body.
struct Answer {
    status: u16,
    error_type: String,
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
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Answer {
        status: response.status().as_u16(),
        error_type,
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// `CreateMemory`: `POST /memories/create`.
async fn create_memory(router: &MultiServiceRouter, body: &Value) -> Answer {
    send(router, "POST", "/memories/create", Some(body)).await
}

/// `UpdateMemory`: `PUT /memories/{memoryId}/update`.
async fn update_memory(router: &MultiServiceRouter, id: &str, body: &Value) -> Answer {
    send(router, "PUT", &format!("/memories/{id}/update"), Some(body)).await
}

/// `GetMemory`: `GET /memories/{memoryId}/details`.
async fn get_memory(router: &MultiServiceRouter, id: &str) -> Answer {
    send(router, "GET", &format!("/memories/{id}/details"), None).await
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    text(body, "__type")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Read the memory until it reports `ACTIVE` — the transition the clock owes a create — or
/// fail once a generous deadline passes.
///
/// The loop waits for the CONDITION and not for a span, so nothing here depends on how fast
/// the host runs; the deadline only catches a memory that never settles. An update asked for
/// while the memory is still `CREATING` is refused as a conflict, which is a different rule
/// from the one under test.
async fn read_until_active(router: &MultiServiceRouter, case: &str, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let read = get_memory(router, id).await;
        if read.status == 200 && text(&read.body["memory"], "status") == "ACTIVE" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the memory never reached ACTIVE, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// One retention a request may carry, and what the service does with it.
struct Row {
    case: &'static str,
    days: i64,
    /// Whether the request is accepted; a refused one is refused for being past the ceiling
    /// unless [`Row::clause`] says otherwise.
    accepted: bool,
    /// The whole `message` the refusal carries, or `None` for an accepted row and for one the
    /// boundary walk refuses under its own clause.
    clause: Option<String>,
}

/// What a CREATE does with each retention: the window is the member's own modelled `@range`,
/// both bounds included, and nothing tighter.
fn create_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the shortest retention the modelled range admits",
            days: FLOOR,
            accepted: true,
            clause: None,
        },
        Row {
            case: "a retention in the middle of the window",
            days: 90,
            accepted: true,
            clause: None,
        },
        Row {
            case: "the longest retention an update may set",
            days: UPDATE_CEILING,
            accepted: true,
            clause: None,
        },
        Row {
            // One day past the ceiling the UPDATE path enforces, which is no bound of this
            // operation: a create carrying it is accepted.
            case: "one day past the ceiling the update enforces",
            days: UPDATE_CEILING + 1,
            accepted: true,
            clause: None,
        },
        Row {
            case: "one day below the modelled maximum",
            days: MODELLED_MAXIMUM - 1,
            accepted: true,
            clause: None,
        },
        Row {
            // The `@range` maximum itself: an inclusive bound, so ten years of retention is a
            // value the member admits.
            case: "the modelled maximum itself",
            days: MODELLED_MAXIMUM,
            accepted: true,
            clause: None,
        },
        Row {
            case: "one day past the modelled maximum",
            days: MODELLED_MAXIMUM + 1,
            accepted: false,
            clause: Some(clause_for(MODELLED_MAXIMUM)),
        },
        Row {
            case: "the largest value an Integer holds",
            days: i64::from(i32::MAX),
            accepted: false,
            clause: Some(clause_for(MODELLED_MAXIMUM)),
        },
        Row {
            // Below the modelled floor, so the boundary walk refuses it with its own clause
            // before a handler runs: the maximum is not the only bound on the member.
            case: "one day below the modelled floor",
            days: FLOOR - 1,
            accepted: false,
            clause: None,
        },
    ]
}

/// What an UPDATE does with each retention: the same modelled range, held to the tighter
/// ceiling this operation is on record enforcing.
fn update_rows() -> Vec<Row> {
    vec![
        Row {
            case: "the shortest retention the modelled range admits",
            days: FLOOR,
            accepted: true,
            clause: None,
        },
        Row {
            case: "a retention in the middle of the window",
            days: 90,
            accepted: true,
            clause: None,
        },
        Row {
            case: "one day below the ceiling",
            days: UPDATE_CEILING - 1,
            accepted: true,
            clause: None,
        },
        Row {
            case: "the ceiling itself",
            days: UPDATE_CEILING,
            accepted: true,
            clause: None,
        },
        Row {
            case: "one day past the ceiling",
            days: UPDATE_CEILING + 1,
            accepted: false,
            clause: Some(update_ceiling_clause()),
        },
        Row {
            case: "a year and a half",
            days: 540,
            accepted: false,
            clause: Some(update_ceiling_clause()),
        },
        Row {
            case: "the maximum the looser modelled range admits",
            days: MODELLED_MAXIMUM,
            accepted: false,
            clause: Some(update_ceiling_clause()),
        },
        Row {
            // Past the model's own `@range` as well, so the boundary walk refuses it against
            // that looser bound before a handler runs: the member is bounded twice and the
            // outer bound answers first.
            case: "the largest value an Integer holds",
            days: i64::from(i32::MAX),
            accepted: false,
            clause: Some(clause_for(MODELLED_MAXIMUM)),
        },
        Row {
            // Below the modelled floor, so the boundary walk refuses it with its own clause
            // before a handler runs: the ceiling is not the only bound on the member.
            case: "one day below the modelled floor",
            days: FLOOR - 1,
            accepted: false,
            clause: None,
        },
    ]
}

/// The CREATE accepts its member's whole modelled range, bounds included, and is refused only
/// outside it — an accepted one reads back with the value it carried, a refused one writes
/// nothing.
#[tokio::test]
async fn a_create_outside_the_modelled_retention_range_is_refused_and_stores_nothing() {
    let router = router();

    for (index, row) in create_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("ceilingCreate{index}");
        let answer = create_memory(
            &router,
            &json!({"name": name, "eventExpiryDuration": row.days}),
        )
        .await;

        if row.accepted {
            assert_eq!(
                answer.status, 202,
                "case {case:?} (eventExpiryDuration {}): expected HTTP 202, got {} ({})",
                row.days, answer.status, answer.body
            );
            let id = text(&answer.body["memory"], "id");
            let read = get_memory(&router, &id).await;
            assert_eq!(
                read.body["memory"]["eventExpiryDuration"],
                json!(row.days),
                "case {case:?}: expected the stored retention to be the one the create \
                 carried, got {}",
                read.body
            );
            continue;
        }

        assert_eq!(
            (answer.status, error_code(&answer.body), answer.error_type),
            (
                400,
                "ValidationException".to_string(),
                "ValidationException".to_string()
            ),
            "case {case:?} (eventExpiryDuration {}): expected HTTP 400 ValidationException in \
             body and header, got {}",
            row.days,
            answer.body
        );
        if let Some(clause) = &row.clause {
            assert_eq!(
                &text(&answer.body, "message"),
                clause,
                "case {case:?}: expected AWS's constraint clause for the member, got {}",
                answer.body
            );
        }
        // Nothing was created, so the name is still free: a second create under it is
        // accepted rather than refused as a duplicate.
        let again = create_memory(
            &router,
            &json!({"name": name, "eventExpiryDuration": STORED}),
        )
        .await;
        assert_eq!(
            again.status, 202,
            "case {case:?}: a refused create must leave no memory behind, so the name is free; \
             got {} ({})",
            again.status, again.body
        );
    }
}

/// The UPDATE is held to the tighter ceiling that operation enforces, and a refused one leaves
/// the stored retention exactly as it was — the update's own answer included.
#[tokio::test]
async fn an_update_past_the_retention_ceiling_is_refused_and_leaves_the_stored_value() {
    let router = router();

    for (index, row) in update_rows().into_iter().enumerate() {
        let case = row.case;
        let created = create_memory(
            &router,
            &json!({
                "name": format!("ceilingUpdate{index}"),
                "eventExpiryDuration": STORED,
            }),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "setup for {case:?}: expected HTTP 202 from CreateMemory, got {} ({})",
            created.status, created.body
        );
        let id = text(&created.body["memory"], "id");
        read_until_active(&router, case, &id).await;

        let answer = update_memory(&router, &id, &json!({"eventExpiryDuration": row.days})).await;

        if row.accepted {
            assert_eq!(
                (
                    answer.status,
                    answer.body["memory"]["eventExpiryDuration"].clone()
                ),
                (202, json!(row.days)),
                "case {case:?} (eventExpiryDuration {}): expected HTTP 202 reporting the \
                 retention the update carried, got {} ({})",
                row.days,
                answer.status,
                answer.body
            );
            let read = get_memory(&router, &id).await;
            assert_eq!(
                read.body["memory"]["eventExpiryDuration"],
                json!(row.days),
                "case {case:?}: expected the read to report the retention the update stored, \
                 got {}",
                read.body
            );
            continue;
        }

        assert_eq!(
            (answer.status, error_code(&answer.body), answer.error_type),
            (
                400,
                "ValidationException".to_string(),
                "ValidationException".to_string()
            ),
            "case {case:?} (eventExpiryDuration {}): expected HTTP 400 ValidationException in \
             body and header, got {}",
            row.days,
            answer.body
        );
        if let Some(clause) = &row.clause {
            assert_eq!(
                &text(&answer.body, "message"),
                clause,
                "case {case:?}: expected AWS's constraint clause for the member, got {}",
                answer.body
            );
        }
        assert!(
            answer.body["memory"].is_null(),
            "case {case:?}: a refused update reports no memory, got {}",
            answer.body
        );
        let read = get_memory(&router, &id).await;
        assert_eq!(
            read.body["memory"]["eventExpiryDuration"],
            json!(STORED),
            "case {case:?}: expected the refused update to leave the stored retention at \
             {STORED}, got {}",
            read.body
        );
    }
}
