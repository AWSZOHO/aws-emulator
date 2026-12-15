// SPDX-License-Identifier: CC0-1.0

//! Which error code this service answers a request that was refused BEFORE its handler
//! ran, driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same `MultiServiceRouter`
//! the production emulator mounts.
//!
//! The rule under test: a request refused before its handler ran is answered under an
//! error code the REFUSED OPERATION'S OWN model declares — so an operation whose model
//! declares no `InvalidParameterValueException` keeps the `ValidationException` the
//! centralized walk raises, whether or not the operation behind it is implemented, and
//! only an operation whose model declares `InvalidParameterValueException` and no
//! `ValidationException` restates it as a parameter value this service will not accept.
//! The one refusal that crosses those lists is a COLLECTION outside the `@length` the
//! model publishes for it, which this service reports as a caller-supplied value outside
//! a published bound whatever the operation's own error list says
//! (`super::quoted_collection_tests` is the suite for its sentence).
//!
//! That is what [`super::modelled_refusal_table`] encodes, so this suite is what keeps
//! the table keyed to the model: an operation entering or leaving one of those error
//! lists changes the code these cases expect.
//!
//! The cases span the refusal KINDS the walk can find — a `@required` member the
//! request omits, a string outside its `@pattern`, a list past its `@length`, a number
//! outside its `@range`, each on its published bound and one step past it — and both
//! implemented operations and one still a stub.

use ::serde_json::{json, Value};

use crate::state::test_support::{call, emulator, error_code, ACCOUNT_ID, SIGNING_REGION};

/// The code the centralized walk refuses a request under when the operation's own model
/// declares it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The code this service restates a refusal under for an operation whose model declares
/// no `ValidationException`.
const INVALID_PARAMETER_VALUE_EXCEPTION: &str = "InvalidParameterValueException";

/// The smallest and the largest page `ListTokens` may ask for: the `@range` its
/// `MaxResults` member targets
/// (`smithy_query(query="operation",operation="ListTokens")`).
const MIN_MAX_RESULTS: i64 = 1;

/// See [`MIN_MAX_RESULTS`].
const MAX_MAX_RESULTS: i64 = 100;

/// The most entries `TokenProperties` may carry: the `@length` of the `MaxSize3StringList`
/// it targets (`smithy_query(query="operation",operation="CreateToken")`).
const MAX_TOKEN_PROPERTIES: usize = 3;

/// A license ARN of this emulator's own shape, for a request that is refused before any
/// handler could resolve it.
fn license_arn() -> String {
    format!("arn:aws:license-manager:{SIGNING_REGION}:{ACCOUNT_ID}:license:l-{}", "0".repeat(32))
}

/// One row: the operation, the body to send it, and the error code that operation's own
/// model leaves this service to refuse it under.
struct RefusalCase {
    case: &'static str,
    operation: &'static str,
    body: Value,
    expected: &'static str,
}

/// Every row of the table, built once so the case names stay beside the bodies.
fn refusal_cases() -> Vec<RefusalCase> {
    vec![
        // `CreateToken`, `DeleteToken`, `GetAccessToken` and `CreateLicenseVersion`
        // declare `ValidationException` and no `InvalidParameterValueException`
        // (`smithy_query(query="digest")`), so every refusal found before their handlers
        // run stays in the walk's own envelope — except a COLLECTION outside the
        // `@length` the model publishes for it, which this service reports as a
        // caller-supplied value outside a published bound whatever the operation (see
        // `super::quoted_collection_tests`).
        RefusalCase {
            case: "CreateToken without LicenseArn",
            operation: "CreateToken",
            body: json!({"ClientToken": "scope-suite-1"}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "CreateToken without ClientToken",
            operation: "CreateToken",
            body: json!({"LicenseArn": license_arn()}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "CreateToken with a ClientToken outside its pattern",
            operation: "CreateToken",
            body: json!({"LicenseArn": license_arn(), "ClientToken": "has a space"}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "CreateToken with one TokenProperty past the published length",
            operation: "CreateToken",
            body: json!({
                "LicenseArn": license_arn(),
                "ClientToken": "scope-suite-2",
                "TokenProperties": vec!["p".to_string(); MAX_TOKEN_PROPERTIES + 1],
            }),
            expected: INVALID_PARAMETER_VALUE_EXCEPTION,
        },
        RefusalCase {
            case: "CreateToken past the published length and missing a required member",
            operation: "CreateToken",
            body: json!({
                "ClientToken": "scope-suite-3",
                "TokenProperties": vec!["p".to_string(); MAX_TOKEN_PROPERTIES + 1],
            }),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "DeleteToken without TokenId",
            operation: "DeleteToken",
            body: json!({}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "GetAccessToken without Token",
            operation: "GetAccessToken",
            body: json!({}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "GetAccessToken with a Token outside its pattern",
            operation: "GetAccessToken",
            body: json!({"Token": ""}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "GetAccessToken with one TokenProperty past the published length",
            operation: "GetAccessToken",
            body: json!({
                "Token": "a.refresh.token",
                "TokenProperties": vec!["p".to_string(); MAX_TOKEN_PROPERTIES + 1],
            }),
            expected: INVALID_PARAMETER_VALUE_EXCEPTION,
        },
        RefusalCase {
            case: "ListTokens one below the smallest page it pages in",
            operation: "ListTokens",
            body: json!({"MaxResults": MIN_MAX_RESULTS - 1}),
            expected: VALIDATION_EXCEPTION,
        },
        RefusalCase {
            case: "ListTokens one above the largest page it pages in",
            operation: "ListTokens",
            body: json!({"MaxResults": MAX_MAX_RESULTS + 1}),
            expected: VALIDATION_EXCEPTION,
        },
        // Still a stub, so its handler answers 501: the refusal is found before that
        // handler runs, which is what makes the code the MODEL's rather than the
        // handler's.
        RefusalCase {
            case: "CreateLicenseVersion, still a stub, without its required members",
            operation: "CreateLicenseVersion",
            body: json!({}),
            expected: VALIDATION_EXCEPTION,
        },
        // The contrast rows: these operations declare `InvalidParameterValueException`
        // and no `ValidationException`, so the same two kinds of refusal are restated as
        // a parameter value this service will not accept.
        RefusalCase {
            case: "GetLicenseConfiguration without LicenseConfigurationArn",
            operation: "GetLicenseConfiguration",
            body: json!({}),
            expected: INVALID_PARAMETER_VALUE_EXCEPTION,
        },
        RefusalCase {
            case: "ListLicenseVersions without LicenseArn",
            operation: "ListLicenseVersions",
            body: json!({}),
            expected: INVALID_PARAMETER_VALUE_EXCEPTION,
        },
        RefusalCase {
            case: "ListLicenseVersions one above the largest page it pages in",
            operation: "ListLicenseVersions",
            body: json!({"LicenseArn": license_arn(), "MaxResults": MAX_MAX_RESULTS + 1}),
            expected: INVALID_PARAMETER_VALUE_EXCEPTION,
        },
    ]
}

#[tokio::test]
async fn a_refusal_is_answered_under_a_code_the_operation_models() {
    let router = emulator();
    for RefusalCase {
        case,
        operation,
        body,
        expected,
    } in refusal_cases()
    {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {operation}, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            expected,
            "case {case:?}: expected {expected} from {operation}, got {response}"
        );
    }
}

#[tokio::test]
async fn a_page_size_on_its_published_bound_is_served() {
    let router = emulator();
    // A stored token to page over, so the bound is served against real state rather than
    // against an empty store: the id a create minted is what each page must report.
    let license = stored_license(&router).await;
    let minted = stored_token(&router, &license).await;

    // The bounds themselves are INSIDE the published range, so neither layer may refuse
    // them: the rows above are one step past each of these.
    for max_results in [MIN_MAX_RESULTS, MAX_MAX_RESULTS] {
        let case = format!("ListTokens with MaxResults {max_results}");
        let (status, response) =
            call(&router, "ListTokens", &json!({"MaxResults": max_results})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a 200, got {status} {response}"
        );
        let reported: Vec<&str> = response["Tokens"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list of tokens, got {response}"))
            .iter()
            .filter_map(|token| token["TokenId"].as_str())
            .collect();
        assert_eq!(
            reported,
            vec![minted.as_str()],
            "case {case:?}: expected the stored token {minted}, got {response}"
        );
        assert_eq!(
            response.get("NextToken"),
            None,
            "case {case:?}: one token fits either page, so no continuation is owed, got \
             {response}"
        );
    }
}

/// Create one license and return the ARN the service minted, so a token can be made for a
/// license this store HOLDS.
async fn stored_license(router: &::smithy_server_runtime::MultiServiceRouter) -> String {
    let body = json!({
        "LicenseName": "scope-suite-license",
        "ProductName": "Refusal Scope Suite",
        "ProductSKU": "sku-scope-suite",
        "Issuer": {"Name": "Scope Suite Issuer"},
        "HomeRegion": SIGNING_REGION,
        "Validity": {"Begin": "2026-01-01T00:00:00Z"},
        "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "10"}],
        "Beneficiary": format!("arn:aws:iam::{ACCOUNT_ID}:root"),
        "ConsumptionConfiguration": {"ProvisionalConfiguration": {"MaxTimeToLiveInMinutes": 60}},
        "ClientToken": "scope-suite-license",
    });
    let (status, response) = call(router, "CreateLicense", &body).await;
    assert_eq!(
        status, 200,
        "the suite's own license must be created, got {status} {response}"
    );
    response["LicenseArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateLicense reports the ARN it minted, got {response}"))
        .to_string()
}

/// Create one token for `license` and return the id the service minted.
async fn stored_token(
    router: &::smithy_server_runtime::MultiServiceRouter,
    license: &str,
) -> String {
    let body = json!({"LicenseArn": license, "ClientToken": "scope-suite-token"});
    let (status, response) = call(router, "CreateToken", &body).await;
    assert_eq!(
        status, 200,
        "the suite's own token must be created, got {status} {response}"
    );
    response["TokenId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateToken reports the id it minted, got {response}"))
        .to_string()
}
