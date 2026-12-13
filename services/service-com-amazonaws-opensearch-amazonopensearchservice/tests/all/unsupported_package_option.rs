// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OPTIONS a `CreatePackage` may name for the package type it
//! creates: a package type that does not have an option is not created with it, it is
//! refused.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`]
//! and the imported object's content from [`super::package_associations`]; this suite
//! adds no second copy of either, and leaves the shape of an ACCEPTED create to
//! [`super::package_registry`].
//!
//! The tests assert RULES over sets of inputs, not one recorded call:
//!
//! * a create that names an option the package type it names does not have is refused
//!   with the modelled `ValidationException`, worded as the service words an unsupported
//!   option — the member's name is the sentence's only variable part — and nothing is
//!   created: the name the refused create asked for is held by no package, so the
//!   identical create can still be made afterwards;
//! * the same rule decides every `PackageType` the model publishes: a type that HAS the
//!   option is created with it and reports it back;
//! * the create that drops the option imports the content and the package settles
//!   available, so the refusal is about the option and not about the request's other
//!   members.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::PACKAGE_TYPE_VALUES;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    PACKAGE_STATUS_AVAILABLE, PACKAGE_TYPE_TXT_DICTIONARY,
};

use super::control_plane_refusal_wording::message;
use super::domain_lifecycle::{error_code, poll_until, Answer, Emulator, PREFIX};
use super::package_associations::PACKAGE_CONTENT;

/// The sentence under test, spelled out here rather than read from the implementation:
/// the WORDING is the requirement, so an expectation that imported the constant the
/// handler states would pass whatever that constant said. The member's name is its only
/// variable part.
fn unsupported_option(option: &str) -> String {
    format!("Operation not allowed. Unsupported option [{option}] specified in the request.")
}

/// The member every row of this suite names: `CreatePackageRequest`'s encryption
/// container, spelled as the model spells it
/// (`smithy_query(query="operation",operation="CreatePackage")`).
const ENCRYPTION_OPTIONS: &str = "PackageEncryptionOptions";

/// A customer managed key, for the rows whose container names one — `KmsKeyId` is
/// `@length(min: 1, max: 500)` with pattern `.*`, so any identifier a caller holds a key
/// by satisfies it.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:123456789012:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// `CreatePackage`: `POST /2021-01-01/packages`, with the object the body names put in
/// place first — an import whose Amazon S3 location holds no object is refused for THAT
/// reason, which is not what these rows are about.
async fn create(emulator: &Emulator, body: Value) -> Answer {
    if let (Some(bucket), Some(key)) = (
        body["PackageSource"]["S3BucketName"].as_str(),
        body["PackageSource"]["S3Key"].as_str(),
    ) {
        emulator.given_object(bucket, key, PACKAGE_CONTENT);
    }
    emulator
        .call("POST", &format!("{PREFIX}/packages"), Some(body))
        .await
}

/// One create's request body: the required members, plus the encryption container when
/// the row carries one.
fn create_body(name: &str, package_type: &str, encryption: Option<&Value>) -> Value {
    let mut body = json!({
        "PackageName": name,
        "PackageType": package_type,
        "PackageSource": {
            "S3BucketName": "unsupported-option-bucket",
            "S3Key": format!("packages/{name}"),
        },
    });
    if let Some(encryption) = encryption {
        body[ENCRYPTION_OPTIONS] = encryption.clone();
    }
    body
}

/// The packages a name-filtered `DescribePackages` reports: `POST
/// /2021-01-01/packages/describe`.
async fn described(emulator: &Emulator, name: &str, case: &str) -> Vec<Value> {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "Filters": [{ "Name": "PackageName", "Value": [name] }] })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from DescribePackages, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a PackageDetailsList, got {:?}",
                answer.body
            )
        })
        .clone()
}

/// The `PackageDetails` of a successful create.
fn details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetails"].clone()
}

/// The encryption containers a row may carry: the required flag off and on, each on its
/// own and beside a key identifier — every shape of the modelled structure
/// (`smithy_query(query="shape",shape="PackageEncryptionOptions")`, whose members are
/// `EncryptionEnabled` (required) and `KmsKeyIdentifier`).
fn encryption_containers() -> Vec<(&'static str, Value)> {
    vec![
        (
            "encryption off",
            json!({ "EncryptionEnabled": false }),
        ),
        (
            "encryption on, with the service's own key",
            json!({ "EncryptionEnabled": true }),
        ),
        (
            "encryption on, under a customer managed key",
            json!({ "EncryptionEnabled": true, "KmsKeyIdentifier": KMS_KEY }),
        ),
        (
            "encryption off, with a key named all the same",
            json!({ "EncryptionEnabled": false, "KmsKeyIdentifier": KMS_KEY }),
        ),
    ]
}

/// RULE: a create that names an option the package type it names does not have is
/// refused with the modelled `ValidationException` and creates nothing; a type that HAS
/// the option is created with it and reports it back.
///
/// Asserted over every `PackageType` the model publishes (`PACKAGE_TYPE_VALUES`, this
/// service's own `smithy_query(query="shape",shape="PackageType")` catalog) crossed with
/// every shape the option's container takes.
#[tokio::test]
async fn an_option_the_package_type_does_not_have_is_refused_and_creates_nothing() {
    let emulator = Emulator::new();

    for package_type in PACKAGE_TYPE_VALUES {
        for (index, (shape, container)) in encryption_containers().iter().enumerate() {
            let name = format!(
                "opt-{}-{index}",
                package_type.to_ascii_lowercase().replace(['_', '.'], "-")
            );
            let case = format!("CreatePackage({package_type}, {shape})");
            let answer = create(&emulator, create_body(&name, package_type, Some(container))).await;

            // A dictionary package carries no encryption parameters of its own; every
            // other published type is a stored package artifact and does.
            if *package_type == PACKAGE_TYPE_TXT_DICTIONARY {
                assert_eq!(
                    (answer.status, error_code(&answer).as_str()),
                    (400, "ValidationException"),
                    "case {case}: expected the modelled validation refusal, got {} with {:?}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    message(&answer),
                    unsupported_option(ENCRYPTION_OPTIONS),
                    "case {case}: expected the service's unsupported-option sentence, got {:?}",
                    answer.body
                );

                // The member's name is the sentence's ONLY variable part: nothing else
                // the request carried appears in it.
                for value in [name.as_str(), *package_type, KMS_KEY] {
                    assert!(
                        !message(&answer).contains(value),
                        "case {case}: the sentence carries no {value:?}, got {:?}",
                        message(&answer)
                    );
                }

                // Nothing was created under the refused name, so the account is left
                // holding no package it never agreed to create.
                assert!(
                    described(&emulator, &name, &case).await.is_empty(),
                    "case {case}: a refused create stores nothing"
                );
            } else {
                let package = details(&answer, &case);
                assert_eq!(
                    &package[ENCRYPTION_OPTIONS], container,
                    "case {case}: a type that has the option is created with it, got {package:?}"
                );
                assert_eq!(
                    described(&emulator, &name, &case).await.len(),
                    1,
                    "case {case}: the accepted create minted exactly one package"
                );
            }
        }
    }
}

/// RULE: the refusal is about the OPTION, not about the rest of the request — the same
/// create without it imports the content and the package settles available under the very
/// name the refused create asked for.
#[tokio::test]
async fn the_same_create_without_the_option_imports_and_settles_available() {
    let emulator = Emulator::new();

    for (index, (shape, container)) in encryption_containers().iter().enumerate() {
        let name = format!("dropped-option-{index}");
        let case = format!("CreatePackage(TXT-DICTIONARY, {shape})");
        let refused = create(
            &emulator,
            create_body(&name, PACKAGE_TYPE_TXT_DICTIONARY, Some(container)),
        )
        .await;
        assert_eq!(
            (refused.status, message(&refused)),
            (400, unsupported_option(ENCRYPTION_OPTIONS)),
            "case {case}: expected the unsupported-option refusal, got {:?}",
            refused.body
        );

        let case = format!("CreatePackage(TXT-DICTIONARY, {shape} dropped)");
        let answer = create(
            &emulator,
            create_body(&name, PACKAGE_TYPE_TXT_DICTIONARY, None),
        )
        .await;
        let package = details(&answer, &case);
        assert!(
            package[ENCRYPTION_OPTIONS].is_null(),
            "case {case}: a create that named no option reports none, got {package:?}"
        );

        // The copy the create started is owed its outcome by the clock: no call asks for
        // the move, and the case waits for that CONDITION rather than for a span of time.
        poll_until(&case, || async {
            described(&emulator, &name, &case)
                .await
                .first()
                .and_then(|package| package["PackageStatus"].as_str())
                == Some(PACKAGE_STATUS_AVAILABLE)
        })
        .await;

        let reported = described(&emulator, &name, &case).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case}: the account holds exactly the one package of that name, got \
             {reported:?}"
        );
        assert!(
            reported[0][ENCRYPTION_OPTIONS].is_null(),
            "case {case}: the stored package carries no option it was not created with, got {:?}",
            reported[0]
        );
    }
}
