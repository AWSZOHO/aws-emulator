// SPDX-License-Identifier: CC0-1.0

//! The members a listed refresh token carries, and how a token mint refuses a
//! license it cannot resolve — driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rules under test:
//!
//! * every token `ListTokens` reports carries the roles that token includes —
//!   `TokenData.RoleArns`, the "Amazon Resource Names (ARN) of the roles included
//!   in the token", reported as a list that is EMPTY for a token including none
//!   rather than skipped — and the instant the token was created, in the same
//!   ISO8601-UTC form its expiration is reported in; both on every entry,
//!   whatever the create carried.
//! * `CreateToken` refuses a `LicenseArn` that resolves to no license of this
//!   account as invalid input — the modelled `ValidationException`, HTTP 400,
//!   whose `Message` is the fixed text `Invalid license arn: `, the ARN the
//!   request carried, and a period — rather than as a resource that was here and
//!   is gone.
//!
//! The rows of each table differ in what those rules generalise over: how many
//! roles a token embeds and whether it embeds any, how many properties it
//! carries, how long it lives — and, for the refusal, the partition, region,
//! account and resource id of an ARN that parses and names nothing.
//!
//! `CreationTime` is a member the model snapshot does not declare; it is
//! declared from the overlay beside it (`smithy-model/LOCAL-ADDITIONS.md`), and
//! the last test here pins that overlay against the snapshot, declaration for
//! declaration, so a restatement that drops a member, a bound or a pattern
//! fails.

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

/// The published model snapshot: the third-party artefact kept exactly as
/// shipped.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json"
));

/// The overlay beside it, which declares the one member AWS answers with that the
/// snapshot does not.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The shape the overlay restates to add a member to.
const TOKEN_DATA: &str = "com.amazonaws.licensemanager#TokenData";

/// The member the overlay adds, which the snapshot declares nowhere.
const LOCAL_MEMBER: &str = "CreationTime";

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

/// Create one license and return the ARN the service minted, so a token can be
/// made for a license this store HOLDS.
async fn stored_license(router: &MultiServiceRouter, case: &str, client_token: &str) -> String {
    let body = json!({
        "LicenseName": format!("license-{client_token}"),
        "ProductName": "Refresh Token Suite",
        "ProductSKU": format!("sku-{client_token}"),
        "Issuer": {"Name": "Token Issuer"},
        "HomeRegion": SIGNING_REGION,
        "Validity": {"Begin": "2026-01-01T00:00:00Z"},
        "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "10"}],
        "Beneficiary": format!("arn:aws:iam::{ACCOUNT_ID}:root"),
        "ConsumptionConfiguration": {"ProvisionalConfiguration": {"MaxTimeToLiveInMinutes": 60}},
        "ClientToken": client_token,
    });
    let (status, response) = call(router, "CreateLicense", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLicense to answer 200, got {status} {response}"
    );
    response["LicenseArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateLicense answered no LicenseArn: {response}"))
        .to_string()
}

/// `secs` as the ISO8601-UTC calendar instant this service reports an instant in.
fn iso8601(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a representable instant")
}

/// Now, in whole seconds since the Unix epoch.
fn now_secs() -> i64 {
    ::aws_smithy_types::DateTime::from(std::time::SystemTime::now()).secs()
}

/// One row of the token table: what the create carries.
struct Row {
    case: &'static str,
    role_arns: Option<&'static [&'static str]>,
    token_properties: Option<&'static [&'static str]>,
    expiration_in_days: Option<i64>,
}

/// The table: the rows differ in whether the create embeds roles and how many,
/// how many properties it carries, and how long the token lives.
const ROWS: &[Row] = &[
    Row {
        case: "no roles at all",
        role_arns: None,
        token_properties: None,
        expiration_in_days: None,
    },
    Row {
        case: "an explicitly empty role list",
        role_arns: Some(&[]),
        token_properties: Some(&["tenant=acme"]),
        expiration_in_days: Some(1),
    },
    Row {
        case: "one embedded role",
        role_arns: Some(&["arn:aws:iam::000000000000:role/token-one"]),
        token_properties: None,
        expiration_in_days: Some(30),
    },
    Row {
        case: "three embedded roles across two partitions",
        role_arns: Some(&[
            "arn:aws:iam::000000000000:role/token-one",
            "arn:aws-us-gov:iam::000000000000:role/token-two",
            "arn:aws:iam::000000000000:role/path/token-three",
        ]),
        token_properties: Some(&["a", "b", "c"]),
        expiration_in_days: Some(3650),
    },
];

/// The request body one row sends, carrying only the members that row sets.
fn create_body(row: &Row, license_arn: &str, client_token: &str) -> Value {
    let mut body = Map::new();
    body.insert("LicenseArn".to_string(), json!(license_arn));
    body.insert("ClientToken".to_string(), json!(client_token));
    if let Some(role_arns) = row.role_arns {
        body.insert("RoleArns".to_string(), json!(role_arns));
    }
    if let Some(properties) = row.token_properties {
        body.insert("TokenProperties".to_string(), json!(properties));
    }
    if let Some(days) = row.expiration_in_days {
        body.insert("ExpirationInDays".to_string(), json!(days));
    }
    Value::Object(body)
}

#[tokio::test]
async fn every_listed_token_reports_its_roles_and_its_creation_time() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let license_arn = stored_license(&router, case, &format!("members-license-{index}")).await;

        let before = now_secs();
        let (status, created) = call(
            &router,
            "CreateToken",
            &create_body(row, &license_arn, &format!("members-token-{index}")),
        )
        .await;
        let after = now_secs();
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateToken to answer 200, got {status} {created}"
        );
        let id = created["TokenId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateToken answered no TokenId: {created}"))
            .to_string();

        // The record as the read reports it, scoped to the token this create minted.
        let (status, listed) = call(&router, "ListTokens", &json!({"TokenIds": [id]})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTokens to answer 200, got {status} {listed}"
        );
        let tokens = listed["Tokens"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: ListTokens answered no Tokens: {listed}"))
            .clone();
        assert_eq!(
            tokens.len(),
            1,
            "case {case:?}: expected exactly the minted token, got {tokens:?}"
        );
        let token = &tokens[0];

        // The roles the token includes: a list on every entry, empty when the
        // create embedded none.
        assert_eq!(
            token.get("RoleArns").cloned(),
            Some(json!(row.role_arns.unwrap_or_default())),
            "case {case:?}: expected the embedded roles as a list, got {token}"
        );

        // The instant the token was created: present on every entry, a reading of
        // this process's clock rather than a constant, and in the same form the
        // expiration is reported in.
        let creation_time = token
            .get("CreationTime")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the listed token has no CreationTime: {token}"))
            .to_string();
        let created_at = (before..=after)
            .find(|secs| iso8601(*secs) == creation_time)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a CreationTime inside [{}, {}], got {creation_time:?}",
                    iso8601(before),
                    iso8601(after)
                )
            });

        // The two calendar instants of one token agree with each other: the
        // expiration is the creation moved on by the days the create asked for,
        // 365 of them when it asked for none.
        let expected_days = row.expiration_in_days.unwrap_or(365);
        assert_eq!(
            token.get("ExpirationTime").and_then(Value::as_str),
            Some(iso8601(created_at + expected_days * 86_400).as_str()),
            "case {case:?}: expected the expiration {expected_days} day(s) after the \
             creation {creation_time:?}, got {token}"
        );

        // The rest of the entry is the record this create stored.
        assert_eq!(
            token.get("LicenseArn").and_then(Value::as_str),
            Some(license_arn.as_str()),
            "case {case:?}: the read reports another license: {token}"
        );
        assert_eq!(
            token.get("Status").and_then(Value::as_str),
            Some("AVAILABLE"),
            "case {case:?}: expected a minted token to be AVAILABLE, got {token}"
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

#[tokio::test]
async fn a_license_arn_that_names_no_license_is_refused_as_invalid_input() {
    let router = emulator();

    for (index, unknown) in UNKNOWN_LICENSE_ARNS.iter().enumerate() {
        let case = format!("unknown license {unknown}");
        let (status, response) = call(
            &router,
            "CreateToken",
            &json!({"LicenseArn": unknown, "ClientToken": format!("unknown-{index}")}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a token for an unheld license to be refused, got \
             {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected the ARN to be refused as invalid input, got {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("Invalid license arn: {unknown}."),
            "case {case:?}: expected the refusal to echo the rejected ARN, got {response}"
        );
    }

    // The refusal is about the license, not about every mint: the same request
    // against a license this store HOLDS is served, and nothing a refused create
    // named was stored.
    let case = "a license this store holds";
    let license_arn = stored_license(&router, case, "refusal-control").await;
    let (status, response) = call(
        &router,
        "CreateToken",
        &json!({"LicenseArn": license_arn, "ClientToken": "refusal-control-token"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a token for a stored license to be minted, got \
         {status} {response}"
    );
    let (status, listed) = call(&router, "ListTokens", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTokens to answer 200, got {status} {listed}"
    );
    let tokens = listed["Tokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListTokens answered no Tokens: {listed}"))
        .clone();
    assert_eq!(
        tokens.len(),
        1,
        "case {case:?}: expected a refused create to store nothing, got {tokens:?}"
    );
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

/// The constraint traits of one shape declaration: the traits codegen bakes into
/// the member schema (`smithy_query(query="shape",shape="TokenData")` reports the
/// same `length` and `pattern` for the shapes this overlay restates).
fn constraints(declaration: &Value) -> Map<String, Value> {
    const CONSTRAINT_TRAITS: &[&str] = &[
        "smithy.api#length",
        "smithy.api#pattern",
        "smithy.api#range",
        "smithy.api#uniqueItems",
        "smithy.api#enum",
    ];
    let traits = declaration.get("traits").and_then(Value::as_object);
    CONSTRAINT_TRAITS
        .iter()
        .filter_map(|name| {
            traits
                .and_then(|traits| traits.get(*name))
                .map(|value| ((*name).to_string(), value.clone()))
        })
        .collect()
}

#[test]
fn the_overlay_restates_the_snapshot_and_adds_one_member() {
    let snapshot = shapes(SNAPSHOT);
    let overlay = shapes(OVERLAY);

    // The member is a LOCAL addition: the snapshot declares it nowhere on the
    // shape, so the day it does, this assertion fails and the local declaration
    // should give way to the modelled shape.
    let snapshot_members = snapshot[TOKEN_DATA]["members"]
        .as_object()
        .cloned()
        .expect("the snapshot declares TokenData's members");
    assert!(
        !snapshot_members.contains_key(LOCAL_MEMBER),
        "the snapshot now declares {TOKEN_DATA}${LOCAL_MEMBER}: {snapshot_members:?}"
    );

    // The overlay restates every member the snapshot declares, target for target,
    // and adds exactly the local one: a restatement that drops or renames one
    // would take a member off the wire.
    let overlay_members = overlay[TOKEN_DATA]["members"]
        .as_object()
        .cloned()
        .expect("the overlay declares TokenData's members");
    for (member, declaration) in &snapshot_members {
        assert_eq!(
            overlay_members.get(member).map(|m| m["target"].clone()),
            Some(declaration["target"].clone()),
            "the overlay restates {TOKEN_DATA}${member} differently: {overlay_members:?}"
        );
    }
    let added: Vec<&String> = overlay_members
        .keys()
        .filter(|member| !snapshot_members.contains_key(*member))
        .collect();
    assert_eq!(
        added,
        vec![&LOCAL_MEMBER.to_string()],
        "the overlay adds members beyond the local one: {added:?}"
    );

    // Every OTHER shape the overlay restates is the snapshot's own declaration —
    // type, constraint traits and element target — so a member reads and writes
    // exactly what it does against the snapshot, and the local instant carries the
    // form the modelled one does. Only the CONSTRAINT traits are compared: they
    // are what codegen bakes into the schema, where the documentation beside them
    // reaches no caller.
    for (shape_id, declaration) in &overlay {
        if shape_id == TOKEN_DATA {
            continue;
        }
        let modelled = snapshot
            .get(shape_id)
            .unwrap_or_else(|| panic!("the overlay restates {shape_id}, which the snapshot lacks"));
        assert_eq!(
            declaration["type"], modelled["type"],
            "the overlay restates {shape_id} with another type"
        );
        assert_eq!(
            constraints(declaration),
            constraints(modelled),
            "the overlay restates {shape_id} with other constraint traits"
        );
        assert_eq!(
            declaration.get("member").cloned().unwrap_or(Value::Null),
            modelled.get("member").cloned().unwrap_or(Value::Null),
            "the overlay restates {shape_id} with another element"
        );
    }
    assert_eq!(
        overlay_members[LOCAL_MEMBER]["target"],
        snapshot_members["ExpirationTime"]["target"],
        "the local instant should carry the form the modelled one does"
    );
}
