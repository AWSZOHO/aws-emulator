// SPDX-License-Identifier: CC0-1.0

//! The tag-key namespace AWS reserves for its own tags, over the wire.
//!
//! RULE: a tag key a CALLER supplies may not lie in the namespace AWS keeps for the tags the
//! service itself applies (`aws:`, matched without regard to case). Such a key names a SYSTEM
//! tag, which an API caller may neither create nor update, so the whole request is refused —
//! HTTP 400, the modelled `InvalidRequestException`, and the fixed sentence Amazon Comprehend
//! states for that class — and NO tag of the request is applied, not even a legal key sent
//! beside the reserved one. The rule holds wherever a caller supplies `Tags`, which is
//! `TagResource` and every operation that creates a resource or submits a job with tags on it.
//!
//! [`a_reserved_tag_key_is_refused_and_applies_nothing`] is a TABLE whose rows differ along the
//! FORM of the key — the prefix alone, a key under it, the prefix in other cases, the prefix
//! away from the start, and a key with no prefix at all — asserting both the refusal and, read
//! back through `ListTagsForResource`, what the resource holds afterwards.
//! [`every_operation_that_takes_tags_refuses_a_system_tag`] then asks the same of the other
//! operations that accept caller-supplied `Tags`, and
//! [`the_tags_read_back_are_the_accepted_ones`] is the round trip: a resource tagged with a
//! user key, then asked for a reserved one, reads back exactly the user key.

use serde_json::{json, Value};

use crate::comprehend_client::{error_code, error_message, Comprehend};

/// The error class a request carrying a system tag is refused under: the modelled
/// `InvalidRequestException` (`@httpError` 400), served at the 400 this frontend gives every
/// modelled client refusal.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The whole sentence that refusal carries — the service's `SYSTEM_TAG_VALIDATION_FAILURE`
/// reason code and the two sentences behind it. Written out here rather than imported from the
/// crate, so the suite pins the text instead of whatever the code currently believes.
const SYSTEM_TAG_MESSAGE: &str = "SYSTEM_TAG_VALIDATION_FAILURE: System tag found in the \
                                  request. You are not allowed to update a system tag";

/// One tag key and whether a caller may write it.
struct Key {
    case: &'static str,
    key: &'static str,
    /// `true` when the key is the caller's own, `false` when it names a system tag.
    admitted: bool,
}

/// The key forms this rule generalises over: the reserved prefix is `aws:` at the START of the
/// key, whatever case it is spelled in, and a key that merely carries those characters further
/// along is the caller's own.
const KEYS: &[Key] = &[
    Key {
        case: "the reserved prefix alone",
        key: "aws:",
        admitted: false,
    },
    Key {
        case: "a key under the reserved prefix",
        key: "aws:owner",
        admitted: false,
    },
    Key {
        case: "a system tag another service writes",
        key: "aws:cloudformation:stack-name",
        admitted: false,
    },
    Key {
        case: "the reserved prefix in capitals",
        key: "AWS:Owner",
        admitted: false,
    },
    Key {
        case: "the reserved prefix in mixed case",
        key: "Aws:owner",
        admitted: false,
    },
    Key {
        case: "the reserved characters away from the start",
        key: "team:aws:owner",
        admitted: true,
    },
    Key {
        case: "a key that merely begins with the service name",
        key: "awsome",
        admitted: true,
    },
    Key {
        case: "a plain user key",
        key: "stage",
        admitted: true,
    },
];

#[tokio::test]
async fn a_reserved_tag_key_is_refused_and_applies_nothing() {
    let comprehend = Comprehend::new();
    let arn = create_classifier(&comprehend, "reserved-tag-keys").await;

    for row in KEYS {
        let case = row.case;
        let (status, body) = comprehend
            .call(
                "TagResource",
                &json!({
                    "ResourceArn": &arn,
                    "Tags": [{ "Key": row.key, "Value": "trial" }],
                }),
            )
            .await;
        if row.admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a key the caller owns is accepted, got {status}: {body}"
            );
            let held = tags_of(&comprehend, &arn).await;
            assert!(
                held.contains(&(row.key.to_string(), Some("trial".to_string()))),
                "case {case:?}: expected the resource to hold {:?}, got {held:?}",
                row.key
            );
            // Leave the resource as it was found, so the next row reads its own effect.
            comprehend
                .ok(
                    "UntagResource",
                    &json!({ "ResourceArn": &arn, "TagKeys": [row.key] }),
                )
                .await;
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: a system tag is refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST_EXCEPTION,
            "case {case:?}: expected {INVALID_REQUEST_EXCEPTION}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            SYSTEM_TAG_MESSAGE,
            "case {case:?}: expected the fixed sentence, got {body}"
        );
        // Nothing of the request reaches the sentence: the key it refused is not named.
        assert!(
            !error_message(&body).contains(row.key),
            "case {case:?}: the refusal must echo nothing of the request, got {body}"
        );
        let held = tags_of(&comprehend, &arn).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused request applies nothing, but the resource holds {held:?}"
        );
    }

    // All or nothing: a legal key sent BESIDE a reserved one is not applied either.
    let (status, body) = comprehend
        .call(
            "TagResource",
            &json!({
                "ResourceArn": &arn,
                "Tags": [
                    { "Key": "stage", "Value": "trial" },
                    { "Key": "aws:owner", "Value": "trial" },
                ],
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a legal key beside a reserved one\": expected 400, got {status}: {body}"
    );
    let held = tags_of(&comprehend, &arn).await;
    assert!(
        held.is_empty(),
        "case \"a legal key beside a reserved one\": no tag of the request may be applied, but \
         the resource holds {held:?}"
    );
}

#[tokio::test]
async fn every_operation_that_takes_tags_refuses_a_system_tag() {
    let comprehend = Comprehend::new();
    let reserved = json!([{ "Key": "aws:owner", "Value": "trial" }]);
    let legal = json!([{ "Key": "stage", "Value": "trial" }]);

    // (the operation, a request of it carrying the tags given) — one per family that accepts
    // caller-supplied `Tags`: a model creation, a job submission of two families, and an
    // endpoint creation.
    type Tagged = fn(&Value) -> Value;
    let rows: &[(&str, Tagged)] = &[
        ("CreateDocumentClassifier", |tags| {
            json!({
                "DocumentClassifierName": "tagged-classifier",
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": "s3://bucket/train.csv" },
                "Tags": tags,
            })
        }),
        ("StartSentimentDetectionJob", |tags| {
            json!({
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": "s3://bucket/in/" },
                "OutputDataConfig": { "S3Uri": "s3://bucket/out/" },
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
                "Tags": tags,
            })
        }),
        ("StartKeyPhrasesDetectionJob", |tags| {
            json!({
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": "s3://bucket/in/" },
                "OutputDataConfig": { "S3Uri": "s3://bucket/phrases/" },
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
                "Tags": tags,
            })
        }),
        ("StartDominantLanguageDetectionJob", |tags| {
            json!({
                "InputDataConfig": { "S3Uri": "s3://bucket/in/" },
                "OutputDataConfig": { "S3Uri": "s3://bucket/languages/" },
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
                "Tags": tags,
            })
        }),
    ];

    for (operation, body) in rows {
        let (status, response) = comprehend.call(operation, &body(&reserved)).await;
        assert_eq!(
            status, 400,
            "case {operation:?} with a system tag: expected 400, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            INVALID_REQUEST_EXCEPTION,
            "case {operation:?} with a system tag: expected {INVALID_REQUEST_EXCEPTION}, got \
             {response}"
        );
        assert_eq!(
            error_message(&response),
            SYSTEM_TAG_MESSAGE,
            "case {operation:?} with a system tag: expected the fixed sentence, got {response}"
        );
        // The same request with the caller's own key is served, so the refusal is about the
        // namespace and not about the request's shape.
        let (status, response) = comprehend.call(operation, &body(&legal)).await;
        assert_eq!(
            status, 200,
            "case {operation:?} with a user tag: expected 200, got {status}: {response}"
        );
    }

    // An endpoint creation takes tags too, and is refused for the same reason — its model has
    // to exist first, so it is asked separately.
    let model = create_classifier(&comprehend, "endpoint-model").await;
    let (status, response) = comprehend
        .call(
            "CreateEndpoint",
            &json!({
                "EndpointName": "tagged-endpoint",
                "ModelArn": &model,
                "DesiredInferenceUnits": 1,
                "Tags": &reserved,
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"CreateEndpoint with a system tag\": expected 400, got {status}: {response}"
    );
    assert_eq!(
        error_code(&response),
        INVALID_REQUEST_EXCEPTION,
        "case \"CreateEndpoint with a system tag\": expected {INVALID_REQUEST_EXCEPTION}, got \
         {response}"
    );
    assert_eq!(
        error_message(&response),
        SYSTEM_TAG_MESSAGE,
        "case \"CreateEndpoint with a system tag\": expected the fixed sentence, got {response}"
    );
}

#[tokio::test]
async fn the_tags_read_back_are_the_accepted_ones() {
    let comprehend = Comprehend::new();
    let arn = create_classifier(&comprehend, "tag-round-trip").await;

    comprehend
        .ok(
            "TagResource",
            &json!({
                "ResourceArn": &arn,
                "Tags": [{ "Key": "stage", "Value": "trial" }],
            }),
        )
        .await;
    let (status, body) = comprehend
        .call(
            "TagResource",
            &json!({
                "ResourceArn": &arn,
                "Tags": [{ "Key": "aws:owner", "Value": "trial" }],
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a reserved key after a user key\": expected 400, got {status}: {body}"
    );

    let held = tags_of(&comprehend, &arn).await;
    assert_eq!(
        held,
        vec![("stage".to_string(), Some("trial".to_string()))],
        "case \"the tags read back\": expected exactly the accepted user tag, got {held:?}"
    );
}

/// The tags `ListTagsForResource` reports for `arn`, as (key, value) pairs.
async fn tags_of(comprehend: &Comprehend, arn: &str) -> Vec<(String, Option<String>)> {
    let output = comprehend
        .ok("ListTagsForResource", &json!({ "ResourceArn": arn }))
        .await;
    output["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("ListTagsForResource: expected a Tags list, got {output}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a tag carries a Key, got {tag}"))
                    .to_string(),
                tag["Value"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// Create a custom model and return the ARN its creation minted — a resource that exists, so
/// every refusal below is about the request and not about an empty store.
async fn create_classifier(comprehend: &Comprehend, name: &str) -> String {
    let output = comprehend
        .ok(
            "CreateDocumentClassifier",
            &json!({
                "DocumentClassifierName": name,
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": "s3://reserved-tag-bucket/train.csv" },
            }),
        )
        .await;
    output["DocumentClassifierArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateDocumentClassifier {name}: expected an ARN, got {output}"))
        .to_string()
}
