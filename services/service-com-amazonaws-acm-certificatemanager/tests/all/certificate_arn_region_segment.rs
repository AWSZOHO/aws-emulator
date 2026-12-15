// SPDX-License-Identifier: CC0-1.0

//! How ACM classifies a certificate ARN whose REGION segment names no Region, over the
//! wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: a certificate is a regional resource, so an ACM certificate ARN addresses a
//! certificate only when its Region segment is spelled the way a Region name is; an ARN
//! whose Region segment is empty or spelled some other way addresses no certificate in
//! any Region and is refused at ARN validation — before any lookup — with the ARN-validity
//! code the operation models (`InvalidArnException`, or `ValidationException` on an
//! operation whose error set omits it) and the sentence this service builds from the ARN
//! the request named, never with the not-found sentence a resolvable ARN with no record
//! behind it draws.
//!
//! The tables span the classes the rule generalises over rather than the one request a
//! trace recorded: every implemented operation that resolves a certificate ARN, every way
//! a Region segment the member's `@pattern` admits can fail to be a Region name (absent,
//! too few groups, no trailing number, an empty group, upper case, an availability zone),
//! and — on the other side of the gate — Region names of each published shape, where the
//! same ARNs reach the lookup and are reported as not found.
//!
//! The wire harness is shared with [`crate::certificate_lifecycle`], so every call goes
//! through `MultiServiceRouter::dispatch`.

use serde_json::{json, Value};

use crate::certificate_import::{generate, import_body, Blueprint};
use crate::certificate_lifecycle::{
    call, error_code, error_message, request_certificate, router, ACCOUNT,
};

/// One operation that resolves a certificate ARN: its name, the members it requires
/// beside `CertificateArn`, and the code it answers an ARN-validity failure with.
type OperationCase = (&'static str, Value, &'static str);

/// Every implemented operation that resolves `CertificateArn` and the ARN-validity code
/// its own error set gives that refusal
/// (`smithy_query(query="operation", operation="AddTagsToCertificate,DeleteCertificate,DescribeCertificate,ExportCertificate,GetCertificate,ListCertificateDomainValidations,ListTagsForCertificate,RemoveTagsFromCertificate,RenewCertificate,ResendValidationEmail,RevokeCertificate,UpdateCertificateOptions")`):
/// `InvalidArnException` where the operation models it, and `ValidationException` on
/// `ListCertificateDomainValidations`, whose error set omits that shape.
fn operation_cases() -> Vec<OperationCase> {
    vec![
        (
            "AddTagsToCertificate",
            // `Tags` is required and `TagList` has a minimum length of 1, so the request
            // has to carry one pair to reach the ARN check at all.
            json!({ "Tags": [{ "Key": "env", "Value": "test" }] }),
            "InvalidArnException",
        ),
        ("DeleteCertificate", json!({}), "InvalidArnException"),
        ("DescribeCertificate", json!({}), "InvalidArnException"),
        (
            "ExportCertificate",
            // `Passphrase` is required and `@length 4..128`, carried as the base64 a blob
            // member takes on the wire.
            json!({ "Passphrase": aws_smithy_types::base64::encode(b"export-secret") }),
            "InvalidArnException",
        ),
        ("GetCertificate", json!({}), "InvalidArnException"),
        (
            "ListCertificateDomainValidations",
            json!({}),
            "ValidationException",
        ),
        ("ListTagsForCertificate", json!({}), "InvalidArnException"),
        (
            "RemoveTagsFromCertificate",
            json!({ "Tags": [{ "Key": "env" }] }),
            "InvalidArnException",
        ),
        ("RenewCertificate", json!({}), "InvalidArnException"),
        (
            "ResendValidationEmail",
            // `Domain` and `ValidationDomain` are both required and have to satisfy the
            // superdomain rule the handler checks; a domain validated through itself
            // does, so the ARN is what this row reaches.
            json!({ "Domain": "region.example.com", "ValidationDomain": "region.example.com" }),
            "InvalidArnException",
        ),
        (
            "RevokeCertificate",
            json!({ "RevocationReason": "UNSPECIFIED" }),
            "InvalidArnException",
        ),
        (
            "UpdateCertificateOptions",
            // `Options` is required and declares no required member of its own, so an
            // empty structure is the smallest body that reaches the ARN check.
            json!({ "Options": {} }),
            "InvalidArnException",
        ),
    ]
}

/// Region segments the `CertificateArn` member's `@pattern`
/// (`^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$`, which admits
/// ANY text in the Region position including none) lets through that are not spelled the
/// way a Region name is — groups of lower-case letters separated by hyphens and ending in
/// a group of digits, as `arn:aws:acm:region:123456789012:certificate/12345678-1234-1234-1234-123456789012`
/// is documented for the member
/// (`smithy_query(query="doc", shape="com.amazonaws.acm#AddTagsToCertificateRequest", member="CertificateArn")`).
///
/// One row per way the spelling can fail, so no row carries two faults at once.
const NOT_REGION_NAMES: &[(&str, &str)] = &[
    ("an empty Region segment", ""),
    ("a single group", "region"),
    ("two groups only", "nowhere-9"),
    ("no trailing number", "us-east"),
    ("an empty group", "us--east-1"),
    ("a trailing hyphen", "us-east-"),
    ("digits where the words go", "1-2-3"),
    ("upper case", "US-EAST-1"),
    ("an availability zone", "us-east-1a"),
];

/// Region segments that ARE spelled the way a Region name is. The first seven are
/// published Region names of each shape AWS gives them — the two-letter geography every
/// commercial Region carries, a Region of a government partition, one of an isolated
/// partition, and one of the sovereign-cloud partition, whose geography is four letters —
/// and the last varies the only part the spelling leaves open-ended, the width of the
/// trailing number.
const REGION_NAMES: &[&str] = &[
    "us-east-1",
    "eu-central-1",
    "ap-southeast-4",
    "us-gov-west-1",
    "us-iso-east-1",
    "eusc-de-east-1",
    "me-central-1",
    "ap-northeast-10",
];

/// The certificate id the Region rows carry: a UUID of the form this service mints, so
/// the Region segment is the only thing a row varies.
const CERTIFICATE_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The sentence the rule requires of an ARN-validity refusal of `arn`.
fn expected_invalid_arn_message(arn: &str) -> String {
    format!("{arn} is not a valid ARN")
}

/// The sentence a resolvable ARN with no record behind it draws instead.
fn expected_not_found_message(arn: &str) -> String {
    format!("Could not find certificate {arn}.")
}

/// One request body for `operation` naming `arn`, carrying whatever other members that
/// operation requires.
fn request_body(operation_case: &OperationCase, arn: &str) -> Value {
    let (_, members, _) = operation_case;
    let mut body = json!({ "CertificateArn": arn });
    for (member, value) in members.as_object().expect("the members are an object") {
        body[member] = value.clone();
    }
    body
}

/// RULE: a certificate ARN whose Region segment names no Region is refused at ARN
/// validation, with the ARN-validity code the operation models and the
/// `<requested-arn> is not a valid ARN` sentence — never with the not-found sentence.
#[tokio::test]
async fn an_arn_whose_region_names_no_region_is_refused_before_the_lookup() {
    let router = router();

    // A live certificate, so the table proves the refusal comes from the ARN and not
    // from the operations always failing.
    let live = request_certificate(
        &router,
        &json!({ "DomainName": "region-gate.example.com", "ValidationMethod": "DNS" }),
    )
    .await;

    for (what, region) in NOT_REGION_NAMES {
        // Two ids per Region row, so the verdict cannot be read off the id instead: the
        // UUID form this service mints, and a long id of the kind a fuzzing client
        // submits (well inside the member's 20..2048 length).
        let ids = [CERTIFICATE_ID.to_string(), "a".repeat(900)];
        for id in &ids {
            let arn = format!("arn:aws:acm:{region}:{ACCOUNT}:certificate/{id}");
            for operation_case in operation_cases() {
                let (operation, _, expected_code) = &operation_case;
                let case = format!("{what} on {operation}");
                let (status, response) =
                    call(&router, operation, &request_body(&operation_case, &arn)).await;
                assert_eq!(
                    (status, error_code(&response).as_str()),
                    (400, *expected_code),
                    "case {case}: expected 400 {expected_code} for {arn}, got {status} {response}"
                );
                let message = error_message(&response);
                assert_eq!(
                    message,
                    expected_invalid_arn_message(&arn),
                    "case {case}: expected message {:?}, got {message:?}",
                    expected_invalid_arn_message(&arn)
                );
                assert!(
                    !message.starts_with("Could not find certificate"),
                    "case {case}: an ARN naming no Region must not report the not-found \
                     sentence, got {message:?}"
                );
            }
        }
    }

    // The refusals left the store alone: the live certificate still answers its own ARN.
    let (status, response) = call(
        &router,
        "DescribeCertificate",
        &json!({ "CertificateArn": &live }),
    )
    .await;
    assert_eq!(
        (status, response["Certificate"]["CertificateArn"].as_str()),
        (200, Some(live.as_str())),
        "case the live certificate: expected the stored record, got {status} {response}"
    );
}

/// RULE (the other side of the gate): a certificate ARN whose Region segment IS a Region
/// name reaches the lookup, wherever that Region is, and a missing record is reported as
/// not found rather than as an invalid ARN.
#[tokio::test]
async fn an_arn_in_a_named_region_reaches_the_certificate_lookup() {
    let router = router();

    for region in REGION_NAMES {
        let arn = format!("arn:aws:acm:{region}:{ACCOUNT}:certificate/{CERTIFICATE_ID}");
        for operation_case in operation_cases() {
            let (operation, _, _) = &operation_case;
            let case = format!("{region} on {operation}");
            let (status, response) =
                call(&router, operation, &request_body(&operation_case, &arn)).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case}: expected 400 ResourceNotFoundException for {arn}, got {status} \
                 {response}"
            );
            let message = error_message(&response);
            assert_eq!(
                message,
                expected_not_found_message(&arn),
                "case {case}: expected message {:?}, got {message:?}",
                expected_not_found_message(&arn)
            );
        }
    }
}

/// RULE: the same gate guards the certificate ARN a REIMPORT names
/// (`ImportCertificateRequest$CertificateArn`, "an imported certificate to replace"), so
/// a target ARN naming no Region is refused ahead of the store there too, and one in a
/// named Region reaches the lookup.
#[tokio::test]
async fn a_reimport_target_follows_the_same_gate() {
    let router = router();
    let generated = generate(&Blueprint {
        common_name: Some("reimport-region.example.com"),
        ..Blueprint::default()
    });

    for (what, region) in NOT_REGION_NAMES {
        let arn = format!("arn:aws:acm:{region}:{ACCOUNT}:certificate/{CERTIFICATE_ID}");
        let mut body = import_body(&generated);
        body["CertificateArn"] = json!(arn);
        let (status, response) = call(&router, "ImportCertificate", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidArnException"),
            "case {what}: expected 400 InvalidArnException for {arn}, got {status} {response}"
        );
        let message = error_message(&response);
        assert_eq!(
            message,
            expected_invalid_arn_message(&arn),
            "case {what}: expected message {:?}, got {message:?}",
            expected_invalid_arn_message(&arn)
        );
    }

    for region in REGION_NAMES {
        let arn = format!("arn:aws:acm:{region}:{ACCOUNT}:certificate/{CERTIFICATE_ID}");
        let mut body = import_body(&generated);
        body["CertificateArn"] = json!(arn);
        let (status, response) = call(&router, "ImportCertificate", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ResourceNotFoundException"),
            "case {region}: expected 400 ResourceNotFoundException for {arn}, got {status} \
             {response}"
        );
    }

    // The import path still serves a request that names no target at all, so the gate
    // above refuses only what it is about.
    let (status, response) = call(&router, "ImportCertificate", &import_body(&generated)).await;
    assert_eq!(
        status, 200,
        "case a fresh import: expected 200, got {status} {response}"
    );
    let imported = response["CertificateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case a fresh import: no CertificateArn in {response}"));
    let (status, response) = call(
        &router,
        "DescribeCertificate",
        &json!({ "CertificateArn": imported }),
    )
    .await;
    assert_eq!(
        (status, response["Certificate"]["CertificateArn"].as_str()),
        (200, Some(imported)),
        "case a fresh import: expected the stored record, got {status} {response}"
    );
}
