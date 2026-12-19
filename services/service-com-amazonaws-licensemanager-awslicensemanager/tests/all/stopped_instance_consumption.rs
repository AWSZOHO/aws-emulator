// SPDX-License-Identifier: CC0-1.0

//! What a license-configuration READ reports for the licenses its stopped
//! resources hold, and how a license ARN that names no license is refused — driven
//! as awsJson1_1 requests (`POST /`, `X-Amz-Target: AWSLicenseManager.<Operation>`)
//! through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rules under test:
//!
//! * every successful read of a license configuration reports
//!   `ConsumedLicensesByStoppedInstances` — the licenses held by resources that are
//!   stopped — beside the modelled `ConsumedLicenses`, counted off the stored
//!   record, on BOTH read paths: the single-resource `GetLicenseConfiguration` and
//!   every element of `ListLicenseConfigurations`. A configuration no resource has
//!   consumed a license through reports 0 rather than omitting the member.
//! * a request that names a license by its ARN and resolves to no such license is
//!   refused with the sentence every ARN-bearing parameter of this service states
//!   for one that names no such resource: `Invalid license ARN `, the ARN exactly
//!   as the request supplied it, and a period.
//!
//! The rows of each table differ in what those rules generalise over: the dimension
//! a configuration counts by, whether it carries a count and enforces it, how many
//! rules and how much product information it holds, whether it was just created or
//! has since been updated — and, for the refusal, the operation that resolves the
//! ARN and the partition, region, account and resource id of an ARN that parses and
//! names nothing.
//!
//! `ConsumedLicensesByStoppedInstances` is a member the model snapshot does not
//! declare; it is declared from the overlay beside it
//! (`smithy-model/LOCAL-ADDITIONS.md`), and the last test here pins that overlay
//! against the snapshot, declaration for declaration, so a restatement that drops a
//! member fails.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const SIGNING_REGION: &str = "us-east-1";

/// The account the emulator mints its own ARNs under, as `engine::mock_account_id`
/// reports it; the ARNs this suite writes by hand name it too.
const ACCOUNT_ID: &str = "000000000000";

/// The member AWS answers every license-configuration read with, which the
/// snapshot declares on neither read shape.
const LOCAL_MEMBER: &str = "ConsumedLicensesByStoppedInstances";

/// The published model snapshot: the third-party artefact kept exactly as shipped.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json"
));

/// The overlay beside it, which declares the member AWS answers with that the
/// snapshot does not.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The two shapes a license configuration is read through, which the overlay
/// restates to add [`LOCAL_MEMBER`] to.
const READ_SHAPES: &[&str] = &[
    "com.amazonaws.licensemanager#GetLicenseConfigurationResponse",
    "com.amazonaws.licensemanager#LicenseConfiguration",
];

/// One emulator: a single shared engine behind the router, exactly as
/// `core/router` assembles it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService::new(engine),
    );
    router
}

/// Send one awsJson1_1 request and return its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{SIGNING_REGION}/license-manager/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{operation}: response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|t| t.split('#').next_back().unwrap_or(t).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The `Message` of a failure body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One row of the configuration table: what the create carries.
struct Row {
    case: &'static str,
    /// One of the modelled `LicenseCountingType` values
    /// (`smithy_query(query="shape",shape="LicenseCountingType")`).
    counting_type: &'static str,
    license_count: Option<i64>,
    license_count_hard_limit: Option<bool>,
    /// Restrictions the dimension above admits, as the `LicenseRules` member's own
    /// documentation lists them per dimension.
    license_rules: Option<&'static [&'static str]>,
    /// Whether the create carries product information, which only a `vCPU`
    /// configuration may carry about `RDS`.
    rds_product_information: bool,
}

/// The table: the rows differ in the dimension counted by, whether a count is set
/// and enforced, how many rules are carried and whether product information comes
/// with them — everything the reported counts could plausibly key on.
const ROWS: &[Row] = &[
    Row {
        case: "an Instance configuration with nothing but a name",
        counting_type: "Instance",
        license_count: None,
        license_count_hard_limit: None,
        license_rules: None,
        rds_product_information: false,
    },
    Row {
        case: "a Core configuration with a soft count and two rules",
        counting_type: "Core",
        license_count: Some(10),
        license_count_hard_limit: Some(false),
        license_rules: Some(&["#minimumCores=2", "#maximumCores=16"]),
        rds_product_information: false,
    },
    Row {
        case: "a Socket configuration enforcing a hard count",
        counting_type: "Socket",
        license_count: Some(1),
        license_count_hard_limit: Some(true),
        license_rules: Some(&["#allowedTenancy=EC2-DedicatedHost"]),
        rds_product_information: false,
    },
    Row {
        case: "a vCPU configuration carrying product information",
        counting_type: "vCPU",
        license_count: Some(512),
        license_count_hard_limit: Some(true),
        license_rules: Some(&["#honorVcpuOptimization=True"]),
        rds_product_information: true,
    },
];

/// The request body one row sends, carrying only the members that row sets.
fn create_body(row: &Row, index: usize) -> Value {
    let mut body = Map::new();
    body.insert("Name".to_string(), json!(format!("stopped-{index}")));
    body.insert(
        "LicenseCountingType".to_string(),
        json!(row.counting_type),
    );
    if let Some(count) = row.license_count {
        body.insert("LicenseCount".to_string(), json!(count));
    }
    if let Some(hard) = row.license_count_hard_limit {
        body.insert("LicenseCountHardLimit".to_string(), json!(hard));
    }
    if let Some(rules) = row.license_rules {
        body.insert("LicenseRules".to_string(), json!(rules));
    }
    if row.rds_product_information {
        body.insert(
            "ProductInformationList".to_string(),
            json!([{
                "ResourceType": "RDS",
                "ProductInformationFilterList": [{
                    "ProductInformationFilterName": "Engine Edition",
                    "ProductInformationFilterComparator": "EQUALS",
                    "ProductInformationFilterValue": ["sqlserver-ee"],
                }],
            }]),
        );
    }
    Value::Object(body)
}

/// The count `body` reports for the licenses held by stopped resources, which must
/// be a number rather than a missing or null member.
fn stopped_count(case: &str, what: &str, body: &Value) -> i64 {
    body.get(LOCAL_MEMBER)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: {what} reports no {LOCAL_MEMBER} as a number: {body}")
        })
}

#[tokio::test]
async fn both_read_paths_report_the_licenses_stopped_resources_hold() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (status, created) = call(
            &router,
            "CreateLicenseConfiguration",
            &create_body(row, index),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateLicenseConfiguration to answer 200, got \
             {status} {created}"
        );
        let arn = created["LicenseConfigurationArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the create answered no LicenseConfigurationArn: {created}")
            })
            .to_string();

        // The single-resource read: the member is reported, and a configuration
        // nothing is associated with holds nothing through a stopped resource.
        let (status, read) = call(
            &router,
            "GetLicenseConfiguration",
            &json!({"LicenseConfigurationArn": arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLicenseConfiguration to answer 200, got {status} {read}"
        );
        let held = stopped_count(case, "the single-resource read", &read);
        assert_eq!(
            held, 0,
            "case {case:?}: no resource has consumed a license through this \
             configuration, so none of its resources are stopped holding one, got \
             {held}"
        );
        // The counter is a PART of what the configuration has consumed, never more:
        // a stopped resource keeps licenses it was already assigned.
        let consumed = read["ConsumedLicenses"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: the read reports no ConsumedLicenses: {read}")
        });
        assert!(
            held <= consumed,
            "case {case:?}: expected the stopped holding {held} to be part of the \
             {consumed} consumed, got more"
        );

        // The list reports the same projection for the same configuration.
        let (status, listed) = call(
            &router,
            "ListLicenseConfigurations",
            &json!({"LicenseConfigurationArns": [arn]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListLicenseConfigurations to answer 200, got \
             {status} {listed}"
        );
        let elements = listed["LicenseConfigurations"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the list answered no LicenseConfigurations: {listed}")
            })
            .clone();
        assert_eq!(
            elements.len(),
            1,
            "case {case:?}: expected exactly the created configuration, got {elements:?}"
        );
        assert_eq!(
            stopped_count(case, "the listed element", &elements[0]),
            held,
            "case {case:?}: the list and the get disagree about {LOCAL_MEMBER}: \
             {listed} vs {read}"
        );

        // An update that changes the count and the status leaves the read reporting
        // the member: it is unconditional, not a freshly-created-resource case.
        let (status, updated) = call(
            &router,
            "UpdateLicenseConfiguration",
            &json!({
                "LicenseConfigurationArn": arn,
                "LicenseCount": 64,
                "LicenseCountHardLimit": false,
                "LicenseConfigurationStatus": "DISABLED",
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateLicenseConfiguration to answer 200, got \
             {status} {updated}"
        );
        let (status, after) = call(
            &router,
            "GetLicenseConfiguration",
            &json!({"LicenseConfigurationArn": arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the post-update read to answer 200, got {status} {after}"
        );
        assert_eq!(
            after["Status"].as_str(),
            Some("DISABLED"),
            "case {case:?}: the update did not land: {after}"
        );
        assert_eq!(
            stopped_count(case, "the post-update read", &after),
            held,
            "case {case:?}: an update that changed the count and the status changed \
             what stopped resources hold: {after}"
        );
    }
}

/// Well-formed license ARNs that name no license of this emulator: they differ in
/// partition, region, account and resource id, so no one shape of ARN is what the
/// refusal keys on.
const UNKNOWN_LICENSE_ARNS: &[&str] = &[
    "arn:aws:license-manager::000000000000:license:l-00000000000000000000000000000000",
    "arn:aws:license-manager:us-east-1:000000000000:license:l-1234567890abcdef1234567890abcdef",
    "arn:aws-us-gov:license-manager:us-gov-west-1:123456789012:license:l-abcdefabcdefabcdefabcdefabcdefab",
    "arn:aws-cn:license-manager:cn-north-1:210987654321:license:l-ffffffffffffffffffffffffffffffff",
];

/// Every operation that resolves a license by the `LicenseArn` parameter and
/// answers an unresolvable one itself, with the rest of the request that operation
/// requires. `CreateToken` is not among them: it states its own recorded sentence
/// (`tests/all/refresh_token_members.rs` pins it).
fn license_arn_requests(arn: &str, index: usize) -> Vec<(&'static str, Value)> {
    vec![
        (
            "DeleteLicense",
            json!({"LicenseArn": arn, "SourceVersion": "1"}),
        ),
        ("GetLicense", json!({"LicenseArn": arn})),
        ("GetLicenseUsage", json!({"LicenseArn": arn})),
        (
            "CreateGrant",
            json!({
                "ClientToken": format!("unknown-license-{index}"),
                "GrantName": format!("grant-{index}"),
                "LicenseArn": arn,
                "Principals": [format!("arn:aws:iam::{ACCOUNT_ID}:root")],
                "HomeRegion": SIGNING_REGION,
                "AllowedOperations": ["CheckoutLicense"],
            }),
        ),
    ]
}

#[tokio::test]
async fn a_license_arn_that_names_no_license_is_refused_with_the_arn_it_named() {
    let router = emulator();

    for (index, unknown) in UNKNOWN_LICENSE_ARNS.iter().enumerate() {
        for (operation, request) in license_arn_requests(unknown, index) {
            let case = format!("{operation} on {unknown}");
            let (status, response) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected an ARN that names no license to be refused, \
                 got {status} {response}"
            );
            assert_eq!(
                error_code(&response),
                "InvalidParameterValueException",
                "case {case:?}: expected the modelled bad-parameter class, got {response}"
            );
            assert_eq!(
                error_message(&response),
                format!("Invalid license ARN {unknown}."),
                "case {case:?}: expected the refusal to name the resource and echo the \
                 ARN, got {response}"
            );
        }
    }
}

/// The `shapes` map of one model document.
fn shapes(document: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(document)
        .expect("the model document is JSON")
        .get("shapes")
        .and_then(Value::as_object)
        .cloned()
        .expect("the model document declares shapes")
}

#[test]
fn the_overlay_adds_one_member_to_each_read_shape_and_restates_the_rest() {
    let snapshot = shapes(SNAPSHOT);
    let overlay = shapes(OVERLAY);

    for shape_id in READ_SHAPES {
        let snapshot_members = snapshot[*shape_id]["members"]
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("the snapshot declares {shape_id}'s members"));
        let overlay_members = overlay[*shape_id]["members"]
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("the overlay declares {shape_id}'s members"));

        // The member is a LOCAL addition: the snapshot declares it nowhere on the
        // shape, so the day it does, this assertion fails and the local declaration
        // should give way to the modelled shape.
        assert!(
            !snapshot_members.contains_key(LOCAL_MEMBER),
            "the snapshot now declares {shape_id}${LOCAL_MEMBER}: {snapshot_members:?}"
        );

        // The overlay restates every member the snapshot declares, target for
        // target: a restatement that drops or renames one would take a member off
        // the wire.
        for (member, declaration) in &snapshot_members {
            assert_eq!(
                overlay_members.get(member).map(|m| m["target"].clone()),
                Some(declaration["target"].clone()),
                "the overlay restates {shape_id}${member} differently: {overlay_members:?}"
            );
        }
        let added: Vec<&String> = overlay_members
            .keys()
            .filter(|member| !snapshot_members.contains_key(*member))
            .collect();
        assert_eq!(
            added,
            vec![&LOCAL_MEMBER.to_string()],
            "the overlay adds members to {shape_id} beyond the local one: {added:?}"
        );

        // The added count carries the form the modelled count beside it does, so
        // both read as one kind of number.
        assert_eq!(
            overlay_members[LOCAL_MEMBER]["target"],
            snapshot_members["ConsumedLicenses"]["target"],
            "the local count should carry the form the modelled one does on {shape_id}"
        );
    }
}
