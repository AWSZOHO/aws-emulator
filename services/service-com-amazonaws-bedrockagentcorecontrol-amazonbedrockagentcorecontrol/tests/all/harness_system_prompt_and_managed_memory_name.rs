// SPDX-License-Identifier: CC0-1.0

//! Two things every harness representation carries, driven end to end over the wire path (a
//! `restJson1` request through the multi-service router into the mounted service), so what
//! is asserted is what a client sees.
//!
//! RULE 1 — `systemPrompt` is `@required` on `Harness` and optional on
//! `CreateHarnessRequest` (`smithy_query(query="shape",shape="Harness,CreateHarnessRequest",\
//! model_path="services/\
//! service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/\
//! com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`), so every
//! operation that reports a harness reports the content blocks the create stored for it:
//! the caller's, element for element and in the order given, or — for a create that names
//! the member not at all — the single text block the service's own default prompt is. The
//! list is stored once, so `CreateHarness`, `GetHarness` and `DeleteHarness` cannot report
//! different prompts for one harness.
//!
//! RULE 2 — the AgentCore Memory the service manages for a harness carries the HARNESS's
//! own name: `MemoryArn` is
//! `^arn:aws:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:memory/[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$`
//! (`smithy_query shape=HarnessManagedMemoryConfiguration`), and the `memory/` segment of
//! the ARN the harness reports is that name followed by the 10-character suffix the id is
//! minted with — so `GetMemory` resolves it and reports the same name. The fixed prefix the
//! service puts on the AgentCore RUNTIME it manages is the runtime's alone and does not
//! reach the memory.
//!
//! The rows span what each rule generalises over: how many content blocks the create names
//! (none, one, three, an explicitly empty list) and which operation reports them; and, for
//! the memory, how long the harness name is (one character, the ordinary case, the 40
//! characters `HarnessName`'s pattern bounds it at) and whether the create configures the
//! managed memory itself.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/HarnessRole";

/// The fixed text the service puts before a harness's own name when it names the AgentCore
/// Runtime it manages for that harness — the prefix that must NOT reach the memory.
const MANAGED_RUNTIME_PREFIX: &str = "harness_";

/// How many characters the service's minted resource suffix carries: `MemoryArn`'s pattern
/// ends in `-[a-zA-Z0-9]{10}`.
const MINTED_SUFFIX_LENGTH: usize = 10;

/// One answer: the status, the error code and the parsed body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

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
    Answer {
        status: response.status().as_u16(),
        code: response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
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

/// Create a harness named `name` carrying `extra` beside the two `@required` members, and
/// return the harness the create reported.
async fn create(router: &MultiServiceRouter, case: &str, name: &str, extra: Value) -> Value {
    let mut body = json!({"harnessName": name, "executionRoleArn": ROLE_ARN});
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            body[key] = value;
        }
    }
    let answer = send(router, "POST", "/harnesses", Some(&body)).await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: the create is served, got {} {:?} with {}",
        answer.status, answer.code, answer.body
    );
    at(&answer.body, "/harness")
}

/// The `harnessId` a reported harness carries.
fn harness_id_of(case: &str, harness: &Value) -> String {
    harness["harnessId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a harnessId, got {harness}"))
        .to_string()
}

/// RULE 1: the `systemPrompt` every harness representation reports is the list the create
/// stored — the caller's blocks in the order given, or the service's own default block for
/// a create that names the member not at all.
#[tokio::test]
async fn every_harness_representation_reports_the_system_prompt_the_create_stored() {
    // (case, the `systemPrompt` the create carries (`None` names the member not at all),
    //  how many blocks the harness must then report)
    let rows: Vec<(&str, &str, Option<Value>, usize)> = vec![
        (
            "the member is not named, so the service's own prompt is stored",
            "defaultPromptHarness",
            None,
            1,
        ),
        (
            "one block, the ordinary case",
            "onePromptHarness",
            Some(json!([{"text": "You are a careful assistant."}])),
            1,
        ),
        (
            "three blocks, which keep the order they were given in",
            "threePromptHarness",
            Some(json!([
                {"text": "First, read the request."},
                {"text": "Then, plan the work."},
                {"text": "Only then, call a tool."}
            ])),
            3,
        ),
        (
            "an empty list, which is the caller's own",
            "emptyPromptHarness",
            Some(json!([])),
            0,
        ),
    ];

    for (case, name, requested, blocks) in rows {
        let router = router();
        let extra = requested
            .clone()
            .map_or_else(|| json!({}), |prompt| json!({ "systemPrompt": prompt }));
        let created = create(&router, case, name, extra).await;
        let id = harness_id_of(case, &created);
        let reported = at(&created, "/systemPrompt");

        let elements = reported.as_array().unwrap_or_else(|| {
            panic!("case {case:?}: systemPrompt is `@required`, so it is reported as a list, got {created}")
        });
        assert_eq!(
            elements.len(),
            blocks,
            "case {case:?}: expected {blocks} content block(s), got {reported}"
        );
        match &requested {
            // A list the caller named is the caller's own, element for element and in order.
            Some(prompt) => assert_eq!(
                &reported, prompt,
                "case {case:?}: the harness reports the blocks the create carried, got {reported}"
            ),
            // The service's default is one text block whose text is the service's own: no
            // member of the request names it, and it is a prompt, so it is not empty.
            None => {
                let text = at(&reported, "/0/text");
                assert!(
                    text.as_str().is_some_and(|text| !text.is_empty()),
                    "case {case:?}: the default block carries the service's own prompt text, \
                     got {reported}"
                );
            }
        }

        // The list is stored once, so every operation that reports a harness reports it.
        let read = send(&router, "GET", &format!("/harnesses/{id}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored harness reads back, got {} {:?} with {}",
            read.status, read.code, read.body
        );
        assert_eq!(
            at(&read.body, "/harness/systemPrompt"),
            reported,
            "case {case:?}: GetHarness reports the prompt the create stored, got {}",
            read.body
        );
        let deleted = send(&router, "DELETE", &format!("/harnesses/{id}"), None).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: the delete is served, got {} {:?} with {}",
            deleted.status, deleted.code, deleted.body
        );
        assert_eq!(
            at(&deleted.body, "/harness/systemPrompt"),
            reported,
            "case {case:?}: DeleteHarness reports the prompt the harness held, got {}",
            deleted.body
        );
    }
}

/// RULE 2: the managed memory a harness reports carries the harness's own name — the ARN's
/// `memory/` segment is that name plus the minted suffix, and `GetMemory` resolves it under
/// the same name — while the AgentCore Runtime the service manages keeps its own prefix.
#[tokio::test]
async fn the_managed_memory_carries_the_harness_name_and_the_runtime_keeps_the_prefix() {
    // (case, the harness name, what the create carries beside the required pair)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "the shortest name HarnessName's pattern admits",
            "h".to_string(),
            json!({}),
        ),
        (
            "an ordinary name, with the underscore the pattern allows",
            "probe_memory_harness".to_string(),
            json!({}),
        ),
        (
            "exactly 40 characters, the bound HarnessName sets",
            format!("h{}", "a".repeat(39)),
            json!({}),
        ),
        (
            "a managed memory the create configures itself",
            "configuredMemoryHarness".to_string(),
            json!({"memory": {"managedMemoryConfiguration": {
                "strategies": ["EPISODIC"],
                "eventExpiryDuration": 7
            }}}),
        ),
    ];

    for (case, name, extra) in rows {
        let router = router();
        let created = create(&router, case, &name, extra).await;
        let arn = at(&created, "/memory/managedMemoryConfiguration/arn")
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a managed memory is reported with its ARN, got {created}")
            })
            .to_string();

        let memory_id = arn
            .rsplit('/')
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: a MemoryArn ends in its memoryId, got {arn}"))
            .to_string();
        let expected_prefix = format!("{name}-");
        assert!(
            memory_id.starts_with(&expected_prefix)
                && memory_id.len() == expected_prefix.len() + MINTED_SUFFIX_LENGTH,
            "case {case:?}: the memory is named for the harness, so its id is {expected_prefix:?} \
             plus {MINTED_SUFFIX_LENGTH} characters, got {memory_id:?}"
        );
        assert!(
            !memory_id.starts_with(MANAGED_RUNTIME_PREFIX),
            "case {case:?}: the runtime's prefix does not reach the memory, got {memory_id:?}"
        );
        let expected_arn = format!(
            "arn:aws:bedrock-agentcore:{REGION}:{}:memory/{memory_id}",
            engine::EMULATOR_ACCOUNT_ID
        );
        assert_eq!(
            arn, expected_arn,
            "case {case:?}: expected the memory ARN {expected_arn:?}, got {arn:?}"
        );

        // The ARN is the client's handle on the memory: the memory it names exists, under
        // the name the harness says it has.
        let answer = send(
            &router,
            "GET",
            &format!("/memories/{memory_id}/details"),
            None,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the memory the harness manages resolves, got {} {:?} with {}",
            answer.status, answer.code, answer.body
        );
        assert_eq!(
            at(&answer.body, "/memory/name"),
            json!(name),
            "case {case:?}: the memory carries the harness's own name, got {}",
            answer.body
        );
        assert_eq!(
            at(&answer.body, "/memory/arn"),
            json!(arn),
            "case {case:?}: the memory reports the ARN the harness carries, got {}",
            answer.body
        );

        // The runtime the harness runs on keeps the prefix the service names it under, so
        // the two managed resources are named apart.
        assert_eq!(
            at(
                &created,
                "/environment/agentCoreRuntimeEnvironment/agentRuntimeName"
            ),
            json!(format!("{MANAGED_RUNTIME_PREFIX}{name}")),
            "case {case:?}: the managed runtime keeps the service's prefix, got {created}"
        );
    }
}
