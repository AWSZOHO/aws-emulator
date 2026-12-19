// SPDX-License-Identifier: CC0-1.0

//! WHICH KEY this service may encrypt an application under, driven end to end over the wire
//! this service speaks, with KMS mounted on the SAME engine — the shape
//! `core/router/src/lib.rs` mounts them in — so every key and every key policy the decision
//! reads is one KMS's own handlers wrote.
//!
//! THE RULE: a write that puts an application on a customer managed key —
//! `CreateApplication`, and an `UpdateApplication` naming
//! `ApplicationEncryptionConfigurationUpdate` with that key type — is refused HTTP 403
//! `AccessDeniedException` when KMS ANSWERED that the key is not one this service can encrypt
//! an application under: the key's own key policy admits this service nothing, KMS holds no key
//! the identifier resolves to, or the key is in a state that admits no use. A refused write
//! persists nothing: the application's version and its encryption description are exactly what
//! they were.
//!
//! The complement: wherever nothing is KNOWN about the key, the write is SERVED — a key ARN of
//! another account (another account's KMS is not this emulator's to ask), a clause over a
//! condition key nothing here can weigh, and an emulator with no KMS mounted to ask at all,
//! which the last test pins.
//!
//! The rows differ along what the rule generalises over: which document admits the use (the
//! global service principal, the Region-scoped spelling, a wildcard action, the confined grant
//! AWS publishes for this use), which withholds it (the default key policy, which names the
//! account root only, a policy naming another service, an explicit deny), the state the key is
//! in, the FORM the key is named by (key id, key ARN), whose account it belongs to, and both
//! operations that put an application on a key.
//!
//! The OTHER rule of encryption at rest — that a description reports a `KeyId` only for a key
//! the caller owns — needs no KMS to drive, so it is asserted where this crate's suites assert
//! what a configuration description reports (`tests/all/sql_input_and_configuration_defaults.rs`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for; which Region it is decides nothing about
/// either rule.
const REGION: &str = "us-east-1";

/// The runtime every application below runs on: one this API creates applications on, so
/// nothing about the runtime decides a case.
const RUNTIME: &str = "FLINK-1_20";

/// An IAM role ARN of the shape `ServiceExecutionRole` takes. No IAM is mounted here, so
/// nothing is known about it and it decides nothing.
const ROLE: &str = "arn:aws:iam::000000000000:role/kda-service-role";

/// The service principal this service calls KMS as, written out here so this suite pins the
/// principal a key policy has to name rather than reading the service's own constant.
const SERVICE_PRINCIPAL: &str = "kinesisanalytics.amazonaws.com";

/// The `X-Amz-Target` prefix of each JSON service a case drives, with the SigV4 signing name
/// the router resolves its route key from.
const THIS_SERVICE: (&str, &str) = ("KinesisAnalytics_20180523", "kinesisanalytics");
const KMS_SERVICE: (&str, &str) = ("TrentService", "kms");

/// This service alone, on a fresh engine: nothing is known about any key, so the key gate
/// refuses nothing and what a case sees is the projection rule alone.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a front-door
    // setting, not part of what this module is about.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router
}

/// This service over the SAME engine as KMS, so a write resolves the key in the service that
/// owns it.
fn router_with_kms() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// Call one operation of the JSON service `service` names, as `(http status, parsed body)`.
async fn send(
    router: &MultiServiceRouter,
    service: (&str, &str),
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let (target_prefix, signing_name) = service;
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One call to this service.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    send(router, THIS_SERVICE, operation, body).await
}

/// One KMS call that must be answered 200.
async fn kms(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = send(router, KMS_SERVICE, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected KMS {operation} to answer 200, got {status} {answered}"
    );
    answered
}

/// The wire error code of an error body (`__type` on `awsJson1_1`), as a bare shape name.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The message of an error body, wherever this service's envelope carries it.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The whole `Message` a key this service may not use is refused with. Written out here, so
/// this suite pins the wording rather than reading the service's own constant.
fn insufficient_permissions(key: &str) -> String {
    format!(
        "Insufficient permissions to access KMS key, key does not exist, key is disabled or key \
         is pending deletion: \"{key}\""
    )
}

/// A `CreateApplication` body carrying `configuration`, or none at all.
fn create_body(name: &str, configuration: Option<Value>) -> Value {
    let mut body = json!({
        "ApplicationName": name,
        "RuntimeEnvironment": RUNTIME,
        "ApplicationMode": "STREAMING",
        "ServiceExecutionRole": ROLE,
    });
    if let Some(configuration) = configuration {
        body["ApplicationConfiguration"] = configuration;
    }
    body
}

/// An `ApplicationConfiguration` whose only member is the encryption at rest `encryption`.
fn encrypted_with(encryption: Value) -> Value {
    json!({ "ApplicationEncryptionConfiguration": encryption })
}

/// The `ApplicationEncryptionConfigurationDescription` `DescribeApplication` reports for
/// `application`, asserting the read succeeded.
async fn described_encryption(router: &MultiServiceRouter, case: &str, application: &str) -> Value {
    let detail = described(router, case, application).await;
    detail["ApplicationConfigurationDescription"]
        ["ApplicationEncryptionConfigurationDescription"]
        .clone()
}

/// The `ApplicationDetail` `DescribeApplication` reports, asserting the read succeeded.
async fn described(router: &MultiServiceRouter, case: &str, application: &str) -> Value {
    let (status, body) = call(
        router,
        "DescribeApplication",
        &json!({ "ApplicationName": application }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeApplication got {status} {body}"
    );
    body["ApplicationDetail"].clone()
}

/// The account root, the principal the DEFAULT key policy names: "the default key policy …
/// gives the Amazon Web Services account that owns the KMS key permission to use it", which
/// delegates the decision to that account's identity policies and grants a SERVICE principal
/// nothing.
fn account_root() -> Value {
    json!({ "AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID) })
}

/// A key policy carrying `statements` beside the one statement every key policy has to carry:
/// KMS refuses a document that would lock the account out of `kms:PutKeyPolicy`, and that
/// statement grants the account nothing else — so what decides the key's use is the statements
/// under test alone.
fn key_policy(statements: Vec<Value>) -> Value {
    let mut all = vec![json!({
        "Sid": "KeepTheAccountAbleToUpdateThisPolicy",
        "Effect": "Allow",
        "Principal": account_root(),
        "Action": ["kms:PutKeyPolicy", "kms:GetKeyPolicy", "kms:DescribeKey"],
        "Resource": "*",
    })];
    all.extend(statements);
    json!({ "Version": "2012-10-17", "Statement": all })
}

/// One statement: `effect` on `actions` for the service principal `principal`.
fn statement(effect: &str, principal: &str, actions: Value) -> Value {
    json!({
        "Effect": effect,
        "Principal": { "Service": principal },
        "Action": actions,
        "Resource": "*",
    })
}

/// `statement` with `condition` as its `Condition` element.
fn conditioned(mut statement: Value, condition: Value) -> Value {
    statement["Condition"] = condition;
    statement
}

/// The ARN of an application this service stored in [`REGION`], which is the value a key policy
/// scoped to one application names and the one this service passes KMS as the encryption
/// context of that application's data.
fn application_arn(name: &str) -> String {
    format!(
        "arn:aws:kinesisanalytics:{REGION}:{}:application/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// A key of this account carrying `policy` (`None` for the default policy KMS writes), as its
/// `(KeyId, Arn)`.
async fn given_key(
    router: &MultiServiceRouter,
    case: &str,
    policy: Option<Value>,
) -> (String, String) {
    let mut body = json!({});
    if let Some(policy) = policy {
        body["Policy"] = json!(policy.to_string());
    }
    let created = kms(router, case, "CreateKey", &body).await;
    let metadata = &created["KeyMetadata"];
    (
        metadata["KeyId"].as_str().unwrap_or_default().to_string(),
        metadata["Arn"].as_str().unwrap_or_default().to_string(),
    )
}

/// One row of the key gate: the key policy a key is created with, how the write names that key,
/// and whether the write is served.
struct KeyCase {
    case: &'static str,
    /// The statements the key's policy carries beside the account's own, as a function of the
    /// ARN of the application the key would encrypt — which is what a policy scoped to one
    /// application names — and `None` for the default policy KMS writes.
    statements: fn(&str) -> Option<Vec<Value>>,
    /// Whether the key is disabled after it is created.
    disabled: bool,
    /// How the write names the key: by its `(KeyId, Arn)`, as a function of the created key.
    named_by: fn(&str, &str) -> String,
    /// Whether the documents in force let this service encrypt an application under the key.
    served: bool,
}

/// The data-key operations a key policy written for this service grants it.
fn data_key_actions() -> Value {
    json!([
        "kms:Decrypt",
        "kms:GenerateDataKey",
        "kms:GenerateDataKeyWithoutPlaintext",
        "kms:CreateGrant"
    ])
}

/// The rows RULE 2 is checked over.
fn key_cases() -> Vec<KeyCase> {
    vec![
        KeyCase {
            case: "a key policy granting this service the data-key operations",
            statements: |_| {
                Some(vec![statement(
                    "Allow",
                    SERVICE_PRINCIPAL,
                    data_key_actions(),
                )])
            },
            disabled: false,
            named_by: |key_id, _| key_id.to_string(),
            served: true,
        },
        KeyCase {
            case: "the same grant, named by the key's ARN",
            statements: |_| {
                Some(vec![statement(
                    "Allow",
                    SERVICE_PRINCIPAL,
                    data_key_actions(),
                )])
            },
            disabled: false,
            named_by: |_, arn| arn.to_string(),
            served: true,
        },
        KeyCase {
            case: "a key policy naming this service in its Region-scoped spelling",
            statements: |_| {
                Some(vec![statement(
                    "Allow",
                    "kinesisanalytics.us-east-1.amazonaws.com",
                    json!("kms:GenerateDataKey"),
                )])
            },
            disabled: false,
            named_by: |key_id, _| key_id.to_string(),
            served: true,
        },
        KeyCase {
            case: "a key policy granting this service every KMS operation",
            statements: |_| {
                Some(vec![statement(
                    "Allow",
                    SERVICE_PRINCIPAL,
                    json!("kms:*"),
                )])
            },
            disabled: false,
            named_by: |key_id, _| key_id.to_string(),
            served: true,
        },
        KeyCase {
            // The grant AWS publishes for this use: the data-key operations, confined to the
            // account the application belongs to and to the encryption context this service
            // passes that application's ARN in. Both clauses are decided against what this use
            // carries, so the key is served.
            case: "a key policy confining the grant to this account and this application",
            statements: |application_arn| {
                Some(vec![
                    conditioned(
                        statement("Allow", SERVICE_PRINCIPAL, json!("kms:DescribeKey")),
                        json!({"StringEquals": {"aws:SourceAccount": engine::EMULATOR_ACCOUNT_ID}}),
                    ),
                    conditioned(
                        statement("Allow", SERVICE_PRINCIPAL, data_key_actions()),
                        json!({"StringEquals": {
                            "kms:EncryptionContext:aws:kinesisanalytics:arn": application_arn,
                        }}),
                    ),
                ])
            },
            disabled: false,
            named_by: |_, arn| arn.to_string(),
            served: true,
        },
        KeyCase {
            // The document ADMITS this service; the clause over it is one no answer here can
            // weigh, so nothing is refused on it.
            case: "a key policy naming this service under a clause nothing here can weigh",
            statements: |_| {
                Some(vec![conditioned(
                    statement("Allow", SERVICE_PRINCIPAL, data_key_actions()),
                    json!({"Bool": {"kms:GrantIsForAWSResource": "true"}}),
                )])
            },
            disabled: false,
            named_by: |key_id, _| key_id.to_string(),
            served: true,
        },
        KeyCase {
            // The default key policy names the account root, which grants a service principal
            // nothing: the recorded flow this rule was derived from is this row.
            case: "the default key policy, which names the account root only",
            statements: |_| None,
            disabled: false,
            named_by: |_, arn| arn.to_string(),
            served: false,
        },
        KeyCase {
            case: "a key policy granting another service only",
            statements: |_| {
                Some(vec![statement(
                    "Allow",
                    "lambda.amazonaws.com",
                    json!(["kms:Decrypt", "kms:GenerateDataKey"]),
                )])
            },
            disabled: false,
            named_by: |key_id, _| key_id.to_string(),
            served: false,
        },
        KeyCase {
            case: "a key policy that allows and then denies this service every operation",
            statements: |_| {
                Some(vec![
                    statement("Allow", SERVICE_PRINCIPAL, json!("kms:*")),
                    statement("Deny", SERVICE_PRINCIPAL, json!("kms:*")),
                ])
            },
            disabled: false,
            named_by: |key_id, _| key_id.to_string(),
            served: false,
        },
        KeyCase {
            case: "a key this service may use that has since been disabled",
            statements: |_| {
                Some(vec![statement(
                    "Allow",
                    SERVICE_PRINCIPAL,
                    json!("kms:*"),
                )])
            },
            disabled: true,
            named_by: |key_id, _| key_id.to_string(),
            served: false,
        },
    ]
}

/// The key every "no key KMS holds" row names: a well-formed key id of the form KMS issues that
/// no `CreateKey` of this account ever minted.
const UNKNOWN_KEY_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A key ARN of ANOTHER account, which is not this emulator's KMS to resolve.
fn foreign_key_arn() -> String {
    format!("arn:aws:kms:{REGION}:123456789012:key/{UNKNOWN_KEY_ID}")
}

/// RULE 2 on the create: an application is stored encrypted under a customer managed key only
/// where KMS's own key policy lets this service use that key, and a refused create stores no
/// application at all.
#[tokio::test]
async fn an_application_is_created_only_under_a_key_this_service_may_use() {
    let router = router_with_kms();

    for (index, row) in key_cases().into_iter().enumerate() {
        let name = format!("key-gate-create-{index}");
        let statements = (row.statements)(&application_arn(&name));
        let (key_id, arn) = given_key(&router, row.case, statements.map(key_policy)).await;
        if row.disabled {
            kms(&router, row.case, "DisableKey", &json!({ "KeyId": key_id })).await;
        }
        let named = (row.named_by)(&key_id, &arn);
        let (status, answered) = call(
            &router,
            "CreateApplication",
            &create_body(
                &name,
                Some(encrypted_with(
                    json!({"KeyType": "CUSTOMER_MANAGED_KEY", "KeyId": named}),
                )),
            ),
        )
        .await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {:?}: expected the create to be served, got {status} {answered}",
                row.case
            );
            // Round trip: the stored application is encrypted under the key the create named.
            assert_eq!(
                described_encryption(&router, row.case, &name).await,
                json!({"KeyType": "CUSTOMER_MANAGED_KEY", "KeyId": named}),
                "case {:?}: expected the named key to be reported in force",
                row.case
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&answered).as_str()),
            (403, "AccessDeniedException"),
            "case {:?}: expected 403 AccessDeniedException, got {status} {answered}",
            row.case
        );
        assert_eq!(
            error_message(&answered),
            insufficient_permissions(&named),
            "case {:?}: expected the insufficient-permissions refusal, got {answered}",
            row.case
        );
        let (status, read) = call(
            &router,
            "DescribeApplication",
            &json!({ "ApplicationName": name }),
        )
        .await;
        assert_eq!(
            (status, error_code(&read).as_str()),
            (400, "ResourceNotFoundException"),
            "case {:?}: a refused create must store no application, got {status} {read}",
            row.case
        );
    }
}

/// RULE 2 on the update, with the two rows that need no key at all: a key KMS holds nothing
/// under is refused, and a key of another account — which this emulator's KMS cannot resolve —
/// is served. A refused update leaves the version and the encryption description untouched.
#[tokio::test]
async fn an_update_moves_an_application_only_onto_a_key_this_service_may_use() {
    let router = router_with_kms();
    let (key_id, _) = given_key(
        &router,
        "setup",
        Some(key_policy(vec![statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("kms:*"),
        )])),
    )
    .await;
    let (denied_key, _) = given_key(&router, "setup", None).await;

    // (case, the key the update names, whether the update is served)
    let rows: [(&str, String, bool); 4] = [
        (
            "an update onto a key KMS holds nothing under",
            UNKNOWN_KEY_ID.to_string(),
            false,
        ),
        (
            "an update onto a key whose policy names the account root only",
            denied_key,
            false,
        ),
        (
            // Another account's KMS is not this emulator's to ask, so nothing is established.
            "an update onto a well-formed key ARN of another account",
            foreign_key_arn(),
            true,
        ),
        (
            "an update onto a key whose policy grants this service its operations",
            key_id,
            true,
        ),
    ];

    for (index, (case, key, served)) in rows.into_iter().enumerate() {
        let name = format!("key-gate-update-{index}");
        let (status, created) = call(&router, "CreateApplication", &create_body(&name, None)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateApplication got {status} {created}"
        );
        let (status, answered) = call(
            &router,
            "UpdateApplication",
            &json!({
                "ApplicationName": name,
                "CurrentApplicationVersionId": 1,
                "ApplicationConfigurationUpdate": {
                    "ApplicationEncryptionConfigurationUpdate": {
                        "KeyTypeUpdate": "CUSTOMER_MANAGED_KEY",
                        "KeyIdUpdate": key,
                    },
                },
            }),
        )
        .await;

        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} {answered}"
            );
            assert_eq!(
                described_encryption(&router, case, &name).await,
                json!({"KeyType": "CUSTOMER_MANAGED_KEY", "KeyId": key}),
                "case {case:?}: expected the named key to be reported in force"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&answered).as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected 403 AccessDeniedException, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            insufficient_permissions(&key),
            "case {case:?}: expected the insufficient-permissions refusal, got {answered}"
        );
        let detail = described(&router, case, &name).await;
        assert_eq!(
            (
                detail["ApplicationVersionId"].as_i64(),
                detail["ApplicationConfigurationDescription"]
                    ["ApplicationEncryptionConfigurationDescription"]
                    .clone(),
            ),
            (Some(1), json!({"KeyType": "AWS_OWNED_KEY"})),
            "case {case:?}: a refused update must change neither the version nor the \
             encryption description, got {detail}"
        );
    }
}

/// The complement: with no KMS mounted nothing is known about any key, so a write naming a key
/// no KMS holds is SERVED rather than refused.
#[tokio::test]
async fn with_no_kms_to_ask_every_named_key_is_served() {
    let router = router();
    for (index, key) in [
        UNKNOWN_KEY_ID.to_string(),
        format!(
            "arn:aws:kms:{REGION}:{}:key/{UNKNOWN_KEY_ID}",
            engine::EMULATOR_ACCOUNT_ID
        ),
        "alias/never-created".to_string(),
        foreign_key_arn(),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("no-kms-{index}");
        let (status, answered) = call(
            &router,
            "CreateApplication",
            &create_body(
                &name,
                Some(encrypted_with(
                    json!({"KeyType": "CUSTOMER_MANAGED_KEY", "KeyId": key}),
                )),
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {key:?}: expected the create to be served with no KMS to ask, got {status} \
             {answered}"
        );
        assert_eq!(
            described_encryption(&router, &key, &name).await,
            json!({"KeyType": "CUSTOMER_MANAGED_KEY", "KeyId": key}),
            "case {key:?}: expected the named key to be reported in force"
        );
    }
}
