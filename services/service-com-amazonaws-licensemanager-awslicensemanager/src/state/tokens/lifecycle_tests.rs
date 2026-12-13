// SPDX-License-Identifier: CC0-1.0

//! The token lifecycle over the wire: `CreateToken`, `ListTokens` and `DeleteToken`,
//! driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rules under test:
//!
//! * `CreateToken` persists ONE token record for the license it names and answers from
//!   it: the refresh token it hands back is a JWT whose claims are that record — the
//!   license ARN as the `aud` claim, the caller's `TokenProperties` as the `amr` claim,
//!   the roles the request asked to embed, and an `exp` that is the creation instant
//!   plus the days the request asked for, 365 of them when it asked for none — and
//!   `ListTokens` reports the same record, member for member, whatever the values,
//!   sizes and counts the create carried.
//! * `ClientToken` is the caller's idempotency token: the repeat of an accepted create
//!   reports the token that create minted and mints nothing new.
//! * a delete RETIRES the token an id names — the record stays, reported as deleted
//!   from then on — so a delete of a stored id is answered the same way however often
//!   it is asked, and only an id this service never issued is refused.
//! * a walk of the stored tokens reports each of them exactly once, in one stable total
//!   order, whatever page size it is walked at, and scopes on the ids and the one
//!   documented filter.
//! * a request naming a license the store does not hold, or an expiration that is not a
//!   duration, is refused with the modelled 400 for that class and nothing is stored.
//!
//! Every assertion is about STORED state: a response is checked against what an
//! earlier, different call persisted, never against a value this file hands the service
//! and reads straight back out of the same response.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

use ::base64::Engine as _;
use ::serde_json::{json, Value};
use ::smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const SIGNING_REGION: &str = "us-east-1";

/// The canonical account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// 2020-01-01T00:00:00Z in whole seconds since the Unix epoch: the floor an instant
/// this emulator minted from the host clock is after, so a constant or a zero cannot
/// pass for one.
const EPOCH_SECONDS_FLOOR: i64 = 1_577_836_800;

/// Seconds in a day, the unit `ExpirationInDays` counts in.
const SECONDS_PER_DAY: i64 = 86_400;

/// One emulator: a single shared engine behind the router, exactly as `core/router`
/// assembles it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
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
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&bytes).unwrap_or_else(|e| {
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
        .map(|kind| kind.split('#').next_back().unwrap_or(kind).to_string())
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

/// Create one license and return the ARN the service minted, so a token can be made
/// for a license this store HOLDS.
async fn license(router: &MultiServiceRouter, case: &str, client_token: &str) -> String {
    let body = json!({
        "LicenseName": format!("license-{client_token}"),
        "ProductName": "Token Suite",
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

/// The claims of a compact-JWS refresh token, with every segment checked to be the
/// shape a JWT carries.
fn claims_of(case: &str, token: &str) -> Value {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "case {case:?}: expected a compact JWS of three segments, got {token:?}"
    );
    assert!(
        !token.chars().any(char::is_whitespace) && token.len() <= 4096,
        "case {case:?}: the token is not a `TokenString` (no whitespace, at most 4096 \
         characters), got {token:?}"
    );
    let header: Value = decoded_segment(case, segments[0]);
    assert_eq!(
        header,
        json!({"alg": "HS256", "typ": "JWT"}),
        "case {case:?}: expected a JWT header, got {header}"
    );
    assert!(
        !segments[2].is_empty(),
        "case {case:?}: the token carries no signature segment: {token:?}"
    );
    decoded_segment(case, segments[1])
}

/// One base64url segment of a compact JWS, decoded as JSON.
fn decoded_segment(case: &str, segment: &str) -> Value {
    let bytes = ::base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(segment)
        .unwrap_or_else(|e| panic!("case {case:?}: segment {segment:?} is not base64url: {e}"));
    ::serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        panic!(
            "case {case:?}: segment {segment:?} is not JSON ({e}): {}",
            String::from_utf8_lossy(&bytes)
        )
    })
}

/// `secs` as the ISO8601-UTC calendar instant this service reports an expiration in.
fn iso8601(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a representable instant")
}

/// Now, in whole seconds since the Unix epoch: the ceiling an instant this emulator
/// minted before this reading is at or below, so a value past it would name a moment
/// that has not happened.
fn now_secs() -> i64 {
    ::aws_smithy_types::DateTime::from(SystemTime::now()).secs()
}

/// The tokens a walk of the store reports for `body`, failing the case when the read
/// did not succeed.
async fn list_ok(router: &MultiServiceRouter, case: &str, body: &Value) -> (Vec<Value>, Value) {
    let (status, response) = call(router, "ListTokens", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTokens to answer 200, got {status} {response}"
    );
    let tokens = response["Tokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListTokens answered no Tokens: {response}"))
        .clone();
    (tokens, response.get("NextToken").cloned().unwrap_or(Value::Null))
}

/// The one stored token `id` names, failing the case when the store reports no such
/// token.
async fn stored_token(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (tokens, _) = list_ok(router, case, &json!({"TokenIds": [id]})).await;
    assert_eq!(
        tokens.len(),
        1,
        "case {case:?}: expected the store to report exactly the token {id:?}, got {tokens:?}"
    );
    tokens[0].clone()
}

/// One row of the create table: what the request carries.
struct Row {
    case: &'static str,
    expiration_in_days: Option<i64>,
    token_properties: Option<&'static [&'static str]>,
    role_arns: Option<&'static [&'static str]>,
}

/// The create table: the rows differ in what the rule generalises over — whether the
/// request names an expiration and how long it is, how many properties it carries (the
/// model caps them at three) and how many roles it embeds.
const ROWS: &[Row] = &[
    Row {
        case: "no expiration, no properties, no roles",
        expiration_in_days: None,
        token_properties: None,
        role_arns: None,
    },
    Row {
        case: "one day, one property",
        expiration_in_days: Some(1),
        token_properties: Some(&["tenant=acme"]),
        role_arns: None,
    },
    Row {
        case: "thirty days, three properties, one role",
        expiration_in_days: Some(30),
        token_properties: Some(&["a", "b", "c"]),
        role_arns: Some(&["arn:aws:iam::000000000000:role/token-one"]),
    },
    Row {
        case: "ten years, two roles",
        expiration_in_days: Some(3650),
        token_properties: None,
        role_arns: Some(&[
            "arn:aws:iam::000000000000:role/token-one",
            "arn:aws:iam::000000000000:role/token-two",
        ]),
    },
    Row {
        case: "zero days expires at its creation",
        expiration_in_days: Some(0),
        token_properties: Some(&["single"]),
        role_arns: None,
    },
];

/// The request body one row sends, carrying only the members that row sets.
fn create_body(row: &Row, license_arn: &str, client_token: &str) -> Value {
    let mut body = ::serde_json::Map::new();
    body.insert("LicenseArn".to_string(), json!(license_arn));
    body.insert("ClientToken".to_string(), json!(client_token));
    if let Some(days) = row.expiration_in_days {
        body.insert("ExpirationInDays".to_string(), json!(days));
    }
    if let Some(properties) = row.token_properties {
        body.insert("TokenProperties".to_string(), json!(properties));
    }
    if let Some(role_arns) = row.role_arns {
        body.insert("RoleArns".to_string(), json!(role_arns));
    }
    Value::Object(body)
}

#[tokio::test]
async fn token_claims_and_expiry_follow_the_request() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let license_arn = license(&router, case, &format!("license-{index}")).await;
        let body = create_body(row, &license_arn, &format!("token-{index}"));

        let before = now_secs();
        let (status, response) = call(&router, "CreateToken", &body).await;
        let after = now_secs();
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateToken to answer 200, got {status} {response}"
        );

        // The minted identity: a canonical UUID — the form a License Manager token id
        // is reported in — and the only token type the model declares.
        let id = response["TokenId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateToken answered no TokenId: {response}"))
            .to_string();
        assert!(
            ::uuid::Uuid::parse_str(&id).is_ok_and(|parsed| parsed.to_string() == id),
            "case {case:?}: expected a canonical UUID token id, got {id:?}"
        );
        assert_eq!(
            response["TokenType"].as_str(),
            Some("REFRESH_TOKEN"),
            "case {case:?}: expected the modelled TokenType, got {response}"
        );

        // The token itself: a JWT whose claims are the record the create stored.
        let token = response["Token"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateToken answered no Token: {response}"))
            .to_string();
        let claims = claims_of(case, &token);
        assert_eq!(
            claims["aud"].as_str(),
            Some(license_arn.as_str()),
            "case {case:?}: expected the license ARN as the aud claim, got {claims}"
        );
        assert_eq!(
            claims.get("amr").cloned(),
            row.token_properties.map(|properties| json!(properties)),
            "case {case:?}: expected the token properties as the amr claim, got {claims}"
        );
        assert_eq!(
            claims.get("RoleArns").cloned(),
            row.role_arns.map(|role_arns| json!(role_arns)),
            "case {case:?}: expected the embedded roles in the claims, got {claims}"
        );
        assert_eq!(
            claims["jti"].as_str(),
            Some(id.as_str()),
            "case {case:?}: expected the minted id as the jti claim, got {claims}"
        );

        // The expiration is counted in days from the creation, and the creation is a
        // reading of this process's clock rather than a constant.
        let issued_at = claims["iat"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: the claims carry no iat: {claims}"));
        let expires_at = claims["exp"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: the claims carry no exp: {claims}"));
        assert!(
            (EPOCH_SECONDS_FLOOR..=after).contains(&issued_at) && issued_at >= before,
            "case {case:?}: expected the iat claim inside [{before}, {after}], got {issued_at}"
        );
        let expected_days = row.expiration_in_days.unwrap_or(365);
        assert_eq!(
            expires_at - issued_at,
            expected_days * SECONDS_PER_DAY,
            "case {case:?}: expected the exp claim {expected_days} day(s) after the iat \
             claim {issued_at}, got {expires_at}"
        );

        // The same record, read back through the operation that reports it.
        let stored = stored_token(&router, case, &id).await;
        assert_eq!(
            stored["TokenId"].as_str(),
            Some(id.as_str()),
            "case {case:?}: the store reports another token: {stored}"
        );
        assert_eq!(
            stored["LicenseArn"].as_str(),
            Some(license_arn.as_str()),
            "case {case:?}: the store reports another license: {stored}"
        );
        assert_eq!(
            stored["TokenType"].as_str(),
            Some("REFRESH_TOKEN"),
            "case {case:?}: the store reports another token type: {stored}"
        );
        assert_eq!(
            stored["Status"].as_str(),
            Some("AVAILABLE"),
            "case {case:?}: expected a minted token to be AVAILABLE, got {stored}"
        );
        assert_eq!(
            stored.get("TokenProperties").cloned(),
            row.token_properties.map(|properties| json!(properties)),
            "case {case:?}: the store reports other token properties: {stored}"
        );
        assert_eq!(
            stored.get("RoleArns").cloned(),
            row.role_arns.map(|role_arns| json!(role_arns)),
            "case {case:?}: the store reports other roles: {stored}"
        );
        assert_eq!(
            stored["ExpirationTime"].as_str(),
            Some(iso8601(expires_at).as_str()),
            "case {case:?}: expected the expiration the token's exp claim names, \
             reported in ISO8601-UTC, got {stored}"
        );
    }
}

#[tokio::test]
async fn one_client_token_mints_one_token() {
    let router = emulator();
    let case = "a repeated client token";
    let license_arn = license(&router, case, "idempotent-license").await;
    let body = json!({
        "LicenseArn": license_arn,
        "ClientToken": "idempotent-token",
        "ExpirationInDays": 7,
        "TokenProperties": ["one"],
    });

    let (status, first) = call(&router, "CreateToken", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the first CreateToken to answer 200, got {status} {first}"
    );
    let (status, again) = call(&router, "CreateToken", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the repeat to answer 200, got {status} {again}"
    );
    assert_eq!(
        first, again,
        "case {case:?}: expected the repeat to report the minted token, got {again} \
         after {first}"
    );

    // The repeat minted nothing: the store still holds exactly one token.
    let (tokens, _) = list_ok(&router, case, &json!({})).await;
    assert_eq!(
        tokens.len(),
        1,
        "case {case:?}: expected one stored token after the repeat, got {tokens:?}"
    );

    // Another client token on the same license is another token.
    let other = json!({
        "LicenseArn": license_arn,
        "ClientToken": "idempotent-token-2",
        "ExpirationInDays": 7,
    });
    let (status, response) = call(&router, "CreateToken", &other).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a second client token to answer 200, got {status} {response}"
    );
    assert_ne!(
        response["TokenId"], first["TokenId"],
        "case {case:?}: expected another client token to mint another token, got {response}"
    );
    let (tokens, _) = list_ok(&router, case, &json!({})).await;
    assert_eq!(
        tokens.len(),
        2,
        "case {case:?}: expected two stored tokens, got {tokens:?}"
    );
}

#[tokio::test]
async fn delete_retires_a_token_and_refuses_an_unissued_id() {
    let router = emulator();
    let case = "a deleted token";
    let license_arn = license(&router, case, "delete-license").await;
    let (status, created) = call(
        &router,
        "CreateToken",
        &json!({
            "LicenseArn": license_arn,
            "ClientToken": "delete-token",
            "TokenProperties": ["kept"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateToken to answer 200, got {status} {created}"
    );
    let id = created["TokenId"].as_str().expect("a minted token id").to_string();
    let before_delete = stored_token(&router, case, &id).await;
    let minted_expiry = before_delete["ExpirationTime"]
        .as_str()
        .expect("a stored expiration")
        .to_string();

    // Twice: a delete of a stored id is answered the same way however often it is
    // asked, and the record it retires stays, reported as deleted and expiring at the
    // delete rather than at the instant it would have been valid until.
    let mut cut_expiry = None;
    for attempt in 1..=2 {
        let before = now_secs();
        let (status, response) =
            call(&router, "DeleteToken", &json!({"TokenId": id.clone()})).await;
        let after = now_secs();
        assert_eq!(
            status, 200,
            "case {case:?}: expected delete attempt {attempt} to answer 200, got {status} \
             {response}"
        );
        let stored = stored_token(&router, case, &id).await;
        assert_eq!(
            stored["Status"].as_str(),
            Some("DELETED"),
            "case {case:?}: expected the retired token to be DELETED after attempt \
             {attempt}, got {stored}"
        );
        let expiry = stored["ExpirationTime"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the retired token has no ExpirationTime: {stored}"))
            .to_string();
        match &cut_expiry {
            // The first delete cuts the expiration back to its own instant, which is
            // before the one the create stored.
            None => {
                assert!(
                    expiry < minted_expiry
                        && (iso8601(before)..=iso8601(after)).contains(&expiry),
                    "case {case:?}: expected the retired token to expire at the delete, \
                     between {} and {}, and before the minted {minted_expiry}, got \
                     {expiry}",
                    iso8601(before),
                    iso8601(after)
                );
                cut_expiry = Some(expiry);
            }
            // A repeat moves nothing: a cut expiration can only ever move earlier, and
            // this one is already in the past.
            Some(cut) => assert_eq!(
                &expiry, cut,
                "case {case:?}: delete attempt {attempt} moved the expiration again: \
                 {expiry} after {cut}"
            ),
        }
        for member in ["TokenId", "TokenType", "LicenseArn", "TokenProperties"] {
            assert_eq!(
                stored.get(member),
                before_delete.get(member),
                "case {case:?}: delete attempt {attempt} changed {member}: {stored}"
            );
        }
    }

    // An id this service never issued names no token: the one case a delete refuses.
    for unissued in [
        "00000000-0000-4000-8000-000000000000",
        "not-a-token-id",
        &id.replace('-', ""),
    ] {
        let (status, response) =
            call(&router, "DeleteToken", &json!({"TokenId": unissued})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the unissued id {unissued:?} to be refused, got \
             {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidParameterValueException",
            "case {case:?}: expected the unissued id {unissued:?} to be refused as an \
             unusable parameter value, got {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("Invalid Token ID {unissued}."),
            "case {case:?}: expected the refusal to name the id it could not resolve, \
             got {response}"
        );
    }
}

#[tokio::test]
async fn a_walk_reports_every_stored_token_once_and_scopes_on_the_request() {
    let router = emulator();
    let case = "a paged walk";
    let first_license = license(&router, case, "walk-license-1").await;
    let second_license = license(&router, case, "walk-license-2").await;

    let mut ids_of_first = BTreeSet::new();
    let mut every_id = BTreeSet::new();
    for index in 0..5 {
        // The first three tokens are of one license, the rest of the other, so the
        // filter below has something to leave out.
        let license_arn = if index < 3 {
            &first_license
        } else {
            &second_license
        };
        let (status, response) = call(
            &router,
            "CreateToken",
            &json!({
                "LicenseArn": license_arn,
                "ClientToken": format!("walk-token-{index}"),
                "ExpirationInDays": index + 1,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateToken {index} to answer 200, got {status} {response}"
        );
        let id = response["TokenId"]
            .as_str()
            .expect("a minted token id")
            .to_string();
        if index < 3 {
            ids_of_first.insert(id.clone());
        }
        every_id.insert(id);
    }

    // Every page size reports each stored token exactly once, in one stable order.
    for page_size in [1_usize, 2, 5, 100] {
        let mut walked = Vec::new();
        let mut next_token = Value::Null;
        loop {
            let mut body = ::serde_json::Map::new();
            body.insert("MaxResults".to_string(), json!(page_size));
            if let Some(token) = next_token.as_str() {
                body.insert("NextToken".to_string(), json!(token));
            }
            let (page, next) = list_ok(&router, case, &Value::Object(body)).await;
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page of at most {page_size} carries {} tokens",
                page.len()
            );
            for token in &page {
                walked.push(
                    token["TokenId"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: a listed token has no id: {token}"))
                        .to_string(),
                );
            }
            next_token = next;
            if next_token.as_str().is_none() {
                break;
            }
        }
        let expected: Vec<String> = every_id.iter().cloned().collect();
        assert_eq!(
            walked, expected,
            "case {case:?}: a walk at page size {page_size} reported {walked:?}, expected \
             every stored token once, in store order: {expected:?}"
        );
    }

    // The documented filter scopes the walk to the licenses it names.
    let (tokens, _) = list_ok(
        &router,
        case,
        &json!({"Filters": [{"Name": "LicenseArns", "Values": [first_license]}]}),
    )
    .await;
    let filtered: BTreeSet<String> = tokens
        .iter()
        .map(|token| token["TokenId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        filtered, ids_of_first,
        "case {case:?}: expected the filter to report the tokens of one license, got \
         {filtered:?}"
    );

    // A filter this operation does not scope on, and a page token it never issued, are
    // refused rather than served a page of something else.
    for (what, body) in [
        (
            "an unsupported filter",
            json!({"Filters": [{"Name": "TokenIds", "Values": ["x"]}]}),
        ),
        (
            "a filter carrying two values",
            json!({"Filters": [{"Name": "LicenseArns", "Values": [first_license, second_license]}]}),
        ),
        ("an unissued page token", json!({"NextToken": "006e6f74"})),
    ] {
        let (status, response) = call(&router, "ListTokens", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {what} to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected {what} to be refused as a validation failure, got \
             {response}"
        );
    }
}

#[tokio::test]
async fn an_access_token_is_exchanged_only_for_a_live_refresh_token() {
    let router = emulator();
    let case = "an exchanged refresh token";
    let license_arn = license(&router, case, "exchange-license").await;
    let (status, created) = call(
        &router,
        "CreateToken",
        &json!({
            "LicenseArn": license_arn,
            "ClientToken": "exchange-token",
            "TokenProperties": ["first", "second"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateToken to answer 200, got {status} {created}"
    );
    let id = created["TokenId"].as_str().expect("a minted token id").to_string();
    let refresh_token = created["Token"].as_str().expect("a minted token").to_string();
    let before_exchange = stored_token(&router, case, &id).await;

    // The exchange answers the access token the stored record stands for: an hour-long
    // JWT over the same license and token, which is not the refresh token itself.
    for properties in [None, Some(vec!["first"]), Some(vec!["first", "second"])] {
        let what = format!("{properties:?}");
        let mut body = ::serde_json::Map::new();
        body.insert("Token".to_string(), json!(refresh_token));
        if let Some(properties) = &properties {
            body.insert("TokenProperties".to_string(), json!(properties));
        }
        let (status, response) = call(&router, "GetAccessToken", &Value::Object(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the exchange with {what} to answer 200, got {status} \
             {response}"
        );
        let access_token = response["AccessToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the exchange answered no AccessToken: {response}")
            })
            .to_string();
        assert_ne!(
            access_token, refresh_token,
            "case {case:?}: the exchange handed the refresh token back: {response}"
        );
        let claims = claims_of(case, &access_token);
        assert_eq!(
            claims["aud"].as_str(),
            Some(license_arn.as_str()),
            "case {case:?}: expected the access token to be for the same license, got {claims}"
        );
        assert_eq!(
            claims["sub"].as_str(),
            Some(id.as_str()),
            "case {case:?}: expected the access token to name the stored token, got {claims}"
        );
        let issued_at = claims["iat"].as_i64().expect("an iat claim");
        let expires_at = claims["exp"].as_i64().expect("an exp claim");
        assert_eq!(
            expires_at - issued_at,
            3600,
            "case {case:?}: expected an access token valid for one hour, got {claims}"
        );
    }

    // The exchange persisted nothing: the stored token is exactly what it was.
    assert_eq!(
        stored_token(&router, case, &id).await,
        before_exchange,
        "case {case:?}: the exchange changed the stored token"
    );

    // Text this service never minted, and properties the token does not carry, are
    // refused rather than exchanged.
    let forged = {
        let mut segments: Vec<&str> = refresh_token.split('.').collect();
        segments[2] = "Zm9yZ2VkLW1hYw";
        segments.join(".")
    };
    for (what, body) in [
        ("a token of no claims", json!({"Token": "not.a.jwt"})),
        ("a token with another signature", json!({"Token": forged})),
        (
            "a property the token does not carry",
            json!({"Token": refresh_token, "TokenProperties": ["third"]}),
        ),
    ] {
        let (status, response) = call(&router, "GetAccessToken", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {what} to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected {what} to be refused as a validation failure, got \
             {response}"
        );
    }

    // A retired refresh token stands for nothing any more.
    let (status, response) = call(&router, "DeleteToken", &json!({"TokenId": id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteToken to answer 200, got {status} {response}"
    );
    let (status, response) = call(&router, "GetAccessToken", &json!({"Token": refresh_token})).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a retired token to be refused, got {status} {response}"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case {case:?}: expected a retired token to be refused as a validation failure, \
         got {response}"
    );
}

#[tokio::test]
async fn a_token_this_store_cannot_back_is_refused() {
    let router = emulator();
    let case = "an unbacked token";
    let license_arn = license(&router, case, "refusal-license").await;

    // A token is a token FOR a license, so a license this store does not hold has no
    // token to mint, and nothing is stored for it.
    let unknown = format!("arn:aws:license-manager:{SIGNING_REGION}:{ACCOUNT_ID}:license:l-{}", "0".repeat(32));
    let (status, response) = call(
        &router,
        "CreateToken",
        &json!({"LicenseArn": unknown, "ClientToken": "unknown-license"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a token for an unheld license to be refused, got \
         {status} {response}"
    );
    assert_eq!(
        error_code(&response),
        "ResourceNotFoundException",
        "case {case:?}: expected the refusal to be a missing resource, got {response}"
    );
    assert_eq!(
        error_message(&response),
        "Invalid value of licenseArn.",
        "case {case:?}: expected the refusal to name the member, got {response}"
    );

    // An expiration counts days from the creation, so it has no meaning below zero.
    let (status, response) = call(
        &router,
        "CreateToken",
        &json!({
            "LicenseArn": license_arn,
            "ClientToken": "negative-expiration",
            "ExpirationInDays": -1,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a negative expiration to be refused, got {status} {response}"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case {case:?}: expected the refusal to be a validation failure, got {response}"
    );

    // Neither refusal stored anything.
    let (tokens, _) = list_ok(&router, case, &json!({})).await;
    assert!(
        tokens.is_empty(),
        "case {case:?}: expected a refused create to store nothing, got {tokens:?}"
    );
}
