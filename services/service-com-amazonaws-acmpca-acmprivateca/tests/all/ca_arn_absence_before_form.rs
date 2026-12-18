// SPDX-License-Identifier: CC0-1.0

//! What an ARN has to carry to NAME a private CA of this service, and what it then means
//! for it to name one that is not here — driven over the wire.
//!
//! The rule under test: a value names a private CA of this service when its resource field
//! carries the `certificate-authority` type with an id of a private CA under it, and a path
//! under that id still names the authority — a certificate the CA issued, a report it
//! produced. So an ARN of that form is resolved against the CA store like any other, and one
//! no CA of this service answers to is the ABSENCE of the authority: HTTP 400
//! `ResourceNotFoundException` with the service's CA-not-found sentence. An ARN whose
//! resource field names no `certificate-authority` at all, or names the type with nothing
//! under it, addresses no private CA and is refused on the ARN itself (HTTP 400
//! `InvalidArnException`) — as is one whose fields are not written the way a private CA's
//! ARN writes them, which `crate::ca_arn_field_forms` tables.
//!
//! The rows differ along what the rule generalises over: which operation carries the ARN,
//! and what the resource field carries — an id nothing was minted with, an id of another
//! shape, one and two levels of sub-resource under the type, the type alone, and another
//! resource type of this service.
//!
//! The operations driven here are the two whose input carries a private CA's ARN AND
//! something of that CA to resolve after it (an audit report, a tag set), which is why
//! `crate::ca_arn_resolution_stages` — the same two stages over the operations that carry
//! the ARN alone — does not table them.
//!
//! The emulator harness is `private_ca_lifecycle`'s, shared rather than rebuilt here.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    AUDIT_REPORT_NOT_FOUND_MESSAGE, CA_NOT_FOUND_MESSAGE, INVALID_ARN_MESSAGE,
};

use crate::private_ca_lifecycle::{
    root_ca_request, string, wait_for_the_clock, Emulator, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// A value of the modelled `AuditReportId` (`@length 36..36`, pattern
/// `^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$`, from
/// `smithy_query(query="operation",operation="DescribeCertificateAuthorityAuditReport")`):
/// the rows that carry it are about the AUTHORITY, which is resolved before any report is.
const REPORT_ID: &str = "00000000-0000-4000-8000-000000000000";

/// The one tag key a write here carries.
const TAG_KEY: &str = "owner";

/// The request body `operation` takes for the certificate authority `arn` names.
fn request(operation: &str, arn: &str) -> Value {
    match operation {
        "DescribeCertificateAuthorityAuditReport" => {
            json!({"CertificateAuthorityArn": arn, "AuditReportId": REPORT_ID})
        }
        _ => json!({
            "CertificateAuthorityArn": arn,
            "Tags": [{"Key": TAG_KEY, "Value": "pki"}],
        }),
    }
}

/// The two operations this suite drives: one read of what a CA produced, one write of what
/// it holds, so the rule is asserted on both sides of the store.
const OPERATIONS: [&str; 2] = [
    "DescribeCertificateAuthorityAuditReport",
    "TagCertificateAuthority",
];

/// Create a CA and return its ARN, settled far enough that the clock owes it nothing.
async fn created_ca(emulator: &Emulator, common_name: &str) -> String {
    let created = emulator
        .ok(
            common_name,
            "CreateCertificateAuthority",
            &root_ca_request(common_name),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", common_name);
    wait_for_the_clock();
    arn
}

/// The tag keys the CA at `arn` currently holds.
async fn tag_keys(emulator: &Emulator, case: &str, arn: &str) -> Vec<String> {
    let listed = emulator
        .ok(case, "ListTags", &json!({"CertificateAuthorityArn": arn}))
        .await;
    listed
        .get("Tags")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no Tags member in {listed:?}"))
        .iter()
        .map(|tag| string(tag, "Key", case))
        .collect()
}

/// An ARN that names a private CA — a path under the type included — and that no CA of this
/// store answers to is the absence of the AUTHORITY, and nothing is written for it.
#[tokio::test]
async fn an_arn_naming_a_ca_this_store_does_not_hold_is_the_absent_authority() {
    let emulator = Emulator::new();
    // A CA exists, so every refusal below is about the ARN the request carried rather than
    // about an empty store.
    let neighbour = created_ca(&emulator, "arn-name-neighbour").await;

    // Every row matches the modelled `Arn` pattern
    // (`^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]*:[\w+=,.@-]+(/[\w+=,.@-]+)*$`, from
    // `smithy_query(query="shape",shape="Arn")`) and its `@length 5..200`, so the request
    // boundary hands each one to the handler, and each carries the
    // `certificate-authority` type with something under it.
    let rows: Vec<(&str, String)> = vec![
        (
            "an id no CA was minted with",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60"
            ),
        ),
        (
            "an id of another shape entirely",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/not-a-uuid"),
        ),
        (
            "a sub-resource path one level under the type",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/abcdef/extra"),
        ),
        (
            "a certificate of a CA, named where the CA belongs",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60/certificate/0123456789abcdef"
            ),
        ),
        (
            "a report of a CA, named where the CA belongs",
            format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60/audit-report"
            ),
        ),
        (
            "a path under the ARN of the CA that IS here",
            format!("{neighbour}/certificate/0123456789abcdef"),
        ),
        (
            "another account's CA",
            format!("arn:aws:acm-pca:{REGION}:111122223333:certificate-authority/abcdef"),
        ),
        (
            "another Region's CA",
            format!("arn:aws:acm-pca:us-gov-west-1:{ACCOUNT}:certificate-authority/abcdef"),
        ),
        (
            "another partition's CA",
            format!("arn:aws-cn:acm-pca:cn-north-1:{ACCOUNT}:certificate-authority/abcdef"),
        ),
    ];

    for (case, arn) in &rows {
        for operation in OPERATIONS {
            let case = format!("{operation}: {case}");
            let answered = emulator
                .refused(
                    &case,
                    operation,
                    &request(operation, arn),
                    "ResourceNotFoundException",
                )
                .await;
            let message = error_message(&answered, &case);
            assert_eq!(
                message, CA_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the service's CA not-found sentence, got {message:?}"
            );
        }
    }

    // None of those refusals wrote anything, and the authority that IS there resolves from
    // the same member: its tag set is written and read back, and the report the describe
    // asks for is reported as the absent one, which is the next stage down.
    let case = "the neighbour";
    let before = tag_keys(&emulator, case, &neighbour).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected the refused writes to leave the CA untagged, got {before:?}"
    );
    emulator
        .ok(
            case,
            "TagCertificateAuthority",
            &request("TagCertificateAuthority", &neighbour),
        )
        .await;
    let keys = tag_keys(&emulator, case, &neighbour).await;
    assert_eq!(
        keys,
        vec![TAG_KEY.to_string()],
        "case {case:?}: expected the tag written through the resolved authority to be read \
         back, got {keys:?}"
    );
    let answered = emulator
        .refused(
            case,
            "DescribeCertificateAuthorityAuditReport",
            &request("DescribeCertificateAuthorityAuditReport", &neighbour),
            "ResourceNotFoundException",
        )
        .await;
    let message = error_message(&answered, case);
    assert_eq!(
        message, AUDIT_REPORT_NOT_FOUND_MESSAGE,
        "case {case:?}: expected a resolved authority to report the REPORT as the absent \
         one, got {message:?}"
    );
}

/// An ARN whose resource field names no private CA at all addresses nothing this service
/// could look up, and is refused on the ARN itself.
#[tokio::test]
async fn an_arn_whose_resource_field_names_no_private_ca_is_refused_on_the_arn() {
    let emulator = Emulator::new();
    let _neighbour = created_ca(&emulator, "arn-form-neighbour").await;

    // The same pattern and length as the rows above; what differs is that no row carries
    // the `certificate-authority` type with anything under it.
    let rows: Vec<(&str, String)> = vec![
        (
            "the type with nothing under it",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority"),
        ),
        (
            "another resource type of this service",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate/0123456789abcdef"),
        ),
        (
            "a type the CA type is only a prefix of",
            format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority-replica/abcdef"),
        ),
    ];

    for (case, arn) in &rows {
        for operation in OPERATIONS {
            let case = format!("{operation}: {case}");
            let answered = emulator
                .refused(&case, operation, &request(operation, arn), "InvalidArnException")
                .await;
            let message = error_message(&answered, &case);
            assert_eq!(
                message, INVALID_ARN_MESSAGE,
                "case {case:?}: expected the service's ARN sentence, got {message:?}"
            );
        }
    }
}

/// An ARN outside the modelled `Arn` constraints never reaches either stage: the
/// request-validation boundary answers it.
#[tokio::test]
async fn an_arn_outside_the_modelled_constraints_is_refused_at_the_boundary() {
    let emulator = Emulator::new();

    // One row outside the pattern, one below the `@length 5..200` floor.
    for (case, arn) in [
        ("outside the ARN pattern", "not-an-acm-pca-arn"),
        ("below the ARN length floor", "arn:"),
    ] {
        for operation in OPERATIONS {
            let case = format!("{operation}: {case}");
            emulator
                .refused(
                    &case,
                    operation,
                    &request(operation, arn),
                    "ValidationException",
                )
                .await;
        }
    }
}
