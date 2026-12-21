// SPDX-License-Identifier: CC0-1.0

//! The `kmsKey` of a repository creation template's encryption configuration, over the
//! wire.
//!
//! The rule under test: `KmsKeyForRepositoryCreationTemplate` is the one member of this
//! service whose pattern admits the EMPTY STRING
//! (`^$|arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key\/[a-z0-9-]+$`), and that value
//! names no key — a template carrying it is encrypted with the account's default key for
//! its type exactly as one that carried no `kmsKey` member is. So the key is resolved once,
//! where the template is written down, and every operation that reports a template omits
//! the member unless a key was actually named: absent and empty are different on the wire,
//! and a client testing for the member's presence must see a key only where there is one.

use serde_json::{json, Value};

use crate::wire::{at, call, ok};

/// A KMS key ARN matching that member's pattern — the only shape of value it admits
/// beside the empty string.
const KMS_KEY_ARN: &str = "arn:aws:kms:eu-west-1:000000000000:key/abc-123";

/// The encryption types a repository creation template may name, of the three
/// `EncryptionType` enumerates (`smithy_query(query="shape", shape="EncryptionType")`): a
/// template takes only the two its own member is documented for, `KMS_DSSE` being refused
/// (`crate::control_plane_refusal_wording`).
const ENCRYPTION_TYPES: [&str; 2] = ["AES256", "KMS"];

/// One row: the case name, the `encryptionConfiguration` the request carries, and the
/// configuration every operation that reports the template must then report.
type KeyCase = (&'static str, Value, Value);

/// The rows differ along what the rule generalises over: which encryption type the
/// configuration names, and which of the three forms the `kmsKey` member takes — a key
/// ARN, the empty string the pattern admits, or no member at all.
fn key_cases() -> Vec<KeyCase> {
    let mut cases: Vec<KeyCase> = Vec::new();
    for encryption_type in ENCRYPTION_TYPES {
        // No member at all: nothing to report.
        cases.push((
            "no kmsKey member",
            json!({"encryptionType": encryption_type}),
            json!({"encryptionType": encryption_type}),
        ));
        // The empty string, which names no key — reported exactly as the absent member is.
        cases.push((
            "an empty kmsKey, which names no key",
            json!({"encryptionType": encryption_type, "kmsKey": ""}),
            json!({"encryptionType": encryption_type}),
        ));
    }
    // A key of the caller's belongs to the KMS type (`AES256` encrypts with an Amazon
    // S3-managed key and is refused one), and is reported as given.
    cases.push((
        "a key ARN",
        json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
        json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
    ));
    cases
}

/// Every operation that reports a template reports the resolved configuration: the create,
/// the describe that reads the stored record, and the delete that answers with the record
/// it removed.
#[tokio::test]
async fn a_template_reports_its_kms_key_only_where_one_was_named() {
    for (case, requested, expected) in key_cases() {
        let case = format!(
            "{case} with {}",
            requested["encryptionType"].as_str().unwrap_or_default()
        );
        let router = crate::wire::emulator();
        let prefix = "team/app";

        let created = ok(
            &router,
            &case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": prefix,
                "appliedFor": ["CREATE_ON_PUSH"],
                "encryptionConfiguration": requested,
            }),
        )
        .await;
        assert_eq!(
            at(&created, "/repositoryCreationTemplate/encryptionConfiguration"),
            expected,
            "case {case:?}: expected the create to report {expected:?}, got {:?}",
            at(&created, "/repositoryCreationTemplate/encryptionConfiguration")
        );

        let described = ok(
            &router,
            &case,
            "DescribeRepositoryCreationTemplates",
            &json!({"prefixes": [prefix]}),
        )
        .await;
        assert_eq!(
            at(
                &described,
                "/repositoryCreationTemplates/0/encryptionConfiguration"
            ),
            expected,
            "case {case:?}: expected the describe to report {expected:?}, got {:?}",
            at(
                &described,
                "/repositoryCreationTemplates/0/encryptionConfiguration"
            )
        );

        let deleted = ok(
            &router,
            &case,
            "DeleteRepositoryCreationTemplate",
            &json!({"prefix": prefix}),
        )
        .await;
        assert_eq!(
            at(&deleted, "/repositoryCreationTemplate/encryptionConfiguration"),
            expected,
            "case {case:?}: expected the delete to report {expected:?}, got {:?}",
            at(&deleted, "/repositoryCreationTemplate/encryptionConfiguration")
        );
    }
}

/// An update stores the key the same way the create does: a configuration whose `kmsKey`
/// is the empty string names no key, so the member goes from the template and the read
/// back reports none — and an update that names a key reports it. The rows differ in which
/// form the update sends and in which form the template already held.
#[tokio::test]
async fn an_update_resolves_the_key_the_way_the_create_does() {
    let cases: Vec<(&str, Value, Value, Value)> = vec![
        (
            "a key cleared by the empty string",
            json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
            json!({"encryptionType": "KMS", "kmsKey": ""}),
            json!({"encryptionType": "KMS"}),
        ),
        (
            "a key cleared by moving to the S3-managed type with the empty string",
            json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
            json!({"encryptionType": "AES256", "kmsKey": ""}),
            json!({"encryptionType": "AES256"}),
        ),
        (
            "a key named where the template held none",
            json!({"encryptionType": "KMS"}),
            json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
            json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
        ),
        (
            "the empty string where the template already held no key",
            json!({"encryptionType": "AES256"}),
            json!({"encryptionType": "KMS", "kmsKey": ""}),
            json!({"encryptionType": "KMS"}),
        ),
    ];

    for (case, created_with, updated_with, expected) in cases {
        let router = crate::wire::emulator();
        let prefix = "team/app";
        ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": prefix,
                "appliedFor": ["REPLICATION"],
                "encryptionConfiguration": created_with,
            }),
        )
        .await;

        let updated = ok(
            &router,
            case,
            "UpdateRepositoryCreationTemplate",
            &json!({"prefix": prefix, "encryptionConfiguration": updated_with}),
        )
        .await;
        assert_eq!(
            at(&updated, "/repositoryCreationTemplate/encryptionConfiguration"),
            expected,
            "case {case:?}: expected the update to report {expected:?}, got {:?}",
            at(&updated, "/repositoryCreationTemplate/encryptionConfiguration")
        );

        let described = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({"prefixes": [prefix]}),
        )
        .await;
        assert_eq!(
            at(
                &described,
                "/repositoryCreationTemplates/0/encryptionConfiguration"
            ),
            expected,
            "case {case:?}: expected the stored template to carry {expected:?}, got {:?}",
            at(
                &described,
                "/repositoryCreationTemplates/0/encryptionConfiguration"
            )
        );
    }
}

/// A template's `kmsKey` has to be a FULL key ARN — "The full ARN of the KMS key must be
/// specified", and the member's own form admits that or the empty string — so a value that
/// is not one is refused with the one constraint ECR states about ARN syntax, whichever
/// modelled bound the value also breaks, and nothing is stored.
///
/// The rows differ along what the rule generalises over: how the value fails to be a key
/// ARN (a key id, an alias, an ARN of another service, of another resource, of no resource,
/// with a malformed account or Region, and one past the member's own maximum length),
/// crossed with both operations that carry the member.
#[tokio::test]
async fn a_key_that_is_not_a_full_key_arn_is_refused_for_its_arn_syntax() {
    /// The member's own maximum length, from
    /// `smithy_query(query="shape", shape="KmsKeyForRepositoryCreationTemplate")`
    /// (`@length(0..2048)`), spelled out here so the implementation's constant is not what
    /// the assertion is built from.
    const MAX_LENGTH: usize = 2048;

    let too_long = format!("arn:aws:kms:eu-west-1:000000000000:key/{}", "a".repeat(MAX_LENGTH));
    let cases: Vec<(&str, String)> = vec![
        ("a key id rather than an ARN", "abc-123".to_string()),
        ("an alias rather than an ARN", "alias/my-key".to_string()),
        (
            "an ARN of another service",
            "arn:aws:s3:::my-bucket/my-key".to_string(),
        ),
        (
            "an ARN of another KMS resource",
            "arn:aws:kms:eu-west-1:000000000000:alias/my-key".to_string(),
        ),
        (
            "a key ARN naming no key",
            "arn:aws:kms:eu-west-1:000000000000:key/".to_string(),
        ),
        (
            "an account of eleven digits",
            "arn:aws:kms:eu-west-1:00000000000:key/abc-123".to_string(),
        ),
        (
            "no Region at all",
            "arn:aws:kms::000000000000:key/abc-123".to_string(),
        ),
        ("one character past the member's maximum", too_long),
    ];

    let expected = "Invalid parameter at 'encryptionConfiguration.kmsKey' failed to satisfy \
                    constraint: 'ARN syntax must be valid'";

    for (case, key) in cases {
        let router = crate::wire::emulator();
        let prefix = "team/app";
        // A template to update, so the update's rows are not answered a not-found instead.
        ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({"prefix": prefix, "appliedFor": ["REPLICATION"]}),
        )
        .await;

        for (operation, request) in [
            (
                "CreateRepositoryCreationTemplate",
                json!({
                    "prefix": "other/app",
                    "appliedFor": ["REPLICATION"],
                    "encryptionConfiguration": {"encryptionType": "KMS", "kmsKey": key},
                }),
            ),
            (
                "UpdateRepositoryCreationTemplate",
                json!({
                    "prefix": prefix,
                    "encryptionConfiguration": {"encryptionType": "KMS", "kmsKey": key},
                }),
            ),
        ] {
            let case = format!("{case} on {operation}");
            let answer = call(&router, operation, &request).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                "InvalidParameterException",
                "case {case:?}: expected InvalidParameterException, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?}: expected the clause {expected:?}, got {:?}",
                answer.message()
            );
        }

        // Nothing was written: the one template is still the one created above, with no key.
        let listed = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({}),
        )
        .await;
        assert_eq!(
            listed["repositoryCreationTemplates"]
                .as_array()
                .map(Vec::len),
            Some(1),
            "case {case:?}: a refused key must store no template, got {:?}",
            listed["repositoryCreationTemplates"]
        );
        assert_eq!(
            at(&listed, "/repositoryCreationTemplates/0/encryptionConfiguration"),
            json!({"encryptionType": "AES256"}),
            "case {case:?}: a refused key must leave the stored posture alone, got {:?}",
            at(&listed, "/repositoryCreationTemplates/0/encryptionConfiguration")
        );
    }
}

/// The empty string is not a key, so it is not refused beside the encryption type that
/// takes none: `AES256` with an empty `kmsKey` is accepted, while `AES256` with a key ARN
/// is refused — the same rule either way, decided on whether a key was named.
#[tokio::test]
async fn the_s3_managed_type_refuses_a_key_but_not_the_empty_string() {
    let cases: Vec<(&str, Value, bool)> = vec![
        (
            "AES256 with an empty kmsKey",
            json!({"encryptionType": "AES256", "kmsKey": ""}),
            true,
        ),
        (
            "AES256 with a key ARN",
            json!({"encryptionType": "AES256", "kmsKey": KMS_KEY_ARN}),
            false,
        ),
        (
            "KMS with an empty kmsKey",
            json!({"encryptionType": "KMS", "kmsKey": ""}),
            true,
        ),
        (
            "KMS with a key ARN",
            json!({"encryptionType": "KMS", "kmsKey": KMS_KEY_ARN}),
            true,
        ),
    ];

    for (case, configuration, accepted) in cases {
        let router = crate::wire::emulator();
        let answer = call(
            &router,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": "team/app",
                "appliedFor": ["PULL_THROUGH_CACHE"],
                "encryptionConfiguration": configuration,
            }),
        )
        .await;

        if accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                "InvalidParameterException",
                "case {case:?}: expected InvalidParameterException, got {:?}",
                answer.body
            );
        }

        let listed = ok(
            &router,
            case,
            "DescribeRepositoryCreationTemplates",
            &json!({}),
        )
        .await;
        let templates = listed["repositoryCreationTemplates"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {listed:?}"));
        assert_eq!(
            templates.len(),
            usize::from(accepted),
            "case {case:?}: expected {} stored template(s), got {templates:?}",
            usize::from(accepted)
        );
        if accepted {
            // The member is there only where a key was named; the empty string is not one.
            let expected_key = match configuration["kmsKey"].as_str() {
                Some(key) if !key.is_empty() => json!(key),
                _ => Value::Null,
            };
            assert_eq!(
                at(&templates[0], "/encryptionConfiguration/kmsKey"),
                expected_key,
                "case {case:?}: expected the stored key {expected_key:?}, got {:?}",
                at(&templates[0], "/encryptionConfiguration/kmsKey")
            );
        }
    }
}
