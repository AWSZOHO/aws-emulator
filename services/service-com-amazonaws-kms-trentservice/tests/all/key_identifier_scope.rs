// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHOSE namespace a `KeyId` is in, driven over the wire through
//! the shared [`super::harness`].
//!
//! The rule under test: a key identifier given as an ARN addresses one key of one
//! partition, one service and one Region, so an ARN naming any of those other than this
//! endpoint's names NO KEY here, whatever its resource part says — it is refused as a
//! missing resource (`NotFoundException`, HTTP 400) whose message names the ARN FIELD
//! that places it outside (`Invalid arn <field>`, the first such field in ARN order),
//! never as an ARN-syntax error. An ARN of this endpoint's OWN partition and namespace
//! that is no KMS key or alias ARN is the ARN-syntax error (`InvalidArnException` on the
//! operations that model it), which is what tells the two apart.

use serde_json::json;

use super::harness::{create_key, refused, router, text, REGION};

/// The operations whose `KeyId` this rule is asserted through, and the body each needs
/// beside it. They span the operations that MODEL `InvalidArnException` (so answering
/// not-found for a foreign ARN is a choice this rule makes, not the only error they
/// have) and ones that do not, plus a read, a write and a cryptographic operation.
fn requests(identifier: &str) -> Vec<(&'static str, serde_json::Value)> {
    vec![
        ("DescribeKey", json!({"KeyId": identifier})),
        ("GetKeyPolicy", json!({"KeyId": identifier})),
        ("GetKeyRotationStatus", json!({"KeyId": identifier})),
        ("ListGrants", json!({"KeyId": identifier})),
        ("EnableKey", json!({"KeyId": identifier})),
        (
            "UpdateKeyDescription",
            json!({"KeyId": identifier, "Description": "nothing to update"}),
        ),
        (
            "Encrypt",
            json!({"KeyId": identifier, "Plaintext": "aGVsbG8ga21z"}),
        ),
    ]
}

/// An ARN whose partition, service namespace or Region is not this endpoint's is
/// reported as a missing resource naming that field — on every operation that takes a
/// `KeyId`, whether or not it models the ARN-syntax error.
///
/// The rows differ along what the rule generalises over: WHICH field is not this
/// endpoint's (the partition, the service, the Region), which value it carries (three
/// partitions, five service namespaces, two Regions), whether the rest of the ARN is a
/// perfectly good key ARN of an EXISTING key, names nothing, or carries no resource at
/// all, whether the ARN names a key or an alias, and whether its other fields are filled
/// in at all.
#[tokio::test]
async fn an_arn_outside_this_endpoint_is_a_missing_resource_naming_the_field() {
    let router = router();
    let account = engine::emulator_account_id();
    let metadata = create_key(&router, &json!({"Description": "arn field scope"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    // (case, the identifier, the field the refusal names)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "this very key's ARN in the China partition",
            format!("arn:aws-cn:kms:{REGION}:{account}:key/{key_id}"),
            "aws-cn",
        ),
        (
            "this very key's ARN in the GovCloud partition",
            format!("arn:aws-us-gov:kms:{REGION}:{account}:key/{key_id}"),
            "aws-us-gov",
        ),
        (
            "an absent key's ARN in another partition",
            format!("arn:aws-iso:kms:{REGION}:{account}:key/{}", "1".repeat(36)),
            "aws-iso",
        ),
        (
            "an alias ARN of another partition",
            format!("arn:aws-cn:kms:{REGION}:{account}:alias/anything"),
            "aws-cn",
        ),
        (
            "an IAM role ARN, which names no Region at all",
            format!("arn:aws:iam::{account}:role/SomeRole"),
            "iam",
        ),
        (
            "an IAM user ARN",
            format!("arn:aws:iam::{account}:user/someone"),
            "iam",
        ),
        (
            "a bucket ARN, which names neither Region nor account",
            "arn:aws:s3:::my-bucket".to_string(),
            "s3",
        ),
        (
            "a queue ARN of this Region and account",
            format!("arn:aws:sqs:{REGION}:{account}:orders"),
            "sqs",
        ),
        (
            "a key resource in another service's namespace",
            format!("arn:aws:secretsmanager:{REGION}:{account}:key/{key_id}"),
            "secretsmanager",
        ),
        (
            "this very key's ARN in another Region",
            format!("arn:aws:kms:us-west-2:{account}:key/{key_id}"),
            "us-west-2",
        ),
        (
            "an absent key's ARN in another Region",
            format!("arn:aws:kms:eu-west-1:{account}:key/{}", "2".repeat(36)),
            "eu-west-1",
        ),
        (
            // The partition settles the identifier before anything about its body: this
            // ARN carries no resource at all and is still named by its partition.
            "another partition with no resource at all",
            format!("arn:aws-cn:kms:{REGION}:{account}:"),
            "aws-cn",
        ),
        (
            // ... and so does the service namespace, over a resource this service would
            // not have addressed either.
            "another service with a resource type this service does not address",
            format!("arn:aws:logs:{REGION}:{account}:thing/mine"),
            "logs",
        ),
        (
            // Both the partition and the service are outside this endpoint: the
            // partition comes first in an ARN, so it is the field named.
            "another partition AND another service",
            format!("arn:aws-cn:iam::{account}:role/SomeRole"),
            "aws-cn",
        ),
        (
            // The partition is outside, and so is the Region: again the earlier field.
            "another partition AND another Region",
            format!("arn:aws-cn:kms:ap-south-1:{account}:key/{key_id}"),
            "aws-cn",
        ),
    ];

    for (case, identifier, field) in rows {
        for (operation, body) in requests(&identifier) {
            let case = format!("{case} on {operation}");
            let (status, code, message) = refused(&router, REGION, operation, &body).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "NotFoundException"),
                "case {case}: expected HTTP 400 NotFoundException, got {status} {code} \
                 ({message:?})"
            );
            assert_eq!(
                message,
                format!("Invalid arn {field}"),
                "case {case}: expected the refusal to name {field:?}, got {message:?}"
            );
        }
    }
}

/// The other side of the rule: an ARN of this endpoint's OWN partition and namespace
/// that is no KMS key or alias ARN is the ARN-SYNTAX error on the operations that model
/// it, so the two classes stay apart.
///
/// The rows differ in HOW the ARN fails to name a key of this endpoint: an unaddressed
/// resource type, an empty key id, a missing Region, a missing account, and an ARN
/// truncated before its resource.
#[tokio::test]
async fn an_arn_of_this_endpoint_that_names_no_key_resource_is_an_arn_error() {
    let router = router();
    let account = engine::emulator_account_id();
    let metadata = create_key(&router, &json!({"Description": "arn syntax"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    let rows: Vec<(&str, String)> = vec![
        (
            "a resource type this service does not address",
            format!("arn:aws:kms:{REGION}:{account}:thing/{key_id}"),
        ),
        (
            "a key resource carrying no key id",
            format!("arn:aws:kms:{REGION}:{account}:key/"),
        ),
        (
            "no Region segment",
            format!("arn:aws:kms::{account}:key/{key_id}"),
        ),
        (
            "no account segment",
            format!("arn:aws:kms:{REGION}::key/{key_id}"),
        ),
        ("truncated before the resource", "arn:aws:kms".to_string()),
    ];

    for (case, identifier) in rows {
        for operation in ["DescribeKey", "GetKeyPolicy", "EnableKey"] {
            let case = format!("{case} on {operation}");
            let (status, code, _message) = refused(
                &router,
                REGION,
                operation,
                &json!({"KeyId": identifier.clone()}),
            )
            .await;
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidArnException"),
                "case {case}: expected HTTP 400 InvalidArnException, got {status} {code}"
            );
        }
    }
}

/// An ARN outside this endpoint resolves to nothing even when the request would
/// otherwise have succeeded: the key the same identifier names inside this endpoint is
/// still there and unchanged afterwards, so nothing was served or written through the
/// foreign ARN.
#[tokio::test]
async fn an_arn_outside_this_endpoint_reaches_no_key_of_it() {
    let router = router();
    let account = engine::emulator_account_id();
    let metadata = create_key(&router, &json!({"Description": "unreachable through"})).await;
    let key_id = text("setup", &metadata, "KeyId");
    let before = super::harness::describe(&router, &key_id).await;

    for (case, identifier) in [
        (
            "the China partition",
            format!("arn:aws-cn:kms:{REGION}:{account}:key/{key_id}"),
        ),
        (
            "another service's namespace",
            format!("arn:aws:iam::{account}:key/{key_id}"),
        ),
    ] {
        let (status, code, _message) = refused(
            &router,
            REGION,
            "DisableKey",
            &json!({"KeyId": identifier}),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "NotFoundException"),
            "case {case}: expected HTTP 400 NotFoundException, got {status} {code}"
        );
        let after = super::harness::describe(&router, &key_id).await;
        assert_eq!(
            after, before,
            "case {case}: a key must not be reachable through an ARN outside this endpoint"
        );
    }
}
