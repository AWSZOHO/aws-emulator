// SPDX-License-Identifier: CC0-1.0

//! A parameter a request names the resource it acts on by, arriving BLANK, over the
//! wire: awsJson1_1 requests (`POST /`, `X-Amz-Target: AWSLicenseManager.<Operation>`)
//! driven through the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: a `@required` member the model targets an unconstrained
//! string, and that the handler resolves a resource by, carries no name at all when
//! its value is blank — so the request is refused BEFORE the store is asked anything,
//! in the modelled `ValidationException` (HTTP 400), stating `Required request
//! parameter is blank: ` and the member's name as the model declares it. A value that
//! is present but names nothing keeps the refusal that lookup states, because there
//! the store WAS asked and answered.
//!
//! The rows span what the rule generalises over: which operation and member carries
//! the name (a consumption token read by two operations, a token id, and each half of
//! the pair a checkout names its license by), and the form the blankness takes (an
//! empty value, one space, a tab, and a run of mixed whitespace).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const SIGNING_REGION: &str = "us-east-1";

/// The message AWS words the `ResourceNotFoundException` of a consumption token that
/// names no checkout with.
const INVALID_CONSUMPTION_TOKEN: &str = "Invalid value of consumptionToken.";

/// One emulator: a single shared engine behind the router, exactly as `core/router`
/// assembles it.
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
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation}: response body is not JSON ({error}): {}",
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

/// The message a refusal body carries, under either casing the protocols use.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// One parameter a request names its resource by: the operation it arrives at, the
/// member's name as the MODEL declares it, and a request body carrying `value` at it
/// (every other member of that request left as an acceptable value).
struct NamingParameter {
    operation: &'static str,
    member: &'static str,
    body: fn(&str) -> Value,
}

/// The parameters this rule covers: the `@required` members the model targets an
/// unconstrained string with, that the handlers resolve a resource by
/// (`smithy_query(query="operation",operation="CheckInLicense,ExtendLicenseConsumption,DeleteToken,CheckoutLicense")`).
/// The ARN-bearing parameters of this service are not among them: the model's own
/// `Arn` pattern admits no blank value, so one is refused before any handler runs.
fn naming_parameters() -> Vec<NamingParameter> {
    vec![
        NamingParameter {
            operation: "ExtendLicenseConsumption",
            member: "LicenseConsumptionToken",
            body: |value| json!({"LicenseConsumptionToken": value, "DryRun": false}),
        },
        NamingParameter {
            operation: "CheckInLicense",
            member: "LicenseConsumptionToken",
            body: |value| json!({"LicenseConsumptionToken": value}),
        },
        NamingParameter {
            operation: "DeleteToken",
            member: "TokenId",
            body: |value| json!({"TokenId": value}),
        },
        NamingParameter {
            operation: "CheckoutLicense",
            member: "ProductSKU",
            body: |value| {
                json!({
                    "ProductSKU": value,
                    "CheckoutType": "PROVISIONAL",
                    "KeyFingerprint": "aws:000000000000:issuer:issuer-fingerprint",
                    "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "1"}],
                    "ClientToken": "blank-product-sku",
                })
            },
        },
        NamingParameter {
            operation: "CheckoutLicense",
            member: "KeyFingerprint",
            body: |value| {
                json!({
                    "ProductSKU": "sku-blank-fingerprint",
                    "CheckoutType": "PROVISIONAL",
                    "KeyFingerprint": value,
                    "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "1"}],
                    "ClientToken": "blank-key-fingerprint",
                })
            },
        },
    ]
}

/// Every form a blank value takes, named for the case: nothing at all, and whitespace
/// that names nothing either.
const BLANK_FORMS: &[(&str, &str)] = &[
    ("an empty value", ""),
    ("one space", " "),
    ("a tab", "\t"),
    ("a run of mixed whitespace", " \t \n "),
];

#[tokio::test]
async fn a_blank_resource_parameter_is_refused_before_any_lookup() {
    let router = emulator();

    for parameter in naming_parameters() {
        for (form, value) in BLANK_FORMS {
            let case = format!(
                "{} at {}.{}",
                form, parameter.operation, parameter.member
            );
            let (status, response) =
                call(&router, parameter.operation, &(parameter.body)(value)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected a 400, got {status} {response}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {response}"
            );
            assert_eq!(
                error_message(&response),
                format!(
                    "Required request parameter is blank: {}.",
                    parameter.member
                ),
                "case {case:?}: unexpected refusal sentence in {response}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_that_is_not_blank_still_reaches_the_lookup_that_refuses_it() {
    // The contrast that makes the rule more than a blanket refusal: a value that is
    // present names something to look up, so the store is asked and the refusal is
    // the one that lookup states — a different class and a different sentence.
    let router = emulator();

    for (case, operation, body, code, message) in [
        (
            "a consumption token no checkout minted",
            "ExtendLicenseConsumption",
            json!({"LicenseConsumptionToken": "lct-nothing", "DryRun": false}),
            "ResourceNotFoundException",
            INVALID_CONSUMPTION_TOKEN.to_string(),
        ),
        (
            "a consumption token no checkout minted, on the check-in path",
            "CheckInLicense",
            json!({"LicenseConsumptionToken": "lct-nothing"}),
            "ResourceNotFoundException",
            INVALID_CONSUMPTION_TOKEN.to_string(),
        ),
        (
            "a token id this service never issued",
            "DeleteToken",
            json!({"TokenId": "tok-nothing"}),
            "InvalidParameterValueException",
            "Invalid Token ID tok-nothing.".to_string(),
        ),
        (
            "a product SKU no license carries",
            "CheckoutLicense",
            json!({
                "ProductSKU": "sku-nothing",
                "CheckoutType": "PROVISIONAL",
                "KeyFingerprint": "aws:000000000000:issuer:issuer-fingerprint",
                "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "1"}],
                "ClientToken": "present-product-sku",
            }),
            "ResourceNotFoundException",
            "Invalid value of productSKU.".to_string(),
        ),
    ] {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            code,
            "case {case:?}: expected {code}, got {response}"
        );
        assert_eq!(
            error_message(&response),
            message,
            "case {case:?}: unexpected refusal sentence in {response}"
        );
    }
}

#[tokio::test]
async fn a_blank_value_at_a_member_that_names_no_resource_is_not_refused_by_this_rule() {
    // `Beneficiary` scopes a check-in to a principal rather than naming the checkout,
    // so a blank one is not the parameter the rule is about: the request still
    // reaches the lookup, which answers about the token it carried.
    let router = emulator();
    let case = "a blank Beneficiary beside a token no checkout minted";
    let (status, response) = call(
        &router,
        "CheckInLicense",
        &json!({"LicenseConsumptionToken": "lct-nothing", "Beneficiary": ""}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a 400, got {status} {response}"
    );
    assert_eq!(
        error_code(&response),
        "ResourceNotFoundException",
        "case {case:?}: expected the lookup's own refusal, got {response}"
    );
    assert_eq!(
        error_message(&response),
        INVALID_CONSUMPTION_TOKEN,
        "case {case:?}: unexpected refusal sentence in {response}"
    );
}
