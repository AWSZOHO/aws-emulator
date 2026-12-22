// SPDX-License-Identifier: CC0-1.0

//! The AgentCore RUNTIME a harness advertises, followed the way a client follows it, over
//! the wire path.
//!
//! RULE: a resource this control plane reports as running on another resource of the same
//! account is backed by that resource. A harness reports the runtime it runs on
//! (`HarnessAgentCoreRuntimeEnvironment$agentRuntimeId` / `$agentRuntimeArn`, both
//! `@required`) and the caller never names it, so the service provisions it: the id the
//! harness advertises IS an agent runtime of this account, `GetAgentRuntime` resolves it to
//! the same id and the same ARN the harness reported, and nothing else resolves it — a
//! HARNESS id handed to `GetAgentRuntime` is the modelled 404. When the harness goes, the
//! runtime the service provisioned for it goes too.
//!
//! The table spans what the rule generalises over: what the harness's create configures
//! about its environment (nothing at all, a network configuration of its own, a container
//! artifact of its own), none of which is what makes the reference resolve.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text, ACCOUNT, REGION};

/// The role every harness in this suite runs as. `executionRoleArn` is `@required` on
/// `CreateHarness`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/HarnessRole";

/// How long a row waits for a condition the clock owes, and how long it pauses between two
/// looks: the wait is for the CONDITION, so a slower host only looks again.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(25);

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

/// A `CreateHarness` body for `name`, with whatever else the row configures.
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

/// Read the harness until it reports `READY`, or a generous deadline passes.
async fn harness_ready(router: &MultiServiceRouter, harness_id: &str) -> Value {
    let started = Instant::now();
    loop {
        let (_, read) = send(router, "GET", &format!("/harnesses/{harness_id}"), None).await;
        if read["harness"]["status"] == json!("READY") || started.elapsed() > POLL_DEADLINE {
            return read["harness"].clone();
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE (see the module docs): the runtime a harness advertises resolves, under the id and
/// the ARN the harness reported.
#[tokio::test]
async fn the_runtime_a_harness_advertises_resolves_to_that_runtime() {
    let router = router();

    // (case, the members the create configures beyond the required ones)
    let rows: [(&str, Value); 3] = [
        ("a harness configured with nothing of its own", json!({})),
        (
            "a harness whose environment names a network configuration",
            json!({"environment": {"agentCoreRuntimeEnvironment": {
                "networkConfiguration": {"networkMode": "PUBLIC"}
            }}}),
        ),
        (
            "a harness carrying a container artifact of its own",
            json!({"environmentArtifact": {"containerConfiguration": {
                "containerUri": "public.ecr.aws/agentcore/harness:v1"
            }}}),
        ),
    ];

    for (index, (case, extra)) in rows.into_iter().enumerate() {
        let name = format!("runtimeHarness{index}");
        let (status, created) =
            send(&router, "POST", "/harnesses", Some(&harness_body(&name, extra))).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from CreateHarness, got {status} ({created})"
        );
        let harness_id = text(&created["harness"], "harnessId");
        let harness = harness_ready(&router, &harness_id).await;
        assert_eq!(
            harness["status"],
            json!("READY"),
            "case {case:?}: the harness must settle READY, got {harness}"
        );

        let environment = harness["environment"]["agentCoreRuntimeEnvironment"].clone();
        let runtime_id = text(&environment, "agentRuntimeId");
        let runtime_arn = text(&environment, "agentRuntimeArn");
        assert_eq!(
            runtime_arn,
            format!("arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:runtime/{runtime_id}"),
            "case {case:?}: the advertised ARN is the runtime's own, got {environment}"
        );

        // The reference followed: the runtime the harness named is a runtime of this
        // account, reporting the same id and the same ARN.
        let (status, runtime) = send(&router, "GET", &format!("/runtimes/{runtime_id}/"), None).await;
        assert_eq!(
            (
                status,
                text(&runtime, "agentRuntimeId"),
                text(&runtime, "agentRuntimeArn")
            ),
            (200, runtime_id.clone(), runtime_arn.clone()),
            "case {case:?}: GetAgentRuntime must resolve the advertised runtime, got {status} \
             ({runtime})"
        );
        assert_eq!(
            text(&runtime, "agentRuntimeName"),
            text(&environment, "agentRuntimeName"),
            "case {case:?}: the runtime reports the name the harness advertised, got {runtime}"
        );

        // The HARNESS's own id resolves no runtime: only the runtime the harness names does.
        let (status, missed) = send(&router, "GET", &format!("/runtimes/{harness_id}/"), None).await;
        assert_eq!(
            (status, error_code(&missed).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a harness id names no runtime, got {status} ({missed})"
        );
        assert_eq!(
            text(&missed, "message"),
            format!("Agent with agentId: {harness_id}, accountId: {ACCOUNT}, and version: null not found!"),
            "case {case:?}: expected the runtime family's not-found sentence, got {missed}"
        );
    }
}

/// RULE: the runtime the service provisioned FOR a harness goes with the harness — the
/// deletion is accepted the way an agent runtime's own is, so the runtime reports
/// `DELETING` from then on and is gone once the removal the clock owes it falls due.
#[tokio::test]
async fn the_harnesss_runtime_is_released_with_the_harness() {
    let router = router();
    let (status, created) = send(
        &router,
        "POST",
        "/harnesses",
        Some(&harness_body("releasedHarness", json!({}))),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected HTTP 201 from CreateHarness, got {status} ({created})"
    );
    let harness_id = text(&created["harness"], "harnessId");
    let harness = harness_ready(&router, &harness_id).await;
    let runtime_id = text(
        &harness["environment"]["agentCoreRuntimeEnvironment"],
        "agentRuntimeId",
    );

    let (status, read) = send(&router, "GET", &format!("/runtimes/{runtime_id}/"), None).await;
    assert_eq!(
        (status, text(&read, "status").as_str()),
        (200, "READY"),
        "setup: the harness's runtime is ready once the harness is, got {status} ({read})"
    );

    let (status, deleted) = send(&router, "DELETE", &format!("/harnesses/{harness_id}"), None).await;
    assert_eq!(
        status, 200,
        "case \"the harness is deleted\": expected HTTP 200, got {status} ({deleted})"
    );

    let (status, going) = send(&router, "GET", &format!("/runtimes/{runtime_id}/"), None).await;
    assert_eq!(
        (status, text(&going, "status").as_str()),
        (200, "DELETING"),
        "case \"the harness is deleted\": its runtime reports DELETING, got {status} ({going})"
    );

    // Once the removal the clock owes falls due, the runtime is gone — read for the
    // condition rather than for a span.
    let started = Instant::now();
    let gone = loop {
        let (status, answered) = send(&router, "GET", &format!("/runtimes/{runtime_id}/"), None).await;
        if status == 404 || started.elapsed() > POLL_DEADLINE {
            break (status, answered);
        }
        tokio::time::sleep(POLL_PAUSE).await;
    };
    assert_eq!(
        (gone.0, error_code(&gone.1).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"the removal falls due\": the runtime is gone, got {} ({})",
        gone.0,
        gone.1
    );
}
