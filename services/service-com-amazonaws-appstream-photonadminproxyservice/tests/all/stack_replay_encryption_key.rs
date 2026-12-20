// SPDX-License-Identifier: CC0-1.0

//! The KMS key a stack's Replay Session artifacts are encrypted under, driven end to end
//! with the service that owns keys mounted beside this one.
//!
//! RULE: `AgentAccessConfig.KmsKeyArn` does not describe a key, it REFERENCES one — so every
//! write of that reference (`CreateStack` and the `UpdateStack` that sets it) resolves it
//! against the key service before it stores anything, and refuses, HTTP 400, a key the key
//! service's answer says this service cannot encrypt with: `AccessDeniedException` for a key
//! whose own policy withholds `kms:DescribeKey` from requests arriving through AppStream, and
//! `InvalidParameterCombinationException` for a key the key service holds in any state but
//! `Enabled`. A refused write stores nothing: the name stays unknown to `DescribeStacks`
//! after a create, and a stack keeps the key it already references after an update.
//!
//! The rows differ along what the rule generalises over: WHAT the key's own policy says about
//! this service's path to it (admitted, denied through AppStream, denied through another
//! service — which decides nothing here) and WHICH lifecycle state the key service holds the
//! key in (enabled, waiting for imported key material, disabled, pending deletion) — asserted
//! through BOTH write paths.
//!
//! A refusal is also only in force while the key's answer is: lifting the deny, and enabling
//! the key, each make the byte-identical call succeed, which is the second class driven here.
//!
//! A KMS key is the key service's resource, so that service is mounted beside this one on ONE
//! engine and every key a row references was MINTED by it through its own front door, with the
//! policy and the origin that row is about. Nothing reaches into either store.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::refusal_messages::error_message;
use crate::stack_fleet_lifecycle::error_code;

/// The Region every request below is signed for, and the one the keys live in.
const REGION: &str = "us-west-2";

/// The `__type` AppStream answers a call no authority over the referenced key admits with.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The `__type` AppStream answers a member value it cannot act on together with the rest of
/// the request with — the class a key that cannot be used falls in.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombinationException";

/// The state a key has to be in for the artifacts to be encrypted under it.
const REQUIRED_STATE: &str = "Enabled";

/// AWS's sentence for a key whose policy withholds `kms:DescribeKey` from this service's path
/// to it. Written out here, independently of the service, so the assertion pins the text a
/// client reads.
fn describe_denied_sentence(key_arn: &str) -> String {
    format!(
        "Access denied when calling kms:DescribeKey on KMS key {key_arn}. Verify that the \
         key policy grants the kms:DescribeKey permission for requests made through \
         AppStream 2.0, and try again."
    )
}

/// AWS's sentence for a key the key service holds in a state that admits no cryptographic
/// use: the key, the state it is in and the state it has to be in.
fn key_state_sentence(key_arn: &str, key_state: &str) -> String {
    format!("The KMS key {key_arn} is in {key_state} state; it must be in {REQUIRED_STATE} state.")
}

/// The account root ARN, which is the principal the policies below are written for — the
/// principal `CreateKey`'s own default key policy names.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID)
}

/// The regional endpoint name of an AWS service, which is the value `kms:ViaService` carries
/// for a request that arrived through it.
fn via_service(service: &str) -> String {
    format!("{service}.{REGION}.amazonaws.com")
}

/// A key policy that grants the account every KMS action on the key — the statement a key's
/// default policy carries, and the base every row below starts from.
fn allows_everything() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "EnableIAMUserPermissions",
            "Effect": "Allow",
            "Principal": {"AWS": account_root()},
            "Action": "kms:*",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// The same policy with `kms:DescribeKey` DENIED for requests that arrive through `service` —
/// the key fenced off from one service's path to it, while the account's own direct
/// `DescribeKey` is still allowed.
fn denies_describe_key_through(service: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "EnableIAMUserPermissions",
                "Effect": "Allow",
                "Principal": {"AWS": account_root()},
                "Action": "kms:*",
                "Resource": "*",
            },
            {
                "Sid": "DenyDescribeKeyThroughService",
                "Effect": "Deny",
                "Principal": {"AWS": account_root()},
                "Action": "kms:DescribeKey",
                "Resource": "*",
                "Condition": {"StringEquals": {"kms:ViaService": via_service(service)}},
            },
        ],
    })
    .to_string()
}

/// One emulator: a shared engine with this service and the owner of KMS keys mounted on it,
/// and no signature checking (these cases assert service behaviour, not SigV4).
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_appstream_photonadminproxyservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// A KMS client over the in-process callback — the very seam this service's own
    /// resolution reaches the key service through, so a key minted here is minted exactly
    /// where a write will look for it.
    fn kms(&self) -> ::aws_sdk_kms::Client {
        let callback = EmbeddedEmulator::from_router(self.router.clone());
        let config = ::aws_sdk_kms::Config::builder()
            .behavior_version(::aws_sdk_kms::config::BehaviorVersion::latest())
            .region(::aws_sdk_kms::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://kms.{REGION}.amazonaws.com"))
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_kms::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_kms::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_kms::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_kms::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_kms::Client::from_conf(config)
    }

    /// Send one AppStream operation through the awsJson1_1 front door and return
    /// `(status, body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "x-amz-target",
                format!("PhotonAdminProxyService.{operation}"),
            )
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/appstream/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Send an AppStream operation that must succeed, returning its body.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, payload) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must succeed, got {status} {payload}"
        );
        payload
    }

    /// The `KmsKeyArn` the stack `name` reports through `DescribeStacks`, and `None` where
    /// the account holds no stack of that name or the stack carries no key.
    async fn stored_key(&self, case: &str, name: &str) -> Option<String> {
        let payload = self
            .ok(case, "DescribeStacks", json!({ "Names": [name] }))
            .await;
        payload
            .get("Stacks")?
            .as_array()?
            .first()?
            .get("AgentAccessConfig")?
            .get("KmsKeyArn")?
            .as_str()
            .map(ToString::to_string)
    }

    /// Whether `DescribeStacks` reports a stack of this name at all.
    ///
    /// Unlike [`Self::stored_key`] this asserts nothing of its own: a read of a name the
    /// account holds no stack under is itself one of the answers a caller may get.
    async fn has_stack(&self, name: &str) -> bool {
        let (status, payload) = self.call("DescribeStacks", json!({ "Names": [name] })).await;
        status == 200
            && payload
                .get("Stacks")
                .and_then(Value::as_array)
                .is_some_and(|stacks| !stacks.is_empty())
    }
}

/// Mint one customer managed symmetric encryption key through the key service's own front
/// door, with the key policy and the origin the row is about, and return its ARN.
///
/// `origin` is the key service's `OriginType`: a key created with `EXTERNAL` has no key
/// material and waits in `PendingImport`, which is one of the states a row below is about.
async fn key(
    kms: &::aws_sdk_kms::Client,
    case: &str,
    policy: &str,
    origin: Option<::aws_sdk_kms::types::OriginType>,
) -> String {
    kms.create_key()
        .description(case)
        .key_spec(::aws_sdk_kms::types::KeySpec::SymmetricDefault)
        .key_usage(::aws_sdk_kms::types::KeyUsageType::EncryptDecrypt)
        .policy(policy)
        .set_origin(origin)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: KMS must create the key: {error:?}"))
        .key_metadata()
        .and_then(::aws_sdk_kms::types::KeyMetadata::arn)
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey must report the key it minted"))
        .to_string()
}

/// The state the key service reports for the key `key_arn` — the control every row's premise
/// is read from, so a row asserts about a key whose state the key service itself states.
async fn key_state(kms: &::aws_sdk_kms::Client, case: &str, key_arn: &str) -> String {
    kms.describe_key()
        .key_id(key_arn)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: KMS must describe the key: {error:?}"))
        .key_metadata()
        .and_then(::aws_sdk_kms::types::KeyMetadata::key_state)
        .unwrap_or_else(|| panic!("case {case:?}: DescribeKey must report the key's state"))
        .as_str()
        .to_string()
}

/// One row of the class: the key a write references, and what the service must answer — `None`
/// for a write it must accept, or the `(code, sentence)` it must refuse with.
struct Row {
    case: String,
    key_arn: String,
    refusal: Option<(&'static str, String)>,
}

/// The rows, over keys the key service minted: a key whose policy admits this service's path
/// to it, one whose policy denies `kms:DescribeKey` through AppStream, one that denies it
/// through ANOTHER service (which decides nothing about this service's path), and keys the key
/// service holds in each of the states that admit no cryptographic use.
async fn rows(emulator: &Emulator) -> Vec<Row> {
    let kms = emulator.kms();

    let admitted = key(&kms, "admitted", &allows_everything(), None).await;
    let denied_here = key(
        &kms,
        "denied through AppStream",
        &denies_describe_key_through("appstream"),
        None,
    )
    .await;
    let denied_elsewhere = key(
        &kms,
        "denied through another service",
        &denies_describe_key_through("s3"),
        None,
    )
    .await;
    let pending_import = key(
        &kms,
        "pending import",
        &allows_everything(),
        Some(::aws_sdk_kms::types::OriginType::External),
    )
    .await;
    let disabled = key(&kms, "disabled", &allows_everything(), None).await;
    kms.disable_key()
        .key_id(&disabled)
        .send()
        .await
        .expect("KMS must disable the key this row references");
    let pending_deletion = key(&kms, "pending deletion", &allows_everything(), None).await;
    kms.schedule_key_deletion()
        .key_id(&pending_deletion)
        .send()
        .await
        .expect("KMS must schedule the deletion of the key this row references");

    // The control every refusal row rests on: a DIRECT `DescribeKey` by the same caller still
    // reads the key, so what refuses the write below is the path the request arrives by and
    // the state the key is in, not the caller's own permission.
    assert_eq!(
        key_state(&kms, "denied through AppStream", &denied_here).await,
        REQUIRED_STATE,
        "case \"denied through AppStream\": the key must still be readable and enabled \
         directly, so only the path through this service is fenced off"
    );

    let mut rows = vec![
        Row {
            case: "a key whose policy admits this service's path to it".to_string(),
            key_arn: admitted,
            refusal: None,
        },
        Row {
            case: "a key whose policy denies kms:DescribeKey through AppStream".to_string(),
            refusal: Some((ACCESS_DENIED, describe_denied_sentence(&denied_here))),
            key_arn: denied_here,
        },
        Row {
            case: "a key whose policy denies kms:DescribeKey through another service"
                .to_string(),
            key_arn: denied_elsewhere,
            refusal: None,
        },
    ];
    // One row per state the key service holds a key in that admits no use, each asserted
    // against the state the key service itself reports rather than a state written here.
    for (case, key_arn) in [
        ("a key waiting for imported key material", pending_import),
        ("a key its owner disabled", disabled),
        ("a key whose deletion is scheduled", pending_deletion),
    ] {
        let state = key_state(&kms, case, &key_arn).await;
        assert_ne!(
            state, REQUIRED_STATE,
            "case {case:?}: the premise of this row is a key the key service does not hold \
             enabled, got {state:?}"
        );
        rows.push(Row {
            case: case.to_string(),
            refusal: Some((
                INVALID_PARAMETER_COMBINATION,
                key_state_sentence(&key_arn, &state),
            )),
            key_arn,
        });
    }
    rows
}

/// The agent access configuration a write carries, with Replay Session on and `key` as the
/// key its artifacts are encrypted under. The member values are `AgentAccessConfig`'s
/// (`smithy_query(query="shape", shape="AgentAccessConfig")`).
fn agent_access_config(key_arn: &str) -> Value {
    json!({
        "Settings": [{ "AgentAction": "COMPUTER_VISION", "Permission": "ENABLED" }],
        "ScreenResolution": "W_1280xH_720",
        "ScreenImageFormat": "PNG",
        "ReplaySessionEnabled": true,
        "S3BucketArn": "arn:aws:s3:::agent-artifacts",
        "KmsKeyArn": key_arn,
    })
}

/// Assert `operation` refused `body` with HTTP 400, the wire code `code` and `sentence`.
async fn refused(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    body: Value,
    code: &str,
    sentence: &str,
) {
    let (status, payload) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must refuse the key with HTTP 400, got {status} {payload}"
    );
    assert_eq!(
        error_code(&payload),
        code,
        "case {case:?}: {operation} must answer {code}, got {payload}"
    );
    assert_eq!(
        error_message(&payload),
        sentence,
        "case {case:?}: {operation} must state AWS's sentence for that refusal, got {payload}"
    );
}

#[tokio::test]
async fn every_stack_create_resolves_the_replay_key_against_the_key_service() {
    let emulator = Emulator::new();
    for (index, row) in rows(&emulator).await.into_iter().enumerate() {
        let case = row.case.as_str();
        let name = format!("created-{index}");
        let body = json!({
            "Name": name,
            "AgentAccessConfig": agent_access_config(&row.key_arn),
        });
        match row.refusal {
            Some((code, sentence)) => {
                refused(&emulator, case, "CreateStack", body, code, &sentence).await;
                assert!(
                    !emulator.has_stack(&name).await,
                    "case {case:?}: a refused create must store no stack, yet \
                     DescribeStacks reports {name:?}"
                );
            }
            None => {
                let created = emulator.ok(case, "CreateStack", body).await;
                assert_eq!(
                    created["Stack"]["AgentAccessConfig"]["KmsKeyArn"],
                    json!(row.key_arn),
                    "case {case:?}: the created stack must report the key the create named, \
                     got {created}"
                );
                let stored = emulator.stored_key(case, &name).await;
                assert_eq!(
                    stored.as_deref(),
                    Some(row.key_arn.as_str()),
                    "case {case:?}: DescribeStacks must report the stored key, got {stored:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_stack_update_resolves_the_replay_key_and_keeps_the_stored_one_when_refused() {
    let emulator = Emulator::new();
    let kms = emulator.kms();
    let first = key(&kms, "the key the stack is created with", &allows_everything(), None).await;

    for (index, row) in rows(&emulator).await.into_iter().enumerate() {
        let case = row.case.as_str();
        let name = format!("updated-{index}");
        emulator
            .ok(
                case,
                "CreateStack",
                json!({
                    "Name": name,
                    "AgentAccessConfig": agent_access_config(&first),
                }),
            )
            .await;

        let body = json!({
            "Name": name,
            "AgentAccessConfig": { "KmsKeyArn": row.key_arn },
        });
        match row.refusal {
            Some((code, sentence)) => {
                refused(&emulator, case, "UpdateStack", body, code, &sentence).await;
                let stored = emulator.stored_key(case, &name).await;
                assert_eq!(
                    stored.as_deref(),
                    Some(first.as_str()),
                    "case {case:?}: a refused update must leave the stored key alone, got \
                     {stored:?}"
                );
            }
            None => {
                let updated = emulator.ok(case, "UpdateStack", body).await;
                assert_eq!(
                    updated["Stack"]["AgentAccessConfig"]["KmsKeyArn"],
                    json!(row.key_arn),
                    "case {case:?}: the updated stack must report the key the update named, \
                     got {updated}"
                );
                let stored = emulator.stored_key(case, &name).await;
                assert_eq!(
                    stored.as_deref(),
                    Some(row.key_arn.as_str()),
                    "case {case:?}: DescribeStacks must report the replaced key, got {stored:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn lifting_the_deny_lets_the_identical_create_succeed() {
    let case = "the deny is lifted from the key policy";
    let emulator = Emulator::new();
    let kms = emulator.kms();
    let key_arn = key(&kms, case, &denies_describe_key_through("appstream"), None).await;
    let body = json!({
        "Name": "replay-stack",
        "AgentAccessConfig": agent_access_config(&key_arn),
    });

    refused(
        &emulator,
        case,
        "CreateStack",
        body.clone(),
        ACCESS_DENIED,
        &describe_denied_sentence(&key_arn),
    )
    .await;

    kms.put_key_policy()
        .key_id(&key_arn)
        .policy(allows_everything())
        .send()
        .await
        .expect("KMS must replace the key policy");

    let created = emulator.ok(case, "CreateStack", body).await;
    assert_eq!(
        created["Stack"]["AgentAccessConfig"]["KmsKeyArn"],
        json!(key_arn),
        "case {case:?}: the identical create must now hold that key, got {created}"
    );
    let stored = emulator.stored_key(case, "replay-stack").await;
    assert_eq!(
        stored.as_deref(),
        Some(key_arn.as_str()),
        "case {case:?}: DescribeStacks must report the stored key, got {stored:?}"
    );
}

#[tokio::test]
async fn enabling_the_key_lets_the_identical_update_succeed() {
    let case = "the key is enabled again";
    let emulator = Emulator::new();
    let kms = emulator.kms();
    let first = key(&kms, "the key the stack is created with", &allows_everything(), None).await;
    let second = key(&kms, case, &allows_everything(), None).await;
    kms.disable_key()
        .key_id(&second)
        .send()
        .await
        .expect("KMS must disable the key the update names");

    emulator
        .ok(
            case,
            "CreateStack",
            json!({
                "Name": "rekeyed-stack",
                "AgentAccessConfig": agent_access_config(&first),
            }),
        )
        .await;
    let body = json!({
        "Name": "rekeyed-stack",
        "AgentAccessConfig": { "KmsKeyArn": second },
    });

    let state = key_state(&kms, case, &second).await;
    refused(
        &emulator,
        case,
        "UpdateStack",
        body.clone(),
        INVALID_PARAMETER_COMBINATION,
        &key_state_sentence(&second, &state),
    )
    .await;
    let stored = emulator.stored_key(case, "rekeyed-stack").await;
    assert_eq!(
        stored.as_deref(),
        Some(first.as_str()),
        "case {case:?}: the refused update must leave the stack's working key alone, got \
         {stored:?}"
    );

    kms.enable_key()
        .key_id(&second)
        .send()
        .await
        .expect("KMS must enable the key again");

    emulator.ok(case, "UpdateStack", body).await;
    let stored = emulator.stored_key(case, "rekeyed-stack").await;
    assert_eq!(
        stored.as_deref(),
        Some(second.as_str()),
        "case {case:?}: the identical update must now hold the second key, got {stored:?}"
    );
}
