// SPDX-License-Identifier: CC0-1.0

//! WHEN a credential provider's `lastUpdatedTime` moves, driven end to end over the wire
//! path with Secrets Manager mounted beside the control plane.
//!
//! RULE: `lastUpdatedTime` reports when the PROVIDER last changed. An update that leaves
//! every member the provider reports exactly as it was has changed nothing about the
//! provider — rotating the key inside the one secret the provider already names changes the
//! CREDENTIAL, not the provider — so both instants stay where they were, and the item
//! `ListApiKeyCredentialProviders` reports keeps matching `GetApiKeyCredentialProvider`
//! field for field. An update that moves the key to another secret, or changes the source
//! or the JSON key the value is read under, DOES change the provider, and dates it at the
//! change.
//!
//! The rows span what the rule generalises over: a key-only rotation (once and twice over),
//! and an update that re-states the same managed source, against one that points the
//! provider at a secret of the caller's own.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The emulator the rows run against: the control plane and Secrets Manager on one shared
/// engine, because a managed provider's key lives in a secret that service really holds.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
    );
    router
}

async fn control(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header("content-type", "application/json")
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The two instants a provider reports, as the read and the list item carry them.
fn instants(body: &Value) -> (Value, Value) {
    (body["createdTime"].clone(), body["lastUpdatedTime"].clone())
}

/// The item the listing reports for `name`.
async fn listed(router: &MultiServiceRouter, name: &str) -> Value {
    let (status, page) = control(
        router,
        "/identities/ListApiKeyCredentialProviders",
        &json!({}),
    )
    .await;
    assert_eq!(status, 200, "the listing must answer HTTP 200, got {page}");
    page["credentialProviders"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["name"] == json!(name))
                .cloned()
        })
        .unwrap_or_else(|| panic!("the listing must report the provider {name:?}, got {page}"))
}

/// RULE (see the module docs): an update that supplies only a new API key leaves both
/// instants where they were, and the list item keeps agreeing with the get.
#[tokio::test]
async fn a_key_only_rotation_leaves_the_providers_instants_alone() {
    let router = router();
    let name = "rotatedProvider";
    let (status, created) = control(
        &router,
        "/identities/CreateApiKeyCredentialProvider",
        &json!({"name": name, "apiKey": "the-first-key"}),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected the create to be served, got {status} ({created})"
    );

    let (status, before) = control(
        &router,
        "/identities/GetApiKeyCredentialProvider",
        &json!({"name": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the read to be served, got {status} ({before})"
    );
    let first = instants(&before);
    let item_before = listed(&router, name).await;
    assert_eq!(
        instants(&item_before),
        first,
        "setup: the list item reports the instants the get does, got {item_before}"
    );

    // (case, the update body). Each leaves every member the provider reports exactly as it
    // was: only the key inside the one managed secret changes.
    let rows: [(&str, Value); 3] = [
        (
            "a new key alone",
            json!({"name": name, "apiKey": "the-second-key"}),
        ),
        (
            "another new key, so the rule holds over repeats",
            json!({"name": name, "apiKey": "the-third-key"}),
        ),
        (
            "a new key with the managed source re-stated",
            json!({"name": name, "apiKey": "the-fourth-key", "apiKeySecretSource": "MANAGED"}),
        ),
    ];

    for (case, body) in rows {
        let (status, updated) = control(
            &router,
            "/identities/UpdateApiKeyCredentialProvider",
            &body,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} ({updated})"
        );
        assert_eq!(
            instants(&updated),
            first,
            "case {case:?}: the update reports the instants it found, got {updated}"
        );

        let (status, after) = control(
            &router,
            "/identities/GetApiKeyCredentialProvider",
            &json!({"name": name}),
        )
        .await;
        assert_eq!(
            (status, instants(&after)),
            (200, first.clone()),
            "case {case:?}: a key-only rotation moves neither instant, got {status} ({after})"
        );

        let item = listed(&router, name).await;
        assert_eq!(
            item,
            json!({
                "name": after["name"].clone(),
                "credentialProviderArn": after["credentialProviderArn"].clone(),
                "createdTime": after["createdTime"].clone(),
                "lastUpdatedTime": after["lastUpdatedTime"].clone(),
            }),
            "case {case:?}: the list item must match the get field for field, got {item} \
             against {after}"
        );
    }
}
