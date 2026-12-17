// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request member whose submitted COLLECTION breaks the
//! `@length` the model publishes for it, driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same `MultiServiceRouter`
//! the production emulator mounts.
//!
//! The rule under test: such a request is refused with HTTP 400 under the code this
//! service reports a caller-supplied value outside a published bound with
//! (`InvalidParameterValueException`), carrying the validating layer's own constraint
//! report over that member — the collection the REQUEST carried, rendered as its
//! elements in order inside brackets and joined by comma-space, and the bound it had to
//! stay within — never a summary of how many elements it held.
//!
//! The rows span the bounded collection shapes this model declares at a request member,
//! each at the operations that carry one, so the rule is tested over the class rather
//! than over one request: `MaxSize3StringList` (`@length` 0..3, carried by
//! `CreateToken.TokenProperties` and `GetAccessToken.TokenProperties`, whose operations
//! declare NO `InvalidParameterValueException`), `PrincipalArnList` (`@length` 1..1,
//! `CreateGrant.Principals`) and `AllowedOperationList` (`@length` 1..8, carried by
//! `CreateGrant` and `CreateGrantVersion`) — each one step past the bound it breaks and,
//! where the bound admits it, further past it still, plus the one shape whose minimum a
//! request can break at all.

use ::serde_json::{json, Value};

use crate::state::test_support::{call, emulator, error_code, ACCOUNT_ID, SIGNING_REGION};

/// The code this service reports a caller-supplied parameter value outside a published
/// bound under.
const INVALID_PARAMETER_VALUE_EXCEPTION: &str = "InvalidParameterValueException";

/// The most entries `TokenProperties` may carry: the `@length` maximum of the
/// `MaxSize3StringList` it targets
/// (`smithy_query(query="shape",shape="MaxSize3StringList")`).
const MAX_TOKEN_PROPERTIES: usize = 3;

/// The most entries `Principals` may carry: the `@length` maximum of the
/// `PrincipalArnList` it targets
/// (`smithy_query(query="shape",shape="PrincipalArnList")`).
const MAX_PRINCIPALS: usize = 1;

/// The fewest and the most entries `AllowedOperations` may carry: the `@length` of the
/// `AllowedOperationList` it targets
/// (`smithy_query(query="shape",shape="AllowedOperationList")`).
const MIN_ALLOWED_OPERATIONS: usize = 1;

/// See [`MIN_ALLOWED_OPERATIONS`].
const MAX_ALLOWED_OPERATIONS: usize = 8;

/// Every value `AllowedOperation` admits, in the order the model declares them
/// (`smithy_query(query="shape",shape="AllowedOperation")`): the catalog holds exactly
/// as many values as the list admits entries, so a list one entry too long repeats one.
const ALLOWED_OPERATIONS: [&str; MAX_ALLOWED_OPERATIONS] = [
    "CreateGrant",
    "CheckoutLicense",
    "CheckoutBorrowLicense",
    "CheckInLicense",
    "ExtendConsumptionLicense",
    "ListPurchasedLicenses",
    "CreateToken",
    "ListReceivedLicenses",
];

/// An ARN of this emulator's own shape for the license `id`, for a request refused
/// before any handler could resolve it.
fn license_arn(id: &str) -> String {
    format!("arn:aws:license-manager:{SIGNING_REGION}:{ACCOUNT_ID}:license:{id}")
}

/// The `Message` member of a refusal body, as the modelled error shapes of this service
/// carry it.
fn refusal_message(case: &str, body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Message member in {body}"))
        .to_string()
}

/// One row: the operation, the member whose collection is refused, the elements the
/// request carries at it, the requirement they broke, and the body that carries them.
struct QuotedCase {
    case: String,
    operation: &'static str,
    /// The member as the validating walk spells it on the wire (lowerCamel).
    member: &'static str,
    /// The requirement clause the collection failed, as the framework's own walk words
    /// one for a `@length` bound.
    requirement: String,
    elements: Vec<String>,
    body: Value,
}

/// `count` token properties, each its own text, so a quoted list names which entry sat
/// where rather than repeating one string.
fn token_properties(count: usize) -> Vec<String> {
    (1..=count).map(|at| format!("property-{at}")).collect()
}

/// `count` principal ARNs, each its own account principal.
fn principals(count: usize) -> Vec<String> {
    (1..=count)
        .map(|at| format!("arn:aws:iam::{at:012}:root"))
        .collect()
}

/// `count` allowed operations, taken from the modelled catalog in order and wrapping
/// round it once the catalog is exhausted.
fn allowed_operations(count: usize) -> Vec<String> {
    (0..count)
        .map(|at| ALLOWED_OPERATIONS[at % ALLOWED_OPERATIONS.len()].to_string())
        .collect()
}

/// The requirement clause a collection longer than `maximum` broke.
fn at_most(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// The requirement clause a collection shorter than `minimum` broke.
fn at_least(minimum: usize) -> String {
    format!("Member must have length greater than or equal to {minimum}")
}

/// A `CreateGrant` body carrying `principals` and `operations`, every other member
/// well-formed so a collection is the only thing refused.
fn grant_body(token: &str, license: &str, principals: &[String], operations: &[String]) -> Value {
    json!({
        "ClientToken": token,
        "GrantName": "quoted-collection-grant",
        "LicenseArn": license,
        "HomeRegion": SIGNING_REGION,
        "Principals": principals,
        "AllowedOperations": operations,
    })
}

/// A `CreateGrantVersion` body carrying `operations`, with the two members its model
/// requires.
fn grant_version_body(token: &str, operations: &[String]) -> Value {
    json!({
        "ClientToken": token,
        "GrantArn": format!(
            "arn:aws:license-manager::{ACCOUNT_ID}:grant:g-{}",
            "0".repeat(32)
        ),
        "AllowedOperations": operations,
    })
}

/// Every row of the table, built once so the case names stay beside the bodies.
fn quoted_cases() -> Vec<QuotedCase> {
    let license = license_arn(&format!("l-{}", "0".repeat(32)));
    let mut cases: Vec<QuotedCase> = Vec::new();

    // `MaxSize3StringList`, one entry past its maximum and well past it. Neither
    // operation's model declares `InvalidParameterValueException`.
    for count in [MAX_TOKEN_PROPERTIES + 1, MAX_TOKEN_PROPERTIES + 5] {
        let elements = token_properties(count);
        cases.push(QuotedCase {
            case: format!("CreateToken with {count} token properties"),
            operation: "CreateToken",
            member: "tokenProperties",
            requirement: at_most(MAX_TOKEN_PROPERTIES),
            elements: elements.clone(),
            body: json!({
                "LicenseArn": license,
                "ClientToken": format!("quoted-create-token-{count}"),
                "ExpirationInDays": 1,
                "TokenProperties": elements,
            }),
        });
        let elements = token_properties(count);
        cases.push(QuotedCase {
            case: format!("GetAccessToken with {count} token properties"),
            operation: "GetAccessToken",
            member: "tokenProperties",
            requirement: at_most(MAX_TOKEN_PROPERTIES),
            elements: elements.clone(),
            body: json!({"Token": "a.refresh.token", "TokenProperties": elements}),
        });
    }

    // `PrincipalArnList`, whose maximum is one, so one entry past it is two.
    for count in [MAX_PRINCIPALS + 1, MAX_PRINCIPALS + 2] {
        let elements = principals(count);
        cases.push(QuotedCase {
            case: format!("CreateGrant with {count} principals"),
            operation: "CreateGrant",
            member: "principals",
            requirement: at_most(MAX_PRINCIPALS),
            elements: elements.clone(),
            body: grant_body(
                &format!("quoted-create-grant-{count}"),
                &license,
                &elements,
                &allowed_operations(MIN_ALLOWED_OPERATIONS),
            ),
        });
    }

    // `AllowedOperationList`, past its maximum on both operations that carry it, and —
    // the one bound of this model a request can break from below — one entry short of
    // its minimum, where the collection quoted is the empty one.
    for count in [MAX_ALLOWED_OPERATIONS + 1, MIN_ALLOWED_OPERATIONS - 1] {
        let requirement = if count > MAX_ALLOWED_OPERATIONS {
            at_most(MAX_ALLOWED_OPERATIONS)
        } else {
            at_least(MIN_ALLOWED_OPERATIONS)
        };
        let elements = allowed_operations(count);
        cases.push(QuotedCase {
            case: format!("CreateGrant with {count} allowed operations"),
            operation: "CreateGrant",
            member: "allowedOperations",
            requirement: requirement.clone(),
            elements: elements.clone(),
            body: grant_body(
                &format!("quoted-grant-operations-{count}"),
                &license,
                &principals(MAX_PRINCIPALS),
                &elements,
            ),
        });
        cases.push(QuotedCase {
            case: format!("CreateGrantVersion with {count} allowed operations"),
            operation: "CreateGrantVersion",
            member: "allowedOperations",
            requirement,
            elements: elements.clone(),
            body: grant_version_body(
                &format!("quoted-grant-version-operations-{count}"),
                &elements,
            ),
        });
    }
    cases
}

#[tokio::test]
async fn a_collection_outside_its_published_length_is_refused_quoting_what_was_submitted() {
    let router = emulator();
    for QuotedCase {
        case,
        operation,
        member,
        requirement,
        elements,
        body,
    } in quoted_cases()
    {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {operation}, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            INVALID_PARAMETER_VALUE_EXCEPTION,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE_EXCEPTION}, got {response}"
        );
        let quoted = format!("[{}]", elements.join(", "));
        assert_eq!(
            refusal_message(&case, &response),
            format!(
                "1 validation error detected: Value '{quoted}' at '{member}' failed to \
                 satisfy constraint: {requirement}"
            ),
            "case {case:?}: unexpected refusal sentence in {response}"
        );
    }
}

#[tokio::test]
async fn a_collection_inside_its_published_length_reaches_the_handler() {
    let router = emulator();
    // Every count the bound admits is INSIDE the published length, so no layer may
    // refuse one for its size: the rows above are a step outside each of these, and a
    // request at any of them is served by the operation — here, refused for naming a
    // license this store does not hold rather than for the collection it carried.
    let license = license_arn(&format!("l-{}", "1".repeat(32)));
    for count in 0..=MAX_TOKEN_PROPERTIES {
        let case = format!("CreateToken with {count} token properties");
        let body = json!({
            "LicenseArn": license,
            "ClientToken": format!("bounded-create-token-{count}"),
            "TokenProperties": token_properties(count),
        });
        let (status, response) = call(&router, "CreateToken", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the handler's own 400, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: a collection inside its published length reaches the \
             handler, which answers for the license it names, got {response}"
        );
        // The handler's OWN sentence, not a pre-handler refusal of the collection:
        // it names the license the request asked to mint a token for.
        assert_eq!(
            refusal_message(&case, &response),
            format!("Invalid license arn: {license}."),
            "case {case:?}: expected the handler's license refusal, got {response}"
        );
    }
}

#[tokio::test]
async fn a_token_minted_at_the_published_maximum_reports_the_properties_it_was_sent() {
    // The accepted side of the same bound: a create at the published maximum is served,
    // and what it stored is what a read of the token reports back.
    let router = emulator();
    let license = stored_license(&router).await;
    let properties = token_properties(MAX_TOKEN_PROPERTIES);
    let body = json!({
        "LicenseArn": license,
        "ClientToken": "quoted-collection-accepted",
        "TokenProperties": properties,
    });
    let (status, response) = call(&router, "CreateToken", &body).await;
    assert_eq!(
        status, 200,
        "a create at the published maximum is served, got {status} {response}"
    );
    let minted = response["TokenId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateToken reports the id it minted, got {response}"))
        .to_string();

    let (status, listed) = call(&router, "ListTokens", &json!({"TokenIds": [minted]})).await;
    assert_eq!(
        status, 200,
        "the minted token is listed, got {status} {listed}"
    );
    let reported: Vec<&str> = listed["Tokens"][0]["TokenProperties"]
        .as_array()
        .unwrap_or_else(|| panic!("the listed token reports its properties, got {listed}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        reported, properties,
        "the token reports the properties the accepted create carried, got {listed}"
    );
}

/// Create one license and return the ARN the service minted, so a token can be made for
/// a license this store HOLDS.
async fn stored_license(router: &::smithy_server_runtime::MultiServiceRouter) -> String {
    let body = json!({
        "LicenseName": "quoted-collection-license",
        "ProductName": "Quoted Collection Suite",
        "ProductSKU": "sku-quoted-collection",
        "Issuer": {"Name": "Quoted Collection Issuer"},
        "HomeRegion": SIGNING_REGION,
        "Validity": {"Begin": "2026-01-01T00:00:00Z"},
        "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "10"}],
        "Beneficiary": format!("arn:aws:iam::{ACCOUNT_ID}:root"),
        "ConsumptionConfiguration": {"ProvisionalConfiguration": {"MaxTimeToLiveInMinutes": 60}},
        "ClientToken": "quoted-collection-license",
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
