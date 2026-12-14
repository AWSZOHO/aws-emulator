// SPDX-License-Identifier: CC0-1.0

//! How the dataset operations refuse an identifier whose ARN names a scope this endpoint does
//! not serve.
//!
//! The rule under test: **a `DatasetIdentifier` carrying the ARN of a dataset in another
//! partition or another Region names no dataset this call can act on, so it is refused HTTP 403
//! in the authorization class named IN FULL — `com.amazon.coral.service#AccessDeniedException`,
//! whose legacy query code is `AccessDenied` — with the sentence naming the scope FIELD that
//! differs, the token the request carried and the token this endpoint serves.** The ARN's
//! fields are what decides it, not the operation: the three operations that take a
//! `DatasetIdentifier` answer one identifier one way.
//!
//! The rows differ along what the rule generalises over: WHICH scope field differs (the
//! partition and the Region), which operation carried the identifier, and which Region the
//! request was signed for — so the token the refusal names as this endpoint's is the request's
//! own rather than a fixed one. A second test takes the legacy query code a query-compatible
//! client reads that class off, and a third the identifiers this endpoint DOES serve.

use serde_json::{json, Value};

use crate::harness::{error_message, error_type, REGION};

/// The qualified shape id such a refusal names, and the legacy query code it reports beside it.
const ACCESS_DENIED_SHAPE_ID: &str = "com.amazon.coral.service#AccessDeniedException";
const ACCESS_DENIED_REPORT: &str = "AccessDenied;Sender";

/// The header a query-compatible client reads the legacy code off.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The partition every emulated ARN carries.
const PARTITION: &str = "aws";

/// A key ARN of the form `AssociateDatasetKmsKeyInput$KmsKeyArn` requires, for the operation
/// that also takes one.
fn key_arn(region: &str) -> String {
    format!("arn:aws:kms:{region}:{ACCOUNT}:key/1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d")
}

/// The dataset ARN of `partition` and `region`, as `GetDatasetOutput$Arn` documents one.
fn dataset_arn(partition: &str, region: &str) -> String {
    format!("arn:{partition}:cloudwatch:{region}:{ACCOUNT}:dataset/default")
}

/// The request `operation` carries `identifier` in, signed for `region`'s key where it needs
/// one.
fn request_for(operation: &str, identifier: &str, region: &str) -> Value {
    match operation {
        "AssociateDatasetKmsKey" => {
            json!({"DatasetIdentifier": identifier, "KmsKeyArn": key_arn(region)})
        }
        _ => json!({"DatasetIdentifier": identifier}),
    }
}

/// The three operations that name a dataset by `DatasetIdentifier`.
const DATASET_OPERATIONS: [&str; 3] = [
    "AssociateDatasetKmsKey",
    "DisassociateDatasetKmsKey",
    "GetDataset",
];

#[tokio::test]
async fn an_identifier_naming_another_scope_is_refused_on_the_field_that_differs() {
    // (case, the Region the request is signed for, the identifier, the sentence it earns). Both
    // scope fields, in two Regions, so the token the sentence names as the endpoint's is read
    // from the request rather than written once.
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "a dataset of another partition",
            REGION,
            dataset_arn("aws-cn", REGION),
            format!("Resource ARN partition aws-cn does not match the current partition {PARTITION}"),
        ),
        (
            "a dataset of another partition, read from another Region",
            "eu-west-1",
            dataset_arn("aws-us-gov", "eu-west-1"),
            format!(
                "Resource ARN partition aws-us-gov does not match the current partition \
                 {PARTITION}"
            ),
        ),
        (
            "a dataset of another Region",
            REGION,
            dataset_arn(PARTITION, "ap-southeast-2"),
            format!("Resource ARN region ap-southeast-2 does not match the current region {REGION}"),
        ),
        (
            "a dataset of another Region, asked for in a third",
            "eu-west-1",
            dataset_arn(PARTITION, "sa-east-1"),
            "Resource ARN region sa-east-1 does not match the current region eu-west-1"
                .to_string(),
        ),
    ];

    for (case, region, identifier, expected) in rows {
        for operation in DATASET_OPERATIONS {
            let router = crate::harness::build_router();
            let request = request_for(operation, &identifier, region);
            let (status, body) =
                crate::harness::call_in_region(&router, region, operation, &request).await;
            assert_eq!(
                (status, error_type(&body).as_str()),
                (403, ACCESS_DENIED_SHAPE_ID),
                "case {case:?} ({operation}): expected HTTP 403 {ACCESS_DENIED_SHAPE_ID}, got \
                 {status} with {body}"
            );
            let stated = error_message(&body);
            assert_eq!(
                stated, expected,
                "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn that_refusal_reports_the_legacy_authorization_code_to_a_query_client() {
    // The same refusal as the table above, asked for by a query-compatible client: the class it
    // names in the body carries a legacy query code, and that is what such a client branches on.
    // The rows are the three operations, so none of them answers the class without its code.
    for operation in DATASET_OPERATIONS {
        let router = crate::harness::build_router();
        let identifier = dataset_arn("aws-cn", REGION);
        let request = request_for(operation, &identifier, REGION);
        let (status, headers, body) =
            crate::harness::call_in_query_mode(&router, operation, &request).await;
        assert_eq!(
            (status, error_type(&body).as_str()),
            (403, ACCESS_DENIED_SHAPE_ID),
            "case {operation:?}: expected HTTP 403 {ACCESS_DENIED_SHAPE_ID}, got {status} with \
             {body}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, ACCESS_DENIED_REPORT,
            "case {operation:?}: expected the legacy code {ACCESS_DENIED_REPORT:?}, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn an_identifier_of_this_endpoints_own_scope_is_served() {
    // The other side of the rule: the dataset of the Region the request is signed for is
    // reachable by both accepted forms of the identifier, so the refusal above is about the
    // scope the ARN names and not about naming one at all.
    for region in [REGION, "eu-west-1"] {
        for identifier in ["default".to_string(), dataset_arn(PARTITION, region)] {
            let router = crate::harness::build_router();
            let case = format!("{region} / {identifier}");
            let (status, body) = crate::harness::call_in_region(
                &router,
                region,
                "GetDataset",
                &json!({"DatasetIdentifier": identifier}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {body}"
            );
        }
    }
}
