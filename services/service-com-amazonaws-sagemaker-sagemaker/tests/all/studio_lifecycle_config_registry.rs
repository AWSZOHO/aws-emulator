// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's Studio Lifecycle Configuration registry:
//! `CreateStudioLifecycleConfig`, `DescribeStudioLifecycleConfig`,
//! `DeleteStudioLifecycleConfig` and `ListStudioLifecycleConfigs`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The tests assert RULES over TABLES of inputs rather than one recorded call: the ARN form
//! for every region and name shape, the create/describe round trip for every app type and
//! script, the refusal of a name already in use, the refusal of a read for a name nothing
//! is stored under, the name a delete frees for reuse, the configuration a running app
//! holds, and what the listing selects, orders and pages.
//!
//! The sibling `app_image_config_registry` and `studio_app_lifecycle` suites each declare
//! their own copy of these few request helpers (module-private, as this crate's test suites
//! keep them), so the ones below follow that pattern rather than making one suite's
//! internals the other's dependency.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The canonical account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// An execution role a Studio domain's default user settings name.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/SageMakerExecution";

/// The App types a Studio Lifecycle Configuration may be attached to
/// (`StudioLifecycleConfigAppType`, `smithy_query` operation=CreateStudioLifecycleConfig:
/// CodeEditor | JupyterLab | JupyterServer | KernelGateway).
const APP_TYPES: [&str; 4] = ["CodeEditor", "JupyterLab", "JupyterServer", "KernelGateway"];

/// The message SageMaker's `ResourceInUse` carries for THIS resource (the sentence it
/// shares with the other resources whose own refusal of a name already taken is this one,
/// mirrored by `state::RESOURCE_IN_USE_MESSAGE`).
const NAME_IN_USE_MESSAGE: &str = "The ID or Name specified is already in use.";

/// One emulator: the shared engine plus the SageMaker service mounted on the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; the request below carries a
        // credential scope only so the ARN region is the one the caller signed for.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Call `target` with a SigV4 credential scope naming `region`.
    async fn call_in(&self, region: &str, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/sagemaker/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn call(&self, target: &str, body: &Value) -> (u16, Value) {
        self.call_in("us-east-1", target, body).await
    }

    /// Call `target` and require a 200, returning the parsed output.
    async fn ok(&self, target: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(target, body).await;
        assert_eq!(
            status, 200,
            "case {target} {body}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// A domain holding one user profile, settled `InService` so it admits members. The
    /// identifiers it hands back are the ones an app hangs off.
    async fn studio_member(&self) -> (String, String) {
        let domain = self
            .ok(
                "CreateDomain",
                &json!({
                    "DomainName": "studio-lifecycle",
                    "AuthMode": "IAM",
                    "DefaultUserSettings": { "ExecutionRole": ROLE_ARN },
                    // The VPC and subnet a SageMaker AI domain's networking must name.
                    "VpcId": "vpc-0a1b2c3d",
                    "SubnetIds": ["subnet-0a1b2c3d"],
                }),
            )
            .await;
        let domain_id = str_field(&domain, "DomainId");
        // A domain admits members only once its own provisioning has settled, which is the
        // clock's: wait for the CONDITION, with room to spare, rather than for a fixed time.
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            let (status, described) = self
                .call("DescribeDomain", &json!({ "DomainId": domain_id }))
                .await;
            if status == 200 && str_field(&described, "Status") == "InService" {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case in-service-{domain_id}: the domain must reach InService on the clock, \
                 last read {status} {described}"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let profile = "studio-user".to_string();
        self.ok(
            "CreateUserProfile",
            &json!({ "DomainId": domain_id, "UserProfileName": profile }),
        )
        .await;
        (domain_id, profile)
    }
}

/// The `__type` an error body carries, with any `namespace#` prefix stripped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn str_field(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {member} in {body}"))
        .to_string()
}

/// A `Create` body naming `name`, carrying `content` for `app_type`, with `extra`'s members
/// merged in.
fn create_body(name: &str, content: &str, app_type: &str, extra: &Value) -> Value {
    let mut body = json!({
        "StudioLifecycleConfigName": name,
        "StudioLifecycleConfigContent": content,
        "StudioLifecycleConfigAppType": app_type,
    });
    for (key, value) in extra.as_object().expect("a JSON object of extra members") {
        body[key] = value.clone();
    }
    body
}

/// The round-trip table: rows differ along the App type the configuration is attached to,
/// the script's size and shape (the modelled `StudioLifecycleConfigContent` is `len
/// 1..16384`, pattern `^[\S\s]+$`), and the tag count.
fn round_trip_cases() -> Vec<(&'static str, String, &'static str, Value)> {
    vec![
        // The shortest script the model admits, one byte.
        ("minimal-content", "x".to_string(), "JupyterServer", json!({})),
        (
            "base64-script",
            // What a client actually sends: a base64-encoded shell script.
            "IyEvYmluL2Jhc2gKc2V0IC1ldXgKZWNobyBoZWxsbwo=".to_string(),
            "JupyterLab",
            json!({}),
        ),
        (
            "script-with-newlines-and-spaces",
            "line one\nline two\n  indented\t tab".to_string(),
            "KernelGateway",
            json!({}),
        ),
        (
            "longest-content",
            // The modelled maximum, 16384 bytes.
            "A".repeat(16_384),
            "CodeEditor",
            json!({}),
        ),
        (
            "content-with-tags",
            "dGFnZ2VkCg==".to_string(),
            "CodeEditor",
            json!({ "Tags": [{ "Key": "team", "Value": "ml" }, { "Key": "env", "Value": "test" }] }),
        ),
        (
            "unicode-content",
            "échó ✓ scripts are opaque bytes".to_string(),
            "JupyterServer",
            json!({}),
        ),
    ]
}

/// RULE: the ARN a Studio Lifecycle Configuration create mints is
/// `arn:aws:sagemaker:<signed region>:<account>:studio-lifecycle-config/<the stored name>`,
/// whatever the name's shape and whichever region the caller signed for, and the read
/// reports that same ARN.
#[tokio::test]
async fn minted_studio_lifecycle_config_arns_name_the_signed_region_and_the_stored_name() {
    // Rows differ along the name's shape: one character, digits, hyphens, and the
    // 63-character modelled maximum (`StudioLifecycleConfigName` is `len 0..63`, pattern
    // `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$` — smithy_query
    // operation=CreateStudioLifecycleConfig).
    let names = [
        "a",
        "Config9",
        "demo-studio-lifecycle-config-with-hyphens",
        "a234567890123456789012345678901234567890123456789012345678901b",
    ];
    let regions = ["us-east-1", "eu-west-1", "ap-southeast-2"];

    for region in regions {
        for name in names {
            let emulator = Emulator::new();
            let case = format!("region={region} name={name}");
            let expected =
                format!("arn:aws:sagemaker:{region}:{ACCOUNT}:studio-lifecycle-config/{name}");

            let (status, created) = emulator
                .call_in(
                    region,
                    "CreateStudioLifecycleConfig",
                    &create_body(name, "c2NyaXB0Cg==", "JupyterLab", &json!({})),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case}: CreateStudioLifecycleConfig, got {status} with {created}"
            );
            assert_eq!(
                str_field(&created, "StudioLifecycleConfigArn"),
                expected,
                "case {case}: StudioLifecycleConfigArn, got {created:?}"
            );

            let (status, described) = emulator
                .call_in(
                    region,
                    "DescribeStudioLifecycleConfig",
                    &json!({ "StudioLifecycleConfigName": name }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case}: DescribeStudioLifecycleConfig, got {status} with {described}"
            );
            assert_eq!(
                str_field(&described, "StudioLifecycleConfigArn"),
                expected,
                "case {case}: described StudioLifecycleConfigArn, got {described:?}"
            );
            assert_eq!(
                str_field(&described, "StudioLifecycleConfigName"),
                name,
                "case {case}: described StudioLifecycleConfigName, got {described:?}"
            );
        }
    }
}

/// RULE: `DescribeStudioLifecycleConfig` replays every member
/// `CreateStudioLifecycleConfig` stored — the script byte for byte and the App type it is
/// attached to — under the name and ARN the create reported, and a read changes nothing a
/// later caller sees.
#[tokio::test]
async fn describe_studio_lifecycle_config_replays_exactly_what_create_stored() {
    for (case, content, app_type, extra) in round_trip_cases() {
        let emulator = Emulator::new();
        let created = emulator
            .ok(
                "CreateStudioLifecycleConfig",
                &create_body(case, &content, app_type, &extra),
            )
            .await;
        let arn = str_field(&created, "StudioLifecycleConfigArn");

        let described = emulator
            .ok(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": case }),
            )
            .await;

        assert_eq!(
            str_field(&described, "StudioLifecycleConfigName"),
            case,
            "case {case}: StudioLifecycleConfigName, got {described:?}"
        );
        assert_eq!(
            str_field(&described, "StudioLifecycleConfigArn"),
            arn,
            "case {case}: the read must report the ARN the create minted, got {described:?}"
        );
        assert_eq!(
            str_field(&described, "StudioLifecycleConfigContent"),
            content,
            "case {case}: the script must round-trip byte for byte"
        );
        assert_eq!(
            str_field(&described, "StudioLifecycleConfigAppType"),
            app_type,
            "case {case}: StudioLifecycleConfigAppType, got {described:?}"
        );

        // `Tags` is stored but is not a member of the describe response (`smithy_query`
        // operation=DescribeStudioLifecycleConfig), so it must not appear.
        assert!(
            described.get("Tags").is_none(),
            "case {case}: DescribeStudioLifecycleConfig models no Tags member, \
             got {described:?}"
        );

        // A configuration AWS returns ready carries both timestamps, equal until something
        // moves `LastModifiedTime`. Compared as the JSON the wire carried, so the
        // assertion is about the instant and not about float tolerance.
        let creation = described
            .get("CreationTime")
            .unwrap_or_else(|| panic!("case {case}: expected a CreationTime in {described:?}"));
        let modified = described
            .get("LastModifiedTime")
            .unwrap_or_else(|| panic!("case {case}: expected a LastModifiedTime in {described:?}"));
        assert!(
            creation.as_f64().is_some_and(|seconds| seconds > 0.0),
            "case {case}: CreationTime must be the instant of the create, got {creation:?}"
        );
        assert_eq!(
            creation, modified,
            "case {case}: expected LastModifiedTime == CreationTime {creation:?}, \
             got {modified:?}"
        );

        let again = emulator
            .ok(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": case }),
            )
            .await;
        assert_eq!(
            again, described,
            "case {case}: a second read must report the same record, got {again:?}"
        );
    }
}

/// One row of the duplicate-name table: the case label, then the `(script, App type)` pair
/// the first create sends and the one the second sends.
type DuplicateNameCase = (
    &'static str,
    (&'static str, &'static str),
    (&'static str, &'static str),
);

/// RULE: a Studio Lifecycle Configuration name identifies one configuration of the account,
/// so a create for a name already stored is refused with `ResourceInUse` (HTTP 400) and
/// leaves the stored record exactly as the first create left it.
#[tokio::test]
async fn creating_a_studio_lifecycle_config_whose_name_is_taken_is_refused_as_resource_in_use() {
    // Rows differ along what the second create sends: the same body, another script,
    // another App type, and both at once. None may land.
    let cases: Vec<DuplicateNameCase> = vec![
        (
            "identical-body",
            ("c2NyaXB0Cg==", "JupyterLab"),
            ("c2NyaXB0Cg==", "JupyterLab"),
        ),
        (
            "different-content",
            ("Zmlyc3QK", "JupyterServer"),
            ("c2Vjb25kCg==", "JupyterServer"),
        ),
        (
            "different-app-type",
            ("Zmlyc3QK", "CodeEditor"),
            ("Zmlyc3QK", "KernelGateway"),
        ),
        (
            "different-content-and-app-type",
            ("Zmlyc3QK", "KernelGateway"),
            ("c2Vjb25kCg==", "JupyterLab"),
        ),
    ];

    for (case, first, second) in cases {
        let emulator = Emulator::new();
        let name = "taken-name";

        emulator
            .ok(
                "CreateStudioLifecycleConfig",
                &create_body(name, first.0, first.1, &json!({})),
            )
            .await;
        let before = emulator
            .ok(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": name }),
            )
            .await;

        let (status, refusal) = emulator
            .call(
                "CreateStudioLifecycleConfig",
                &create_body(name, second.0, second.1, &json!({})),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for a name already in use, got {status} \
             with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ResourceInUse",
            "case {case}: expected the modelled ResourceInUse code, got {refusal:?}"
        );
        assert_eq!(
            message(&refusal),
            NAME_IN_USE_MESSAGE,
            "case {case}: ResourceInUse message, got {refusal:?}"
        );

        // The refused create wrote nothing: the first record survives untouched.
        let after = emulator
            .ok(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": name }),
            )
            .await;
        assert_eq!(
            after, before,
            "case {case}: a refused create must not overwrite the stored record, \
             got {after:?}"
        );
    }
}

/// The WHOLE sentence a call addressing a Studio Lifecycle Configuration nothing is stored
/// under answers. A literal on purpose: this suite is what pins the wording, so it does not
/// ask the implementation what it is. The fixed text is `LifecycleConfig [` and
/// `] does not exist.` — the closing period included — and the only variable part is the ARN
/// the requested name resolves to in the Region the request signed for.
fn lifecycle_config_absent(arn: &str) -> String {
    format!("LifecycleConfig [{arn}] does not exist.")
}

/// RULE: every operation that resolves a `StudioLifecycleConfigName` nothing is stored
/// under words that one fact the same way — the resource kind, the ARN the name resolves to
/// in the Region the request signed for in square brackets, and `does not exist.` — so a
/// caller recognising a gone configuration by the sentence recognises it whichever call it
/// made and whichever Region it signed for.
#[tokio::test]
async fn an_unknown_studio_lifecycle_config_is_refused_by_the_resolved_arn() {
    let emulator = Emulator::new();
    // One stored configuration, so the rows below miss against a non-empty store.
    emulator
        .ok(
            "CreateStudioLifecycleConfig",
            &create_body("stored-config", "c3RvcmVkCg==", "JupyterLab", &json!({})),
        )
        .await;

    // Rows differ along what the rule generalises over: the shape and length of the name —
    // the shortest and the longest `StudioLifecycleConfigName` admits (len 0..63, pattern
    // ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$, `smithy_query` operation=CreateStudioLifecycleConfig)
    // — its case, and whether it is a near miss of the stored one.
    let longest = format!("z{}", "y".repeat(62));
    let names: [(&str, &str); 6] = [
        ("never created", "absent-config"),
        ("the shortest name", "a"),
        ("the longest name", longest.as_str()),
        ("a case variant of the stored name", "Stored-Config"),
        ("a prefix of the stored name", "stored-confi"),
        ("a name with digits only", "20260101"),
    ];
    // Both calls that resolve the name, in two Regions: the ARN is the one the request
    // signed for, and both calls word the one fact identically.
    for region in ["us-east-1", "eu-west-1"] {
        for (case, name) in names {
            for target in [
                "DescribeStudioLifecycleConfig",
                "DeleteStudioLifecycleConfig",
            ] {
                let (status, refusal) = emulator
                    .call_in(region, target, &json!({ "StudioLifecycleConfigName": name }))
                    .await;
                assert_eq!(
                    (status, error_code(&refusal).as_str()),
                    (400, "ResourceNotFound"),
                    "case {case}/{target}/{region}: expected 400 ResourceNotFound, got \
                     {status} with {refusal}"
                );
                let expected = lifecycle_config_absent(&format!(
                    "arn:aws:sagemaker:{region}:{ACCOUNT}:studio-lifecycle-config/{name}"
                ));
                assert_eq!(
                    message(&refusal),
                    expected,
                    "case {case}/{target}/{region}: expected {expected:?}, got {:?}",
                    message(&refusal)
                );
            }
        }
    }

    // The stored configuration is untouched by every refusal above, and reading it answers
    // no refusal at all.
    let described = emulator
        .ok(
            "DescribeStudioLifecycleConfig",
            &json!({ "StudioLifecycleConfigName": "stored-config" }),
        )
        .await;
    assert_eq!(
        str_field(&described, "StudioLifecycleConfigName"),
        "stored-config",
        "case the-stored-configuration: still readable, got {described:?}"
    );
}

/// RULE: addressing a Studio Lifecycle Configuration under a name nothing is stored under
/// is refused with `ResourceNotFound` (HTTP 400), never answered with an empty 200 or a
/// silent success — for the read and for the delete alike, and whatever else the account
/// holds.
#[tokio::test]
async fn addressing_an_unknown_studio_lifecycle_config_is_refused_as_resource_not_found() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateStudioLifecycleConfig",
            &create_body("present", "cHJlc2VudAo=", "JupyterLab", &json!({})),
        )
        .await;
    emulator
        .ok(
            "CreateStudioLifecycleConfig",
            &create_body("AlsoPresent", "YWxzbwo=", "CodeEditor", &json!({})),
        )
        .await;

    // Rows differ along how the name misses: never created, a prefix of a stored name, a
    // suffix, and a case variant (names are keyed byte-for-byte).
    for missing in ["absent", "presen", "present2", "PRESENT", "alsopresent"] {
        for target in [
            "DescribeStudioLifecycleConfig",
            "DeleteStudioLifecycleConfig",
        ] {
            let (status, refusal) = emulator
                .call(target, &json!({ "StudioLifecycleConfigName": missing }))
                .await;
            assert_eq!(
                status, 400,
                "case {target} missing={missing}: expected HTTP 400, got {status} \
                 with {refusal}"
            );
            assert_eq!(
                error_code(&refusal),
                "ResourceNotFound",
                "case {target} missing={missing}: expected the modelled ResourceNotFound \
                 code, got {refusal:?}"
            );
            assert!(
                message(&refusal).contains(missing),
                "case {target} missing={missing}: the refusal must name what was looked up, \
                 got {:?}",
                message(&refusal)
            );
        }
    }

    // The failed calls changed nothing: both stored configurations still read back.
    for present in ["present", "AlsoPresent"] {
        let described = emulator
            .ok(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": present }),
            )
            .await;
        assert_eq!(
            str_field(&described, "StudioLifecycleConfigName"),
            present,
            "case present={present}: still readable, got {described:?}"
        );
    }
}

/// RULE: a deleted Studio Lifecycle Configuration is gone — the read is refused and the
/// listing no longer reports it — and its name is free, so a later create under the same
/// name stores a configuration of its own rather than resurrecting the deleted one.
#[tokio::test]
async fn deleting_a_studio_lifecycle_config_frees_its_name_for_reuse() {
    // Rows differ along the App type and script the name is reused WITH, so what the second
    // create stores differs from the first in every member a caller can set.
    for (index, app_type) in APP_TYPES.iter().enumerate() {
        let emulator = Emulator::new();
        let name = "reused-name";
        let reused_app_type = APP_TYPES[(index + 1) % APP_TYPES.len()];
        let case = format!("{app_type}-then-{reused_app_type}");

        let created = emulator
            .ok(
                "CreateStudioLifecycleConfig",
                &create_body(name, "Zmlyc3QK", app_type, &json!({})),
            )
            .await;
        let arn = str_field(&created, "StudioLifecycleConfigArn");

        let (status, deleted) = emulator
            .call(
                "DeleteStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: DeleteStudioLifecycleConfig, got {status} with {deleted}"
        );

        let (status, refusal) = emulator
            .call(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": name }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: a deleted configuration must not read back, got {status} \
             with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ResourceNotFound",
            "case {case}: expected ResourceNotFound after the delete, got {refusal:?}"
        );

        let listed = emulator.ok("ListStudioLifecycleConfigs", &json!({})).await;
        assert_eq!(
            listed
                .get("StudioLifecycleConfigs")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0),
            "case {case}: the listing must report the empty set after the delete, \
             got {listed:?}"
        );

        // The name is free: the create lands and stores ITS members, under the same ARN the
        // name resolves to.
        let recreated = emulator
            .ok(
                "CreateStudioLifecycleConfig",
                &create_body(name, "c2Vjb25kCg==", reused_app_type, &json!({})),
            )
            .await;
        assert_eq!(
            str_field(&recreated, "StudioLifecycleConfigArn"),
            arn,
            "case {case}: the reused name resolves to the same ARN, got {recreated:?}"
        );
        let described = emulator
            .ok(
                "DescribeStudioLifecycleConfig",
                &json!({ "StudioLifecycleConfigName": name }),
            )
            .await;
        assert_eq!(
            (
                str_field(&described, "StudioLifecycleConfigContent"),
                str_field(&described, "StudioLifecycleConfigAppType")
            ),
            ("c2Vjb25kCg==".to_string(), reused_app_type.to_string()),
            "case {case}: the read must replay the SECOND create, got {described:?}"
        );
    }
}

/// RULE: a Studio Lifecycle Configuration a running app was launched with is not deleted —
/// the delete is refused with `ResourceInUse` and the record stays readable — and once no
/// app holds it any more the delete goes through.
#[tokio::test]
async fn a_studio_lifecycle_config_a_running_app_uses_is_not_deleted() {
    let emulator = Emulator::new();
    let (domain_id, profile) = emulator.studio_member().await;

    let held = emulator
        .ok(
            "CreateStudioLifecycleConfig",
            &create_body("held-config", "aGVsZAo=", "JupyterLab", &json!({})),
        )
        .await;
    let held_arn = str_field(&held, "StudioLifecycleConfigArn");
    // A second configuration nothing uses, so the refusal below is about the configuration
    // the app names rather than about any app existing.
    emulator
        .ok(
            "CreateStudioLifecycleConfig",
            &create_body("free-config", "ZnJlZQo=", "JupyterLab", &json!({})),
        )
        .await;

    let app = json!({
        "DomainId": domain_id,
        "UserProfileName": profile,
        "AppType": "JupyterLab",
        "AppName": "app-on-the-config",
        "ResourceSpec": { "LifecycleConfigArn": held_arn },
    });
    emulator.ok("CreateApp", &app).await;

    let (status, refusal) = emulator
        .call(
            "DeleteStudioLifecycleConfig",
            &json!({ "StudioLifecycleConfigName": "held-config" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case held-by-a-running-app: expected HTTP 400, got {status} with {refusal}"
    );
    assert_eq!(
        error_code(&refusal),
        "ResourceInUse",
        "case held-by-a-running-app: expected the modelled ResourceInUse code, \
         got {refusal:?}"
    );
    let described = emulator
        .ok(
            "DescribeStudioLifecycleConfig",
            &json!({ "StudioLifecycleConfigName": "held-config" }),
        )
        .await;
    assert_eq!(
        str_field(&described, "StudioLifecycleConfigArn"),
        held_arn,
        "case held-by-a-running-app: the refused delete must leave the record, \
         got {described:?}"
    );

    // The configuration no app holds is deletable all along.
    let (status, body) = emulator
        .call(
            "DeleteStudioLifecycleConfig",
            &json!({ "StudioLifecycleConfigName": "free-config" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case held-by-nothing: DeleteStudioLifecycleConfig, got {status} with {body}"
    );

    // Once the app is released the configuration it held is deletable too.
    emulator
        .ok(
            "DeleteApp",
            &json!({
                "DomainId": domain_id,
                "UserProfileName": profile,
                "AppType": "JupyterLab",
                "AppName": "app-on-the-config",
            }),
        )
        .await;
    let (status, body) = emulator
        .call(
            "DeleteStudioLifecycleConfig",
            &json!({ "StudioLifecycleConfigName": "held-config" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case app-released: DeleteStudioLifecycleConfig, got {status} with {body}"
    );
}

/// The names `ListStudioLifecycleConfigs` reports in `body`, in the order it reported them.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("StudioLifecycleConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a StudioLifecycleConfigs list in {body}"))
        .iter()
        .map(|entry| str_field(entry, "StudioLifecycleConfigName"))
        .collect()
}

/// RULE: `ListStudioLifecycleConfigs` reports the configurations the account holds that
/// match every filter the request carries — the name substring and the App type — in the
/// requested order, and pages them with a token that resumes exactly after the entry the
/// page stopped at.
#[tokio::test]
async fn listing_studio_lifecycle_configs_filters_orders_and_pages_them() {
    let emulator = Emulator::new();
    // Twelve configurations, so the documented default page of 10 leaves a second page, and
    // the App types and name stems vary so each filter selects a different subset.
    let mut created: Vec<(String, &str)> = Vec::new();
    for index in 0..12 {
        let app_type = APP_TYPES[index % APP_TYPES.len()];
        let stem = if index % 2 == 0 { "alpha" } else { "beta" };
        let name = format!("{stem}-config-{index:02}");
        emulator
            .ok(
                "CreateStudioLifecycleConfig",
                &create_body(&name, "c2NyaXB0Cg==", app_type, &json!({})),
            )
            .await;
        created.push((name, app_type));
    }

    // Rows differ along which filter the request carries and what it asks for: nothing, a
    // name substring, each App type, and both at once.
    let mut cases: Vec<(String, Value, Vec<String>)> = vec![
        (
            "no filter".to_string(),
            json!({ "MaxResults": 50, "SortBy": "Name", "SortOrder": "Ascending" }),
            created.iter().map(|(name, _)| name.clone()).collect(),
        ),
        (
            "NameContains=alpha".to_string(),
            json!({
                "MaxResults": 50,
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "NameContains": "alpha",
            }),
            created
                .iter()
                .filter(|(name, _)| name.starts_with("alpha"))
                .map(|(name, _)| name.clone())
                .collect(),
        ),
        (
            "NameContains=config-0".to_string(),
            json!({
                "MaxResults": 50,
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "NameContains": "config-0",
            }),
            {
                let mut names: Vec<String> = created
                    .iter()
                    .filter(|(name, _)| name.contains("config-0"))
                    .map(|(name, _)| name.clone())
                    .collect();
                names.sort();
                names
            },
        ),
    ];
    for app_type in APP_TYPES {
        cases.push((
            format!("AppTypeEquals={app_type}"),
            json!({
                "MaxResults": 50,
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "AppTypeEquals": app_type,
            }),
            created
                .iter()
                .filter(|(_, held)| *held == app_type)
                .map(|(name, _)| name.clone())
                .collect(),
        ));
        cases.push((
            format!("AppTypeEquals={app_type} and NameContains=beta"),
            json!({
                "MaxResults": 50,
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "AppTypeEquals": app_type,
                "NameContains": "beta",
            }),
            created
                .iter()
                .filter(|(name, held)| *held == app_type && name.starts_with("beta"))
                .map(|(name, _)| name.clone())
                .collect(),
        ));
    }

    for (case, request, mut expected) in cases {
        expected.sort();
        let listed = emulator.ok("ListStudioLifecycleConfigs", &request).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: expected {expected:?}, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").and_then(Value::as_str).is_none(),
            "case {case}: a page that holds the whole result set carries no token, \
             got {listed:?}"
        );
    }

    // `SortOrder` reverses the sort key: the same set, read back to front.
    let descending = emulator
        .ok(
            "ListStudioLifecycleConfigs",
            &json!({ "MaxResults": 50, "SortBy": "Name", "SortOrder": "Descending" }),
        )
        .await;
    let mut reversed: Vec<String> = created.iter().map(|(name, _)| name.clone()).collect();
    reversed.sort();
    reversed.reverse();
    assert_eq!(
        listed_names(&descending),
        reversed,
        "case SortOrder=Descending: got {descending:?}"
    );

    // Walking the token reports every configuration exactly once and in order, whatever
    // page size the caller asked for — including the documented default of 10.
    for max_results in [None, Some(1), Some(5), Some(100)] {
        let case = format!("MaxResults={max_results:?}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut first_page = None;
        loop {
            let mut request = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
            if let Some(max_results) = max_results {
                request["MaxResults"] = json!(max_results);
            }
            if let Some(token) = token.as_deref() {
                request["NextToken"] = json!(token);
            }
            let page = emulator.ok("ListStudioLifecycleConfigs", &request).await;
            let names = listed_names(&page);
            first_page.get_or_insert(names.len());
            seen.extend(names);
            match page.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => token = Some(next.to_string()),
            }
        }
        let expected_first_page = match max_results {
            // The documented default is 10, and the service's own ceiling caps a larger
            // request at 50, which is more than this account holds.
            None => 10,
            Some(1) => 1,
            Some(5) => 5,
            _ => created.len(),
        };
        assert_eq!(
            first_page,
            Some(expected_first_page),
            "case {case}: expected {expected_first_page} entries on the first page, \
             got {first_page:?}"
        );
        let mut expected: Vec<String> = created.iter().map(|(name, _)| name.clone()).collect();
        expected.sort();
        assert_eq!(
            seen, expected,
            "case {case}: expected the whole set exactly once and in order, got {seen:?}"
        );
    }

    // A token this listing never issued names no boundary of the result set, so it is
    // refused rather than answered from an arbitrary position.
    for (case, token) in [
        ("not this service's encoding", "not-a-token"),
        ("hex of a name nothing is stored under", "6e6f73756368"),
    ] {
        let (status, refusal) = emulator
            .call(
                "ListStudioLifecycleConfigs",
                &json!({ "NextToken": token, "SortBy": "Name" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for an unusable NextToken, got {status} \
             with {refusal}"
        );
    }
}
