// SPDX-License-Identifier: CC0-1.0

//! The KMS binding a write of this service leaves behind.
//!
//! Every request shape of this service that carries `encryptionConfiguration` carries it
//! as an OPTIONAL member of a request that fully specifies the resource it writes — the
//! creates mint one and the updates are `@idempotent` PUTs over it — so the request
//! states the encryption the resource is to HAVE: the binding takes exactly what the
//! request's `encryptionConfiguration` carries, and a request that carries none leaves
//! the resource with no binding at all.
//!
//! The suites are TABLE-driven over what that rule generalises over: which operation
//! writes the binding (`UpdateBlueprint`, `CreateBlueprint`,
//! `UpdateDataAutomationProject`), whether the request carries the member, whether the
//! carried configuration names an encryption context, and what the resource held before
//! the write (nothing, a key, a key and a context).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, string_at};

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`): `can_handle` resolves the route key from it.
fn authorization() -> String {
    "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/us-east-1/bedrock/aws4_request, \
     SignedHeaders=host, Signature=0123456789abcdef"
        .to_string()
}

/// The emulator under test: one shared engine, one mounted service, request
/// authentication off so the suite signs nothing for real.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one request and return its status and decoded JSON body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// One member of an answered body, with an explicit JSON `null` read as ABSENT — the
/// two forms a cleared optional member can take on the wire.
fn optional_member<'a>(value: &'a Value, member: &str) -> Option<&'a Value> {
    match value.get(member) {
        None | Some(Value::Null) => None,
        Some(present) => Some(present),
    }
}

/// Assert that `resource` reports exactly the binding `expected` describes: the
/// `kmsKeyId` and `kmsEncryptionContext` of the `encryptionConfiguration` the write
/// carried, and neither member at all when it carried none.
fn assert_binding(resource: &Value, expected: Option<&Value>, case: &str, what: &str) {
    let key = optional_member(resource, "kmsKeyId").and_then(Value::as_str);
    let expected_key = expected.map(|config| string_at(config, "kmsKeyId", case));
    assert_eq!(
        key.map(str::to_string),
        expected_key,
        "case {case:?}: {what} must report the kmsKeyId the write carried \
         (none when it carried no encryptionConfiguration), got {resource:?}"
    );

    let context = optional_member(resource, "kmsEncryptionContext");
    let expected_context =
        expected.and_then(|config| optional_member(config, "kmsEncryptionContext"));
    assert_eq!(
        context, expected_context,
        "case {case:?}: {what} must report the kmsEncryptionContext the write carried \
         (none when it carried none), got {resource:?}"
    );
}

/// A KMS key ARN of the form the service's own `kmsKeyId` member takes.
fn key(id: &str) -> Value {
    json!({ "kmsKeyId": format!("arn:aws:kms:us-east-1:000000000000:key/{id}") })
}

/// The same, with an encryption context.
fn key_with_context(id: &str, context: Value) -> Value {
    json!({
        "kmsKeyId": format!("arn:aws:kms:us-east-1:000000000000:key/{id}"),
        "kmsEncryptionContext": context,
    })
}

/// One row: the `encryptionConfiguration` the create carried, then one per update to
/// apply in order. `None` means the member is ABSENT from that request.
struct BlueprintCase {
    case: &'static str,
    created: Option<Value>,
    updates: Vec<Option<Value>>,
}

fn blueprint_cases() -> Vec<BlueprintCase> {
    vec![
        BlueprintCase {
            case: "created with a key, update names none",
            created: Some(key("abcd-1234")),
            updates: vec![None],
        },
        BlueprintCase {
            case: "created with a key and a context, update names none",
            created: Some(key_with_context("beef-5678", json!({ "tenant": "acme" }))),
            updates: vec![None],
        },
        BlueprintCase {
            case: "created with none, update names a key, next update names none",
            created: None,
            updates: vec![Some(key("cafe-9012")), None],
        },
        BlueprintCase {
            case: "update replaces the key, then adds a context, then drops both",
            created: Some(key("abcd-1234")),
            updates: vec![
                Some(key("dead-3456")),
                Some(key_with_context(
                    "dead-3456",
                    json!({ "tenant": "beta", "stage": "two" }),
                )),
                None,
            ],
        },
        BlueprintCase {
            case: "update drops only the context it was created with",
            created: Some(key_with_context("face-7890", json!({ "tenant": "gamma" }))),
            updates: vec![Some(key("face-7890"))],
        },
        BlueprintCase {
            case: "created with none, update names none",
            created: None,
            updates: vec![None],
        },
    ]
}

#[tokio::test]
async fn a_blueprint_write_leaves_exactly_the_binding_the_request_carried() {
    let router = emulator();

    for (index, spec) in blueprint_cases().into_iter().enumerate() {
        let case = spec.case;
        let mut create_body = json!({
            "blueprintName": format!("encryption-bp-{index}"),
            "type": "DOCUMENT",
            "schema": r#"{"class":"invoice"}"#,
        });
        if let Some(configuration) = &spec.created {
            create_body["encryptionConfiguration"] = configuration.clone();
        }
        let (status, payload) = call(&router, "PUT", "/blueprints/", &create_body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the blueprint to update must be created, got {status} with {payload:?}"
        );
        let created = payload
            .get("blueprint")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: CreateBlueprint returned no blueprint"));
        let arn = string_at(&created, "blueprintArn", case);
        assert_binding(&created, spec.created.as_ref(), case, "CreateBlueprint");

        let uri = format!("/blueprints/{}/", encode_label(&arn));
        for (step, configuration) in spec.updates.iter().enumerate() {
            let mut body = json!({ "schema": format!(r#"{{"class":"invoice","v":{step}}}"#) });
            if let Some(configuration) = configuration {
                body["encryptionConfiguration"] = configuration.clone();
            }
            let (status, payload) = call(&router, "PUT", &uri, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?} step {step}: expected UpdateBlueprint 200, \
                 got {status} with {payload:?}"
            );
            let updated = payload.get("blueprint").cloned().unwrap_or_else(|| {
                panic!("case {case:?} step {step}: UpdateBlueprint returned no blueprint")
            });
            assert_binding(
                &updated,
                configuration.as_ref(),
                case,
                &format!("UpdateBlueprint step {step}"),
            );

            // ROUND TRIP: the binding is PERSISTED, not just echoed.
            let (status, payload) = call(&router, "POST", &uri, &json!({})).await;
            assert_eq!(
                status, 200,
                "case {case:?} step {step}: expected GetBlueprint 200, got {status}"
            );
            let fetched = payload
                .get("blueprint")
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?} step {step}: GetBlueprint read nothing"));
            assert_binding(
                &fetched,
                configuration.as_ref(),
                case,
                &format!("GetBlueprint after step {step}"),
            );
            assert_eq!(
                string_at(&fetched, "blueprintName", case),
                format!("encryption-bp-{index}"),
                "case {case:?} step {step}: an update must not move the blueprint's \
                 identity: {fetched:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_project_update_leaves_exactly_the_binding_the_request_carried() {
    let router = emulator();

    // The SAME rule through the other `@idempotent` PUT that carries the member, so the
    // two cannot answer it differently.
    let cases: &[(&str, Option<Value>, Option<Value>)] = &[
        (
            "created with a key, update names none",
            Some(key("abcd-1234")),
            None,
        ),
        (
            "created with none, update names a key and a context",
            None,
            Some(key_with_context("cafe-9012", json!({ "tenant": "acme" }))),
        ),
        (
            "update replaces the key it was created with",
            Some(key_with_context("beef-5678", json!({ "tenant": "acme" }))),
            Some(key("dead-3456")),
        ),
    ];
    let standard_output = json!({
        "image": {
            "extraction": {
                "category": { "state": "DISABLED" },
                "boundingBox": { "state": "DISABLED" }
            }
        }
    });

    for (index, (case, created, updated)) in cases.iter().enumerate() {
        let mut create_body = json!({
            "projectName": format!("encryption-project-{index}"),
            "standardOutputConfiguration": standard_output,
        });
        if let Some(configuration) = created {
            create_body["encryptionConfiguration"] = configuration.clone();
        }
        let (status, payload) =
            call(&router, "PUT", "/data-automation-projects/", &create_body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the project to update must be created, got {status} with {payload:?}"
        );
        let arn = string_at(&payload, "projectArn", case);

        let uri = format!("/data-automation-projects/{}/", encode_label(&arn));
        let mut body = json!({ "standardOutputConfiguration": standard_output });
        if let Some(configuration) = updated {
            body["encryptionConfiguration"] = configuration.clone();
        }
        let (status, payload) = call(&router, "PUT", &uri, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateDataAutomationProject 200, \
             got {status} with {payload:?}"
        );

        let (status, payload) = call(&router, "POST", &uri, &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetDataAutomationProject 200, got {status} with {payload:?}"
        );
        let project = payload
            .get("project")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: GetDataAutomationProject read nothing"));
        assert_binding(
            &project,
            updated.as_ref(),
            case,
            "GetDataAutomationProject after the update",
        );
    }
}
