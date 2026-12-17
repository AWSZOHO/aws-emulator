// SPDX-License-Identifier: CC0-1.0

//! The in-process emulator a unit test of this crate drives: the production
//! `MultiServiceRouter` with this service mounted on one shared engine, and the
//! request forms a case sends through it.
//!
//! One harness for every unit test of this crate, so no two of them mount the
//! service differently or read an answer differently. A case dispatches a real
//! `restJson1` request, so what it pins is the HTTP behaviour and the response
//! BODY rather than a handler called directly.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// One emulator: the production router with this service mounted on a shared
/// engine.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    emulator_on(engine)
}

/// The same emulator, on an engine the case already holds — which is how a case
/// seeds the store a request then reads, for state no operation of this service
/// creates.
pub(crate) fn emulator_on(engine: Arc<::engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // Signatures are the emulator core's business, not this service's; off here
    // so a case asserts the service's behaviour rather than its signing.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// A finding reporting Macie's analysis of ONE object of a bucket, as a case
/// writes it into a store: the object `object_key` of `bucket_name`, with the
/// `ClassificationResultStatus$code` the result records, the occurrences of
/// sensitive data it found, and what produced it (`originType`). An object
/// analysed twice is two of these, the later one superseding the earlier.
///
/// `object_key` of `None` is a result that names no object; to report something
/// about the bucket that analysed no object at all, as a policy finding does,
/// use [`bucket_report_finding`].
pub(crate) fn analysis_finding(
    id: &str,
    bucket_name: &str,
    object_key: Option<&str>,
    status_code: Option<&str>,
    detections: i64,
    origin_type: Option<&str>,
) -> crate::ops::types::Finding {
    crate::ops::types::Finding {
        classification_details: Some(crate::ops::types::ClassificationDetails {
            origin_type: origin_type.map(str::to_string),
            result: Some(crate::ops::types::ClassificationResult {
                sensitive_data: Some(vec![crate::ops::types::SensitiveDataItem {
                    total_count: Some(detections),
                    ..crate::ops::types::SensitiveDataItem::default()
                }]),
                status: status_code.map(|code| crate::ops::types::ClassificationResultStatus {
                    code: Some(code.to_string()),
                    reason: None,
                }),
                ..crate::ops::types::ClassificationResult::default()
            }),
            ..crate::ops::types::ClassificationDetails::default()
        }),
        ..bucket_report_finding(id, bucket_name, object_key)
    }
}

/// What one analysis result reports as detected in an object: the data
/// identifiers that detected sensitive data in it, each with the occurrences it
/// counted. A managed data identifier is named by the type of sensitive data it
/// detects (`DefaultDetection$type`), a custom one by the ARN and the name the
/// result records for it (`CustomDetection$arn`, `$name`).
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Detected<'a> {
    /// `(type, occurrences)` per managed data identifier, each reported as its
    /// own category of sensitive data, the way an analysis result carries them.
    pub(crate) managed: &'a [(&'a str, i64)],
    /// `(arn, name, occurrences)` per custom data identifier, either of whose
    /// names the result may leave out.
    pub(crate) custom: &'a [(Option<&'a str>, Option<&'a str>, i64)],
}

/// A finding reporting Macie's analysis of ONE object of a bucket in which
/// `detected` was found: the same report [`analysis_finding`] writes, with the
/// occurrences broken down by the data identifier that detected them.
pub(crate) fn detection_finding(
    id: &str,
    bucket_name: &str,
    object_key: Option<&str>,
    status_code: Option<&str>,
    detected: Detected<'_>,
    origin_type: Option<&str>,
) -> crate::ops::types::Finding {
    let sensitive_data: Vec<crate::ops::types::SensitiveDataItem> = detected
        .managed
        .iter()
        .map(|(data_type, count)| crate::ops::types::SensitiveDataItem {
            category: None,
            detections: Some(vec![crate::ops::types::DefaultDetection {
                count: Some(*count),
                occurrences: None,
                r#type: Some((*data_type).to_string()),
            }]),
            total_count: Some(*count),
        })
        .collect();
    let custom_detections: Vec<crate::ops::types::CustomDetection> = detected
        .custom
        .iter()
        .map(|(arn, name, count)| crate::ops::types::CustomDetection {
            arn: arn.map(str::to_string),
            count: Some(*count),
            name: name.map(str::to_string),
            occurrences: None,
        })
        .collect();
    let custom_total: i64 = detected.custom.iter().map(|(_, _, count)| *count).sum();
    crate::ops::types::Finding {
        classification_details: Some(crate::ops::types::ClassificationDetails {
            origin_type: origin_type.map(str::to_string),
            result: Some(crate::ops::types::ClassificationResult {
                sensitive_data: (!sensitive_data.is_empty()).then_some(sensitive_data),
                custom_data_identifiers: (!custom_detections.is_empty()).then_some(
                    crate::ops::types::CustomDataIdentifiers {
                        detections: Some(custom_detections),
                        total_count: Some(custom_total),
                    },
                ),
                status: status_code.map(|code| crate::ops::types::ClassificationResultStatus {
                    code: Some(code.to_string()),
                    reason: None,
                }),
                ..crate::ops::types::ClassificationResult::default()
            }),
            ..crate::ops::types::ClassificationDetails::default()
        }),
        ..bucket_report_finding(id, bucket_name, object_key)
    }
}

/// A finding reporting something about the bucket `bucket_name` that analysed
/// no object — what `Finding$classificationDetails` is null for.
pub(crate) fn bucket_report_finding(
    id: &str,
    bucket_name: &str,
    object_key: Option<&str>,
) -> crate::ops::types::Finding {
    crate::ops::types::Finding {
        id: Some(id.to_string()),
        resources_affected: Some(crate::ops::types::ResourcesAffected {
            s3_bucket: Some(crate::ops::types::S3Bucket {
                name: Some(bucket_name.to_string()),
                ..crate::ops::types::S3Bucket::default()
            }),
            s3_object: object_key.map(|key| crate::ops::types::S3Object {
                key: Some(key.to_string()),
                ..crate::ops::types::S3Object::default()
            }),
        }),
        ..crate::ops::types::Finding::default()
    }
}

/// That finding as the store holds it: in `region`, reported at `at`.
pub(crate) fn held_finding(
    region: &str,
    at: std::time::SystemTime,
    finding: crate::ops::types::Finding,
) -> crate::state::StoredFinding {
    crate::state::StoredFinding {
        region: region.to_string(),
        created_at: at,
        finding,
    }
}

/// A buffered `restJson1` request whose SigV4 credential scope names `region`
/// and this service's signing name, which is how a request names both.
fn request(region: &str, method: &str, uri: &str, body: &str) -> ::http::Request<::bytes::Bytes> {
    ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{region}/macie2/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/json")
        .body(::bytes::Bytes::from(body.to_owned()))
        .expect("the harness request is well formed")
}

/// Dispatch a call signed for `region` and read back its status and JSON body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> (u16, Value) {
    let response = router.dispatch(request(region, method, uri, body)).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|e| {
            panic!(
                "{method} {uri}: the body must be JSON ({e}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// `__type` as the restJson1 error envelope carries it, with any `shapeId#`
/// prefix dropped.
pub(crate) fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `message` as the restJson1 error envelope carries it.
pub(crate) fn error_message(body: &Value) -> &str {
    body["message"].as_str().unwrap_or_default()
}

/// One value as a URI segment or a query value: a Macie ARN carries both `:`
/// and `/`, and the tagging operations' `resourceArn` is a non-greedy
/// `@httpLabel`, so neither may travel raw. Every character outside the
/// unreserved set is escaped, which is what the one encoder this tree depends on
/// does for `NON_ALPHANUMERIC`.
pub(crate) fn encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// Enable Macie in `region`, requiring the documented 200.
pub(crate) async fn enable(router: &MultiServiceRouter, region: &str) {
    let (status, reply) = call(router, region, "POST", "/macie", "{}").await;
    assert_eq!(
        status, 200,
        "case {region:?}: EnableMacie must answer 200, got {status} with {reply:?}"
    );
}
