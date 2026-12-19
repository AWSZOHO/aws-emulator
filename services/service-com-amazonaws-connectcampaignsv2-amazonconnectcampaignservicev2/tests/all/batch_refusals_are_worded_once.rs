// SPDX-License-Identifier: CC0-1.0

//! Neither batch operation words a refusal of its own: both read the sentence off the
//! store's one decision about whether a campaign takes outbound requests.
//!
//! The rule under test: a refusal the store decides carries ONE sentence per reason,
//! whichever operation asked — so `PutOutboundRequestBatch` and
//! `PutProfileOutboundRequestBatch` answer an absent campaign with the very same text as
//! each other and as the lifecycle calls of the plane that ACTS on a campaign, and a
//! campaign whose state takes no outbound requests with the very same text as each other.
//!
//! The suites beside this one hold each operation to that sentence through this crate's
//! own helper; these cases compare the operations' answers WITH EACH OTHER, so a
//! per-operation wording reintroduced on either arm fails here even if it were spelled
//! into the helper too.

use serde_json::{json, Value};

use super::common::{
    call, create_campaign_with, drive_lifecycle, error_code, error_message, instant, router,
    Harness,
};

/// One request that reaches a campaign-id lookup: the operation, the route the model
/// binds it to under `/v2/campaigns/{id}` and the body it needs to get that far.
#[derive(Debug, Clone)]
struct Call {
    operation: &'static str,
    method: &'static str,
    suffix: &'static str,
    body: Value,
}

/// One well-formed dial batch — `clientToken`, `expirationTime` and the telephony member
/// of `channelSubtypeParameters`, as `OutboundRequest` requires them.
fn dial_batch() -> Value {
    json!({
        "outboundRequests": [{
            "clientToken": "worded-once-token",
            "expirationTime": instant(3_600.0),
            "channelSubtypeParameters": {
                "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
            }
        }]
    })
}

/// One well-formed profile batch — `clientToken` and a `profileId` inside that member's
/// modelled `^[a-f0-9]{32}$` pattern, as `ProfileOutboundRequest` requires them.
fn profile_batch() -> Value {
    json!({
        "profileOutboundRequests": [{
            "clientToken": "worded-once-token",
            "profileId": "0123456789abcdef0123456789abcdef",
            "expirationTime": instant(3_600.0)
        }]
    })
}

/// The two batch operations, whose refusals the store decides and words.
fn batch_calls() -> Vec<Call> {
    vec![
        Call {
            operation: "PutOutboundRequestBatch",
            method: "PUT",
            suffix: "/outbound-requests",
            body: dial_batch(),
        },
        Call {
            operation: "PutProfileOutboundRequestBatch",
            method: "PUT",
            suffix: "/profile-outbound-requests",
            body: profile_batch(),
        },
    ]
}

/// The lifecycle calls of the same plane — the ones that ACT on a campaign — which report
/// an absent campaign with the sentence the batches read off the store as well. Routes
/// from the model (`OPERATIONS.md`, generated from the Smithy model).
fn acting_plane_calls() -> Vec<Call> {
    vec![
        Call {
            operation: "StartCampaign",
            method: "POST",
            suffix: "/start",
            body: Value::Null,
        },
        Call {
            operation: "StopCampaign",
            method: "POST",
            suffix: "/stop",
            body: Value::Null,
        },
        Call {
            operation: "GetCampaignState",
            method: "GET",
            suffix: "/state",
            body: Value::Null,
        },
    ]
}

/// Drive `request` against `id` and hand back its status, error code and message.
async fn refusal(
    router: &Harness,
    region: &str,
    id: &str,
    request: &Call,
) -> (u16, String, String) {
    let (status, body) = call(
        router,
        region,
        request.method,
        &format!("/v2/campaigns/{id}{}", request.suffix),
        &request.body,
    )
    .await;
    (
        status,
        error_code(&body).to_string(),
        error_message(&body).to_string(),
    )
}

/// Both batch operations and the lifecycle calls beside them report an absent campaign
/// with one sentence, over ids spanning `CampaignId` (len 1..256, pattern
/// `^[-:/a-zA-Z0-9]+$`, `smithy_query(query="shape", shape="CampaignId")`).
#[tokio::test]
async fn both_batch_operations_word_an_absent_campaign_as_the_acting_plane_does() {
    let region = "us-east-2";
    let router = router();

    // Each id is within the member's length bound and pattern, carries no `/` — the id
    // travels as one path label — and names no campaign in this store, which holds none.
    let unknown_ids = [
        ("one character (length minimum)", "q".to_string()),
        ("the minted id form", "000000009999".to_string()),
        ("a colon-shaped id", "campaign:42".to_string()),
        ("uuid form", "4b1ca8ba-0e0a-4d4e-8f2c-6a4a0a2c9f11".to_string()),
        ("256 characters (length maximum)", "d".repeat(256)),
    ];

    for (id_case, id) in &unknown_ids {
        let mut sentences: Vec<(&str, String)> = Vec::new();
        for request in batch_calls().iter().chain(acting_plane_calls().iter()) {
            let case = format!("{} on {id_case}", request.operation);
            let (status, code, message) = refusal(&router, region, id, request).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404 for an id no campaign carries, got \
                 {status} {message:?}"
            );
            assert!(
                code.ends_with("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {code:?}"
            );
            assert!(
                message.contains(id.as_str()),
                "case {case:?}: expected the sentence to name the campaign asked for, \
                 got {message:?}"
            );
            sentences.push((request.operation, message));
        }

        let (first_operation, first) = sentences
            .first()
            .cloned()
            .expect("the table drives at least one operation");
        for (operation, message) in &sentences {
            assert_eq!(
                message, &first,
                "case {:?}: expected the same absent-campaign sentence {first:?} as \
                 {first_operation} states, got {message:?}",
                format!("{operation} on {id_case}")
            );
        }
    }
}

/// Both batch operations report a campaign whose state takes no outbound requests with
/// one sentence as well — the other reason the store decides, read off the same place.
#[tokio::test]
async fn both_batch_operations_word_a_state_conflict_alike() {
    let region = "us-east-2";
    let instance = "batch-refusals-worded-once";
    let router = router();

    // Two campaigns, each left at a state that takes no outbound requests: a freshly
    // created one (`Initialized`) and one driven to `Stopped`, so the comparison holds
    // over more than one reported state.
    let initialized =
        create_campaign_with(&router, region, instance, "worded-once-initialized", json!({})).await;
    let stopped =
        create_campaign_with(&router, region, instance, "worded-once-stopped", json!({})).await;
    drive_lifecycle(
        &router,
        region,
        &stopped,
        &["start", "stop"],
        "the stopped campaign",
    )
    .await;

    for (state_case, id) in [("Initialized", &initialized), ("Stopped", &stopped)] {
        let mut sentences: Vec<(&str, String)> = Vec::new();
        for request in batch_calls() {
            let case = format!("{} on a {state_case} campaign", request.operation);
            let (status, code, message) = refusal(&router, region, id, &request).await;
            assert_eq!(
                status, 409,
                "case {case:?}: expected HTTP 409, got {status} {message:?}"
            );
            assert!(
                code.ends_with("ConflictException"),
                "case {case:?}: expected ConflictException, got {code:?}"
            );
            assert!(
                message.contains(id.as_str()) && message.contains(&state_case.to_uppercase()),
                "case {case:?}: expected the sentence to name the campaign and its state, \
                 got {message:?}"
            );
            sentences.push((request.operation, message));
        }

        let (first_operation, first) = sentences
            .first()
            .cloned()
            .expect("the table drives at least one operation");
        for (operation, message) in &sentences {
            assert_eq!(
                message, &first,
                "case {:?}: expected the same state-conflict sentence {first:?} as \
                 {first_operation} states, got {message:?}",
                format!("{operation} on a {state_case} campaign")
            );
        }
    }
}
