// SPDX-License-Identifier: CC0-1.0

//! What an accepted `UpdatePolicyEngine` leaves behind, end to end over HTTP.
//!
//! The rule under test: a policy engine's update rewrites stored metadata only — the
//! description and the guardrail-provider registry are the only members
//! `UpdatePolicyEngineRequest` carries
//! (`smithy_query(query="operation",operation="UpdatePolicyEngine")`) — so the change is
//! complete when the call answers. The engine therefore never leaves `ACTIVE`, its answer
//! and every later read carry the metadata the call just wrote together with the provider
//! map every read of an engine reports ("The guardrail providers registered on this policy
//! engine, keyed by provider ID, including the built-in `BedrockGuardrails` provider",
//! `smithy_query(query="doc",shape="PolicyEngine",
//! member="policyInformationProviderConfiguration")`), and a further write arriving straight
//! afterwards is served rather than refused as a collision. Only the operations that bring
//! the engine into being or take it away — its create and its deletion — leave a transient
//! status for a caller to poll out.
//!
//! The rows differ along what the rule generalises over: which members the request changes
//! (a description value, a description wrapper carrying no value, no description member at
//! all, a provider registered, a provider unregistered, both at once, an empty request),
//! whether the engine held a description and a third-party provider beforehand, and how many
//! writes arrive one after the other.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// The provider ID of the built-in guardrail provider, which is on every engine and cannot
/// be named in a request.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";

/// The third-party provider the rows register and unregister. `CheckPoint` has a default URL
/// (`smithy_query(query="doc",shape="CreatePolicyInformationProviderConfiguration",
/// member="url")`), so a registration that names no URL is accepted for it.
const THIRD_PARTY_PROVIDER: &str = "CheckPoint";

/// An `ApiKeyCredentialProviderArn` inside the member's `@pattern`, which is what a
/// third-party provider is registered with.
const API_KEY_PROVIDER_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:000000000000:token-vault/default/apikeycredentialprovider/guardrails";

/// How long a row waits for the create's own clock-owed transition before it gives up. The
/// span itself is the policy plane's; this only bounds a hang, so it is generous.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The provider IDs the answer's `policyInformationProviderConfiguration` is keyed by,
    /// or `None` when the member is absent altogether.
    fn providers(&self) -> Option<BTreeSet<String>> {
        self.body
            .get("policyInformationProviderConfiguration")?
            .as_object()
            .map(|map| map.keys().cloned().collect())
    }

    /// Whether the built-in entry reports the checks a policy's guardrails block may name,
    /// which is what a client reads the map for.
    fn built_in_offers_checks(&self) -> bool {
        self.body
            .get("policyInformationProviderConfiguration")
            .and_then(|map| map.get(BUILT_IN_PROVIDER))
            .and_then(|entry| entry.get("providerCapabilities"))
            .and_then(Value::as_object)
            .is_some_and(|checks| !checks.is_empty())
    }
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
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

async fn create_policy_engine(router: &MultiServiceRouter, body: &Value) -> Answer {
    send(router, "POST", "/policy-engines", Some(body)).await
}

async fn get_policy_engine(router: &MultiServiceRouter, policy_engine_id: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/policy-engines/{policy_engine_id}"),
        None,
    )
    .await
}

async fn update_policy_engine(
    router: &MultiServiceRouter,
    policy_engine_id: &str,
    body: &Value,
) -> Answer {
    send(
        router,
        "PATCH",
        &format!("/policy-engines/{policy_engine_id}"),
        Some(body),
    )
    .await
}

async fn list_policy_engines(router: &MultiServiceRouter) -> Answer {
    send(router, "GET", "/policy-engines", None).await
}

/// Look again until the engine reports `ACTIVE`, which is what a caller polling the status
/// field does. The deadline only catches an engine that never settles at all.
async fn poll_until_active(router: &MultiServiceRouter, policy_engine_id: &str, case: &str) {
    let started = Instant::now();
    loop {
        let read = get_policy_engine(router, policy_engine_id).await;
        if read.status == 200 && read.text("status") == "ACTIVE" {
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the engine never reached ACTIVE, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `providerConfiguration` an update registers the third-party provider with.
fn register_third_party() -> Value {
    json!({
        THIRD_PARTY_PROVIDER: {
            "providerConfiguration": {
                "credentialProvider": {"apiKey": {"arn": API_KEY_PROVIDER_ARN}}
            }
        }
    })
}

/// The entry an update sends to take the third-party provider off the engine: "To remove the
/// provider from the policy engine, send an empty object"
/// (`smithy_query(query="doc",shape="UpdatedPolicyInformationProviderConfiguration")`).
fn unregister_third_party() -> Value {
    json!({THIRD_PARTY_PROVIDER: {}})
}

/// One row: an engine as the create left it, the update applied to it, and what the engine
/// holds afterwards.
struct Row {
    case: &'static str,
    /// `PolicyEngineName` is `^[A-Za-z][A-Za-z0-9_]*$`, 1..48.
    name: &'static str,
    /// The description the create stored, if any.
    before: Option<&'static str>,
    /// Whether the create already registered the third-party provider.
    provider_before: bool,
    /// The `UpdatePolicyEngine` body the row sends.
    patch: Value,
    /// The description the engine holds afterwards.
    expected_description: Option<&'static str>,
    /// Whether the third-party provider is registered afterwards.
    provider_after: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a description is set on an engine that had none",
            name: "Set_description",
            before: None,
            provider_before: false,
            patch: json!({"description": {"optionalValue": "Routes tool calls for the desk"}}),
            expected_description: Some("Routes tool calls for the desk"),
            provider_after: false,
        },
        Row {
            case: "a description replaces the one the create stored",
            name: "Replace_description",
            before: Some("as created"),
            provider_before: false,
            patch: json!({"description": {"optionalValue": "the replacement"}}),
            expected_description: Some("the replacement"),
            provider_after: false,
        },
        Row {
            case: "a wrapper carrying no value leaves the description alone",
            name: "Valueless_wrapper",
            before: Some("survives a wrapper with nothing in it"),
            provider_before: false,
            patch: json!({"description": {}}),
            expected_description: Some("survives a wrapper with nothing in it"),
            provider_after: false,
        },
        Row {
            case: "a provider registration leaves the description alone",
            name: "Register_provider",
            before: Some("kept through the registration"),
            provider_before: false,
            patch: json!({"policyInformationProviderConfiguration": register_third_party()}),
            expected_description: Some("kept through the registration"),
            provider_after: true,
        },
        Row {
            case: "an empty provider entry unregisters the provider",
            name: "Unregister_provider",
            before: None,
            provider_before: true,
            patch: json!({"policyInformationProviderConfiguration": unregister_third_party()}),
            expected_description: None,
            provider_after: false,
        },
        Row {
            case: "a description and a provider change in one call",
            name: "Both_at_once",
            before: Some("as created"),
            provider_before: false,
            patch: json!({
                "description": {"optionalValue": "set beside the provider"},
                "policyInformationProviderConfiguration": register_third_party(),
            }),
            expected_description: Some("set beside the provider"),
            provider_after: true,
        },
        Row {
            case: "a request that changes nothing",
            name: "Change_nothing",
            before: Some("as created"),
            provider_before: true,
            patch: json!({}),
            expected_description: Some("as created"),
            provider_after: true,
        },
    ]
}

impl Row {
    /// The `CreatePolicyEngine` body this row starts from.
    fn create_body(&self) -> Value {
        let mut body = json!({"name": self.name});
        if let Some(description) = self.before {
            body["description"] = json!(description);
        }
        if self.provider_before {
            body["policyInformationProviderConfiguration"] = json!({
                THIRD_PARTY_PROVIDER: {
                    "credentialProvider": {"apiKey": {"arn": API_KEY_PROVIDER_ARN}}
                }
            });
        }
        body
    }

    /// The provider IDs every read of the engine reports after the update: the built-in one,
    /// which belongs to the engine itself, plus the third-party one when it is registered.
    fn expected_providers(&self) -> BTreeSet<String> {
        let mut expected = BTreeSet::from([BUILT_IN_PROVIDER.to_string()]);
        if self.provider_after {
            expected.insert(THIRD_PARTY_PROVIDER.to_string());
        }
        expected
    }
}

/// An accepted update answers with the engine `ACTIVE` and carrying the metadata it just
/// wrote, that metadata reads back through `GetPolicyEngine` and `ListPolicyEngines`, and a
/// further write arriving straight afterwards is served.
#[tokio::test]
async fn an_accepted_update_is_complete_when_it_answers() {
    let router = router();
    let rows = rows();

    // Every engine is created first and then polled, so the rows share one create span
    // instead of waiting out one each.
    let mut ids = Vec::new();
    for row in &rows {
        let created = create_policy_engine(&router, &row.create_body()).await;
        assert_eq!(
            created.status, 202,
            "case {:?}: the engine must be created, got {} ({})",
            row.case, created.status, created.body
        );
        ids.push(created.text("policyEngineId"));
    }
    for (row, policy_engine_id) in rows.iter().zip(&ids) {
        poll_until_active(&router, policy_engine_id, row.case).await;
    }

    for (row, policy_engine_id) in rows.iter().zip(&ids) {
        let updated = update_policy_engine(&router, policy_engine_id, &row.patch).await;
        assert_eq!(
            updated.status, 202,
            "case {:?}: expected HTTP 202 from UpdatePolicyEngine, got {} ({})",
            row.case, updated.status, updated.body
        );
        assert_eq!(
            updated.text("status"),
            "ACTIVE",
            "case {:?}: the change is complete when the call answers, so the engine is \
             reported ACTIVE, got {}",
            row.case,
            updated.body
        );
        assert_eq!(
            updated.body.get("statusReasons").cloned(),
            Some(json!([])),
            "case {:?}: nothing failed, so the status carries no reason, got {}",
            row.case,
            updated.body
        );
        assert_eq!(
            updated
                .body
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string),
            row.expected_description.map(str::to_string),
            "case {:?}: expected the description {:?}, got {}",
            row.case,
            row.expected_description,
            updated.body
        );
        assert_eq!(
            updated.providers(),
            Some(row.expected_providers()),
            "case {:?}: expected the provider map keyed by {:?}, got {}",
            row.case,
            row.expected_providers(),
            updated.body
        );
        assert!(
            updated.built_in_offers_checks(),
            "case {:?}: the built-in entry reports the checks it offers, got {}",
            row.case,
            updated.body
        );

        // The read-after-write: nothing the update reported was invented for that one answer.
        let read = get_policy_engine(&router, policy_engine_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the engine must read back, got {} ({})",
            row.case, read.status, read.body
        );
        for member in [
            "policyEngineId",
            "name",
            "policyEngineArn",
            "status",
            "statusReasons",
            "description",
            "createdAt",
            "updatedAt",
            "policyInformationProviderConfiguration",
        ] {
            assert_eq!(
                read.body.get(member),
                updated.body.get(member),
                "case {:?}: the read reports the {member} the update did, got {}",
                row.case,
                read.body
            );
        }

        // A further write arriving straight after the accepted one is served, because the
        // engine is not left busy by a change that is already done.
        let again = update_policy_engine(
            &router,
            policy_engine_id,
            &json!({"description": {"optionalValue": "written straight afterwards"}}),
        )
        .await;
        assert_eq!(
            (again.status, again.text("description")),
            (202, "written straight afterwards".to_string()),
            "case {:?}: a write straight after an accepted one is served, got {} ({})",
            row.case,
            again.status,
            again.body
        );
    }

    // And the listing projects every engine exactly as its own read does, so the page a
    // client enumerates carries the same provider catalogue and the same metadata.
    let listed = list_policy_engines(&router).await;
    assert_eq!(
        listed.status, 200,
        "the listing must be served, got {} ({})",
        listed.status, listed.body
    );
    let entries = listed
        .body
        .get("policyEngines")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        rows.len(),
        "the listing reports every engine these rows created, got {}",
        listed.body
    );
    for (row, policy_engine_id) in rows.iter().zip(&ids) {
        let entry = entries
            .iter()
            .find(|entry| entry.get("policyEngineId").and_then(Value::as_str) == Some(policy_engine_id))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the listing must carry the engine {policy_engine_id}, got {}",
                    row.case, listed.body
                )
            });
        let read = get_policy_engine(&router, policy_engine_id).await;
        assert_eq!(
            entry.get("policyInformationProviderConfiguration"),
            read.body.get("policyInformationProviderConfiguration"),
            "case {:?}: the listed entry reports the provider map the read does, got {entry}",
            row.case
        );
        assert_eq!(
            entry.get("description"),
            read.body.get("description"),
            "case {:?}: the listed entry reports the description the read does, got {entry}",
            row.case
        );
    }
}
