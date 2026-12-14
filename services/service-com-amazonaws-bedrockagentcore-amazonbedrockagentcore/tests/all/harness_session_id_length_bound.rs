// SPDX-License-Identifier: CC0-1.0

//! The `@length` bound `InvokeHarness` declares on the session its invocation runs in.
//!
//! THE RULE: the bound in force on a member is the one the MEMBER declares, which may be
//! narrower than the one its target shape carries.
//! `InvokeHarnessRequest$runtimeSessionId` declares `@length(min: 33, max: 100)` while its
//! target `SessionId` declares `@length(min: 1, max: 100)` (source:
//! `smithy_query(query="shape", shape="InvokeHarnessRequest,SessionId")`), so a value of 1 to
//! 32 characters satisfies the shape and breaks the member: it is refused with the modelled
//! `ValidationException` (HTTP 400, `application/json`, an `x-amzn-errortype` naming the
//! error) before the invocation reaches the agent loop, and never answered with a turn.
//!
//! The rows span what the bound generalises over: how far below the minimum the value falls
//! (one character, half the bound, one character short), which characters it is made of, and
//! the far side of the same bound — the shortest and the longest value the member admits are
//! served, and one character past the maximum is refused too.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, over the two components one invocation spans: the AgentCore control plane holds the
//! harness and this plane serves the invocation.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness_lambda_hooks::{call, label, router, send, EVENT_STREAM, ROLE_ARN};

/// The model the harness under test is configured with: an Amazon Bedrock model, the one
/// provider this emulator serves in process.
const MODEL_ID: &str = "amazon.nova-pro-v1:0";

/// The fewest characters `InvokeHarnessRequest$runtimeSessionId` admits, and the most.
const MIN_SESSION_ID_LENGTH: usize = 33;
/// See [`MIN_SESSION_ID_LENGTH`].
const MAX_SESSION_ID_LENGTH: usize = 100;

/// The whole refusal message a value below the minimum is answered with: the shared
/// envelope, the modelled MEMBER name and the requirement — and no value, which is what this
/// surface's refusal states.
fn below_the_minimum() -> String {
    format!(
        "1 validation error detected: Value at 'runtimeSessionId' failed to satisfy \
         constraint: Member must have length greater than or equal to {MIN_SESSION_ID_LENGTH}"
    )
}

/// Create the harness every case invokes, and answer its `harnessArn`.
async fn create_harness(router: &MultiServiceRouter) -> String {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/harnesses",
        Some(json!({
            "harnessName": "session_bound_probe",
            "executionRoleArn": ROLE_ARN,
            "model": {"bedrockModelConfig": {"modelId": MODEL_ID}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected HTTP 201 from CreateHarness, got {status} with {created}"
    );
    created["harness"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create reports the harness ARN, got {created}"))
        .to_string()
}

/// `InvokeHarness` with `session_id` in the session header, answering the status, the media
/// type and the body as they arrived.
async fn invoke(
    router: &MultiServiceRouter,
    harness_arn: &str,
    session_id: &str,
) -> (u16, String, Vec<u8>) {
    send(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/harnesses/invoke?harnessArn={}", label(harness_arn)),
        &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", session_id)],
        Some(json!({
            "messages": [{"role": "user", "content": [{"text": "what is 2 + 2?"}]}],
        })),
    )
    .await
}

/// The refusal body as JSON, and the `x-amzn-errortype` of the answer.
fn refusal(case: &str, body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected a JSON refusal body, got {:?} ({error})",
            String::from_utf8_lossy(body)
        )
    })
}

/// A session id shorter than the member admits is refused with the modelled
/// `ValidationException`, and one the member admits is served a turn.
#[tokio::test]
async fn a_session_id_outside_the_members_length_bound_is_refused() {
    let router = router();
    let harness_arn = create_harness(&router).await;

    // (case, the session id the invocation carries)
    let too_short: Vec<(&str, String)> = vec![
        ("one character", "a".to_string()),
        ("half the minimum", "s".repeat(MIN_SESSION_ID_LENGTH / 2)),
        (
            "one character short of the minimum",
            "a".repeat(MIN_SESSION_ID_LENGTH - 1),
        ),
        (
            "digits and separators, one short of the minimum",
            format!("0{}", "-9_8".repeat((MIN_SESSION_ID_LENGTH - 2) / 4)),
        ),
    ];

    for (case, session_id) in too_short {
        assert!(
            session_id.chars().count() < MIN_SESSION_ID_LENGTH,
            "case {case:?}: the row must be below the bound, got {} characters",
            session_id.chars().count()
        );
        let (status, media, body) = invoke(&router, &harness_arn, &session_id).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({media:?}) with {:?}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(
            media, "application/json",
            "case {case:?}: expected a JSON refusal rather than a stream, got {media:?}"
        );
        let refused = refusal(case, &body);
        assert_eq!(
            refused.get("__type").and_then(Value::as_str),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {refused:?}"
        );
        assert_eq!(
            refused.get("message").and_then(Value::as_str),
            Some(below_the_minimum().as_str()),
            "case {case:?}: expected the member and the bound and no value, got {refused:?}"
        );
        assert_eq!(
            refused.get("reason"),
            None,
            "case {case:?}: expected the message alone, the body the boundary answers every \
             constraint on this member with, got {refused:?}"
        );
    }

    // One character past the MAXIMUM is refused as well, which is the bound's other end.
    let (status, media, body) = invoke(
        &router,
        &harness_arn,
        &"a".repeat(MAX_SESSION_ID_LENGTH + 1),
    )
    .await;
    assert_eq!(
        status, 400,
        "one character past the maximum: expected HTTP 400, got {status} ({media:?}) with {:?}",
        String::from_utf8_lossy(&body)
    );
    let refused = refusal("one character past the maximum", &body);
    assert_eq!(
        refused.get("__type").and_then(Value::as_str),
        Some("ValidationException"),
        "one character past the maximum: expected ValidationException, got {refused:?}"
    );

    // And every value the member DOES admit is served a turn, so the refusal is about the
    // bound and not about the operation.
    let admitted: Vec<(&str, String)> = vec![
        ("the shortest id admitted", "a".repeat(MIN_SESSION_ID_LENGTH)),
        (
            "a hyphenated id inside the bound",
            format!("session-{}", "a".repeat(MIN_SESSION_ID_LENGTH)),
        ),
        ("the longest id admitted", "z".repeat(MAX_SESSION_ID_LENGTH)),
    ];

    for (case, session_id) in admitted {
        let (status, media, body) = invoke(&router, &harness_arn, &session_id).await;
        assert_eq!(
            (status, media.as_str()),
            (200, EVENT_STREAM),
            "case {case:?}: expected a served turn, got {status} ({media:?}) with {:?}",
            String::from_utf8_lossy(&body)
        );
    }
}
