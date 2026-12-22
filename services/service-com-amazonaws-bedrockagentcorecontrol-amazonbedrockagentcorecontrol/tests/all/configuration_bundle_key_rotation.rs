// SPDX-License-Identifier: CC0-1.0

//! What a configuration bundle is ENCRYPTED under, driven end to end over the wire path
//! with AWS KMS mounted beside the control plane.
//!
//! RULE: a bundle is one encrypted resource rather than a pile of independently wrapped
//! commits, and the key it is wrapped under has to be a key this account holds.
//!
//! * a commit naming a `kmsKeyArn` KMS resolves no key for is REFUSED with the modelled
//!   `ValidationException` and mints no version at all — a bundle pointed at a key that is
//!   not there could never be unwrapped;
//! * a commit that ROTATES the bundle to another key re-wraps the versions written before
//!   it, so a version read back after the rotation reports the key the bundle is under now.
//!
//! The rows span what the rule generalises over: a bundle created under a key and one
//! created under none, a rotation onto a second key and a third, and the versions a
//! rotation re-wraps read back through both reads that report a key.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// How this service words a `kmsKeyArn` naming no key of this account: that the key was
/// not found, and which key it was.
fn key_not_found(kms_key_arn: &str) -> String {
    format!("The KMS key was not found: {kms_key_arn} does not exist")
}

/// A `KmsKeyArn` naming no key at all: the form the member's pattern publishes, with a key
/// id nothing minted.
const ABSENT_KEY_ARN: &str =
    "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-4000-8000-000000000000";

/// The control plane with KMS beside it on one shared engine, so the key a commit names is
/// resolved against keys that service really holds.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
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

/// Create one customer managed key in the emulator's own KMS and answer its ARN.
async fn created_key(router: &MultiServiceRouter, description: &str) -> String {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/kms/aws4_request, \
         SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("authorization", authorization)
        .header("host", "kms.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "TrentService.CreateKey")
        .body(Bytes::from(
            serde_json::to_vec(&json!({"Description": description}))
                .expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "setup: KMS must create the key, got {}",
        String::from_utf8_lossy(response.body())
    );
    let body: Value = serde_json::from_slice(response.body()).expect("a JSON answer");
    body["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the created key reports an ARN, got {body}"))
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Create one bundle and answer `(bundleId, the initial versionId)`.
async fn bundle(router: &MultiServiceRouter, name: &str, kms_key_arn: Option<&str>) -> (String, String) {
    let mut body = json!({
        "bundleName": name,
        "components": {"agent": {"configuration": {"model": "a-model"}}},
        "commitMessage": "initial import",
    });
    if let Some(kms_key_arn) = kms_key_arn {
        body["kmsKeyArn"] = json!(kms_key_arn);
    }
    let (status, created) = send(router, "POST", "/configuration-bundles/create", Some(&body)).await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected HTTP 201 from CreateConfigurationBundle, got {status} \
         ({created})"
    );
    (text(&created, "bundleId"), text(&created, "versionId"))
}

/// The `kmsKeyArn` a version reports, read back through the version's own route.
async fn version_key(router: &MultiServiceRouter, bundle_id: &str, version_id: &str) -> Value {
    let (status, version) = send(
        router,
        "GET",
        &format!("/configuration-bundles/{bundle_id}/versions/{version_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "reading version {version_id:?}: expected HTTP 200, got {status} ({version})"
    );
    version["kmsKeyArn"].clone()
}

/// RULE: a create or a commit naming a key this account holds none of is refused, and the
/// bundle keeps exactly the versions it had.
#[tokio::test]
async fn a_commit_naming_no_key_of_this_account_is_refused() {
    let router = router();
    let key = created_key(&router, "the bundle's key").await;

    // The CREATE half of the rule: a bundle is never minted wrapped under a key KMS
    // resolves nothing for, and the account holds no bundle of that name afterwards.
    let (status, refused) = send(
        &router,
        "POST",
        "/configuration-bundles/create",
        Some(&json!({
            "bundleName": "createdunderabsentkey",
            "components": {"agent": {"configuration": {"model": "a-model"}}},
            "commitMessage": "initial import",
            "kmsKeyArn": ABSENT_KEY_ARN,
        })),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str(), text(&refused, "message")),
        (400, "ValidationException", key_not_found(ABSENT_KEY_ARN)),
        "case \"a create naming no key\": expected the modelled 400, got {status} ({refused})"
    );
    // Nothing was minted, so the name the refused create carried is free: the same create
    // under a key this account holds is served rather than conflicting.
    let (status, created) = send(
        &router,
        "POST",
        "/configuration-bundles/create",
        Some(&json!({
            "bundleName": "createdunderabsentkey",
            "components": {"agent": {"configuration": {"model": "a-model"}}},
            "commitMessage": "initial import",
            "kmsKeyArn": key,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case \"a create naming no key\": the refused create left no bundle behind, got \
         {status} ({created})"
    );

    // (case, the key the bundle was created under)
    let rows: [(&str, Option<&str>); 2] = [
        ("a bundle created under no key", None),
        ("a bundle created under a key of this account", Some(key.as_str())),
    ];

    for (index, (case, created_under)) in rows.into_iter().enumerate() {
        let (bundle_id, initial_version) =
            bundle(&router, &format!("absentkey{index}"), created_under).await;
        let (status, refused) = send(
            &router,
            "PUT",
            &format!("/configuration-bundles/{bundle_id}"),
            Some(&json!({
                "parentVersionIds": [initial_version.clone()],
                "components": {"agent": {"configuration": {"model": "a-model"}}},
                "commitMessage": "point it at a key that is not there",
                "kmsKeyArn": ABSENT_KEY_ARN,
            })),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str(), text(&refused, "message")),
            (400, "ValidationException", key_not_found(ABSENT_KEY_ARN)),
            "case {case:?}: expected the modelled 400 naming no key, got {status} ({refused})"
        );

        // Nothing was committed: the bundle still reports the version its create minted,
        // under the key it was created with.
        let (status, read) = send(
            &router,
            "GET",
            &format!("/configuration-bundles/{bundle_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, text(&read, "versionId")),
            (200, initial_version.clone()),
            "case {case:?}: a refused commit mints no version, got {status} ({read})"
        );
        assert_eq!(
            version_key(&router, &bundle_id, &initial_version).await,
            created_under.map_or(Value::Null, |key| json!(key)),
            "case {case:?}: the version keeps the key it was written under"
        );
    }
}

/// RULE: a commit that rotates the bundle onto another key re-wraps every version the
/// bundle already holds, so a version written before the rotation reports the key the
/// bundle is under now.
#[tokio::test]
async fn a_key_rotation_rewraps_the_versions_written_before_it() {
    let router = router();
    let first_key = created_key(&router, "the first key").await;
    let second_key = created_key(&router, "the second key").await;
    let third_key = created_key(&router, "the third key").await;

    let (bundle_id, initial_version) = bundle(&router, "rotated", Some(&first_key)).await;
    assert_eq!(
        version_key(&router, &bundle_id, &initial_version).await,
        json!(first_key),
        "setup: the initial version is wrapped under the key the create named"
    );

    // (case, the key the commit rotates to, the versions that must report it afterwards)
    let rotations: [(&str, &str); 2] = [
        ("a rotation onto the second key", second_key.as_str()),
        ("a rotation onto a third key", third_key.as_str()),
    ];

    let mut written: Vec<String> = vec![initial_version.clone()];
    let mut parent = initial_version;
    for (case, key) in rotations {
        let (status, committed) = send(
            &router,
            "PUT",
            &format!("/configuration-bundles/{bundle_id}"),
            Some(&json!({
                "parentVersionIds": [parent.clone()],
                "components": {"agent": {"configuration": {"model": "a-model"}}},
                "commitMessage": "rotate the key",
                "kmsKeyArn": key,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the rotation to be served, got {status} ({committed})"
        );
        parent = text(&committed, "versionId");
        written.push(parent.clone());

        // Every version the bundle holds — the ones written before the rotation included —
        // reports the key the bundle is under now.
        for version_id in &written {
            assert_eq!(
                version_key(&router, &bundle_id, version_id).await,
                json!(key),
                "case {case:?}: version {version_id:?} must report the key the bundle is now \
                 wrapped under"
            );
        }

        // The read that reports the bundle at a version says the same.
        let (status, read) = send(
            &router,
            "GET",
            &format!("/configuration-bundles/{bundle_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, read["kmsKeyArn"].clone()),
            (200, json!(key)),
            "case {case:?}: the bundle read reports the key it is wrapped under, got ({read})"
        );
    }
}
