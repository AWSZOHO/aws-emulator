// SPDX-License-Identifier: CC0-1.0

//! How Comprehend refuses a resource ARN that names another Region, over the wire.
//!
//! RULE: every operation that resolves the resource its request ADDRESSES by a caller-supplied
//! Comprehend ARN checks that ARN's region segment against the Region serving the request BEFORE
//! it looks anything up. The modelled ARN patterns admit ANY region token
//! (`smithy_query(query="shape", shape="ComprehendArn,ComprehendEndpointArn")`: the region
//! segment is `[a-zA-Z0-9-]*`), so an ARN naming another Region — or naming none at all — is
//! syntactically valid and reaches the handler: it is the ARN that is wrong, not the store that
//! is missing a record. Such a request is refused with HTTP 400, the modelled
//! `InvalidRequestException` and the service's fixed invalid-region sentence, and only an ARN
//! whose region IS the serving one is resolved — where a resource that is not there is the
//! `ResourceNotFoundException` the operations word themselves (`not_found_refusals.rs`).
//!
//! The two classes mean opposite things to a caller: an invalid request is cleared by correcting
//! the ARN, a resource-not-found by creating the resource or waiting for it.
//!
//! [`an_arn_naming_another_region_is_refused_as_an_invalid_request`] is a TABLE over the
//! operations the rule covers — the tagging trio, the custom-model reads, the resource-policy
//! operations and the endpoint read — each asked with every FORM of a wrong region segment, then
//! with the serving Region, where the same ARN resolves again.

use serde_json::{json, Value};

use crate::comprehend_client::{error_code, error_message, Comprehend, ACCOUNT_ID, REGION};

/// The error class a request naming another Region's ARN is refused under.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The error class an in-region ARN that names no resource is refused under.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The whole sentence the invalid-region refusal carries: fixed text for the class, naming the
/// segment that is at fault rather than the value the request carried. Written out here rather
/// than imported from the crate, so the suite pins the text instead of whatever the code
/// currently believes.
const INVALID_ARN_REGION_MESSAGE: &str =
    "Invalid resource ARN: The ARN in your request contains an invalid region. The region is \
     either formatted incorrectly or it doesn't match the region in which you're using Amazon \
     Comprehend. Correct the region, and try again.";

/// The region segments a request may carry that are NOT the Region serving it, each with what
/// makes it wrong. [`REGION`] itself is the only one that resolves.
const WRONG_REGIONS: &[(&str, &str)] = &[
    ("another Region", "us-east-2"),
    ("another partition's Region", "cn-north-1"),
    ("no region segment at all", ""),
    ("the serving Region in capitals", "EU-WEST-1"),
    ("the serving Region with an Availability Zone suffix", "eu-west-1a"),
    ("a region token that names no Region", "not-a-region"),
];

/// One operation the rule covers: the body it is asked with, built from the resource ARN, and
/// the member of the model that ARN is bound to.
struct Addressed {
    operation: &'static str,
    /// The resource the ARN names, so a row is asked with an ARN of the right shape.
    resource: Resource,
    body: fn(&str) -> Value,
}

/// Which kind of resource ARN an operation addresses.
#[derive(Clone, Copy)]
enum Resource {
    /// A custom document classifier (`ComprehendArn` / `DocumentClassifierArn` /
    /// `ComprehendModelArn`).
    Model,
    /// An inference endpoint (`ComprehendEndpointArn`).
    Endpoint,
}

/// A resource ARN of `resource`'s kind in `region`, naming something nobody created.
fn arn_in(region: &str, resource: Resource) -> String {
    let path = match resource {
        Resource::Model => "document-classifier/never-created",
        Resource::Endpoint => "document-classifier-endpoint/never-created",
    };
    format!("arn:aws:comprehend:{region}:{ACCOUNT_ID}:{path}")
}

/// The one policy document a custom-model resource policy can carry, so a `PutResourcePolicy`
/// row is refused for the ARN it named and not for its document.
fn import_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": "arn:aws:iam::123456789012:root" },
            "Action": "comprehend:ImportModel",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// Every operation that resolves the resource its request addresses by a caller-supplied ARN.
fn rows() -> Vec<Addressed> {
    vec![
        Addressed {
            operation: "TagResource",
            resource: Resource::Model,
            body: |arn| {
                json!({ "ResourceArn": arn, "Tags": [{ "Key": "stage", "Value": "trial" }] })
            },
        },
        Addressed {
            operation: "UntagResource",
            resource: Resource::Model,
            body: |arn| json!({ "ResourceArn": arn, "TagKeys": ["stage"] }),
        },
        Addressed {
            operation: "ListTagsForResource",
            resource: Resource::Model,
            body: |arn| json!({ "ResourceArn": arn }),
        },
        Addressed {
            operation: "DescribeDocumentClassifier",
            resource: Resource::Model,
            body: |arn| json!({ "DocumentClassifierArn": arn }),
        },
        Addressed {
            operation: "StopTrainingDocumentClassifier",
            resource: Resource::Model,
            body: |arn| json!({ "DocumentClassifierArn": arn }),
        },
        Addressed {
            operation: "DeleteDocumentClassifier",
            resource: Resource::Model,
            body: |arn| json!({ "DocumentClassifierArn": arn }),
        },
        Addressed {
            operation: "DescribeResourcePolicy",
            resource: Resource::Model,
            body: |arn| json!({ "ResourceArn": arn }),
        },
        Addressed {
            operation: "PutResourcePolicy",
            resource: Resource::Model,
            body: |arn| json!({ "ResourceArn": arn, "ResourcePolicy": import_policy() }),
        },
        Addressed {
            operation: "DeleteResourcePolicy",
            resource: Resource::Model,
            body: |arn| json!({ "ResourceArn": arn }),
        },
        Addressed {
            operation: "DescribeEndpoint",
            resource: Resource::Endpoint,
            body: |arn| json!({ "EndpointArn": arn }),
        },
    ]
}

#[tokio::test]
async fn an_arn_naming_another_region_is_refused_as_an_invalid_request() {
    let comprehend = Comprehend::new();

    for row in rows() {
        let operation = row.operation;
        for (reason, region) in WRONG_REGIONS {
            let arn = arn_in(region, row.resource);
            let case = format!("{operation}, {reason}");
            let (status, body) = comprehend.call(operation, &(row.body)(&arn)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a modelled client refusal is served with 400, got {status}: \
                 {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected {INVALID_REQUEST_EXCEPTION}, got {body}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, INVALID_ARN_REGION_MESSAGE,
                "case {case:?}: expected the fixed invalid-region sentence, got {message:?}"
            );
            // Fixed text for the class: nothing the request carried reaches it.
            assert!(
                region.is_empty() || !message.contains(*region),
                "case {case:?}: the refusal must echo nothing of the request, got {message:?}"
            );
        }

        // The SAME request with the serving Region's ARN reaches the lookup, where a resource
        // nobody created is the operations' own not-found refusal.
        let arn = arn_in(REGION, row.resource);
        let case = format!("{operation}, the serving Region");
        let (status, body) = comprehend.call(operation, &(row.body)(&arn)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: an in-region ARN is resolved, so a resource that is not there is \
             the not-found refusal, got {body}"
        );
    }
}

#[tokio::test]
async fn an_in_region_arn_still_resolves_the_resource_it_names() {
    let comprehend = Comprehend::new();
    let arn = create_classifier(&comprehend, "in-region-classifier").await;

    // The region check refuses ARNs, it does not stop one from resolving: the model this
    // emulator minted carries the serving Region, so every operation still serves it.
    let reported = comprehend
        .ok(
            "DescribeDocumentClassifier",
            &json!({ "DocumentClassifierArn": &arn }),
        )
        .await;
    assert_eq!(
        reported["DocumentClassifierProperties"]["DocumentClassifierArn"].as_str(),
        Some(arn.as_str()),
        "case \"the model that exists\": expected it to be reported, got {reported}"
    );
    comprehend
        .ok(
            "TagResource",
            &json!({
                "ResourceArn": &arn,
                "Tags": [{ "Key": "stage", "Value": "trial" }],
            }),
        )
        .await;
    let tags = comprehend
        .ok("ListTagsForResource", &json!({ "ResourceArn": &arn }))
        .await;
    assert_eq!(
        tags["Tags"][0]["Key"].as_str(),
        Some("stage"),
        "case \"the tags of the model that exists\": expected the tag just applied, got {tags}"
    );

    // And the same ARN with its region segment replaced is refused, so the ARN is what
    // decides rather than the resource.
    let elsewhere = arn.replacen(REGION, "us-east-2", 1);
    let (status, body) = comprehend
        .call(
            "DescribeDocumentClassifier",
            &json!({ "DocumentClassifierArn": elsewhere }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"the live model's ARN in another Region\": expected 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_REQUEST_EXCEPTION,
        "case \"the live model's ARN in another Region\": expected \
         {INVALID_REQUEST_EXCEPTION}, got {body}"
    );
}

/// Create a custom model and return the ARN its creation minted.
async fn create_classifier(comprehend: &Comprehend, name: &str) -> String {
    let output = comprehend
        .ok(
            "CreateDocumentClassifier",
            &json!({
                "DocumentClassifierName": name,
                "DataAccessRoleArn": "arn:aws:iam::123456789012:role/ComprehendRole",
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": "s3://arn-region-bucket/train.csv" },
            }),
        )
        .await;
    output["DocumentClassifierArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateDocumentClassifier {name}: expected an ARN, got {output}"))
        .to_string()
}
