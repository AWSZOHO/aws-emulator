// SPDX-License-Identifier: CC0-1.0

//! Amazon Inspector resolves an SBOM export's `s3Destination` bucket against Amazon S3
//! before it mints a report id.
//!
//! The rule under test: a create whose input names a resource of ANOTHER service resolves
//! that resource against the owning service before it persists anything, and answers its own
//! modelled client error — here HTTP 404 `ResourceNotFoundException`, which
//! `CreateSbomExport` binds (`smithy_query(query="operation", operation="CreateSbomExport")`:
//! errors include `ResourceNotFoundException` httpError 404) — when the owner reports it
//! absent, leaving no report behind. The requirement is the model's own:
//! `Destination$bucketName` is "the name of the Amazon S3 bucket to export findings to", and
//! an export into a bucket that is not there could never deliver an object, so a report id
//! minted for it is an id a client polls forever.
//!
//! Only EXISTENCE is resolved: that is the half the object store can answer for.
//!
//! This suite needs TWO services on one engine — Inspector reaches S3 through the in-process
//! callback, so a single-service router has no S3 to ask and the bucket a row names has to be
//! creatable — which is why it lives here rather than in the Inspector crate, exactly as
//! `logs_export_task_destination_bucket.rs` does for CloudWatch Logs. The Inspector crate's
//! own suites pin the other half: with no S3 to ask, the create is admitted rather than
//! refused on an assumption.
//!
//! The rows span what the rule generalises over: whether the bucket was ever created, the
//! bucket name's length (S3 documents 3..=63 characters) and form (hyphens, dots, digits), a
//! name that merely HAS an existing bucket's name as a prefix — so the resolution is
//! exact-name, not prefix, matching — the report format asked for, and which optional members
//! the request also carries (`keyPrefix`, `expectedBucketOwner`, `resourceFilterCriteria`).
//! The recorded single absent-bucket case is one row.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for. Its location constraint is the unspecified
/// one, so a `CreateBucket` for it carries no body.
const REGION: &str = "us-east-1";

/// The signing names the router routes these requests on.
/// Source: `smithy_query(query="service_info")` of each model — `sigv4Name`.
const INSPECTOR2_SIGNING_NAME: &str = "inspector2";
const S3_SIGNING_NAME: &str = "s3";

/// Where the two SBOM export operations this suite drives are bound.
/// Source: `smithy_query(query="operation", operation="CreateSbomExport,GetSbomExport")`.
const SBOM_CREATE_URI: &str = "/sbomexport/create";
const SBOM_GET_URI: &str = "/sbomexport/get";

/// A usable KMS key ARN, the form the required `Destination$kmsKeyArn` carries.
const KEY_ARN: &str = "arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// The wording the refusal carries, written out here rather than read from the service, so a
/// change to the implementation's own constant makes this assertion fail.
const BUCKET_MISSING_MESSAGE: &str =
    "Bucket not found, provide a bucket that exists in current region";

/// The modelled error a destination that does not resolve is refused under, and its status.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is not the subject here, so requests are unauthenticated; the credential scope
    // is still carried, because it is what names the Region.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_inspector2_inspector2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// The SigV4 header a request carries, naming the signing name the router routes on.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// One Amazon Inspector restJson1 call: its HTTP status, its `x-amzn-errortype` header and
/// its parsed body.
async fn inspector2(
    router: &MultiServiceRouter,
    path: &str,
    body: &Value,
) -> (u16, Option<String>, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header(
            "host",
            format!("{INSPECTOR2_SIGNING_NAME}.{REGION}.amazonaws.com"),
        )
        .header("content-type", "application/json")
        .header("authorization", authorization(INSPECTOR2_SIGNING_NAME))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, error_type, parsed)
}

/// `PUT /<bucket>` — S3's `CreateBucket`.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{bucket}"))
        .header("host", format!("{S3_SIGNING_NAME}.{REGION}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header("authorization", authorization(S3_SIGNING_NAME))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "setup: CreateBucket({bucket:?}) must succeed, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// `DELETE /<bucket>` — S3's `DeleteBucket`, for the check that the destination is resolved
/// against LIVE state rather than decided once.
async fn delete_bucket(router: &MultiServiceRouter, bucket: &str) {
    let request = http::Request::builder()
        .method("DELETE")
        .uri(format!("/{bucket}"))
        .header("host", format!("{S3_SIGNING_NAME}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(S3_SIGNING_NAME))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    assert!(
        status == 204 || status == 200,
        "setup: DeleteBucket({bucket:?}) must succeed, got {status} with {:?}",
        String::from_utf8_lossy(response.body())
    );
}

/// One row: the bucket the destination names, whether that bucket is created first, the
/// report the request asks for, and whether the create must be admitted.
struct Row {
    case: &'static str,
    create: bool,
    bucket: String,
    report_format: &'static str,
    key_prefix: Option<&'static str>,
    expected_bucket_owner: bool,
    filter_criteria: Option<Value>,
    accepted: bool,
}

/// A 63-character bucket name — the longest S3 documents ("Bucket names must be between 3
/// (min) and 63 (max) characters long", S3 bucket naming rules).
fn longest_bucket_name() -> String {
    let name = format!("inspector-sbom-destination-{}", "a".repeat(36));
    assert_eq!(name.len(), 63, "the longest-name row must be 63 characters");
    name
}

/// The bucket every row that resolves is pointed at, and the one the prefix row extends.
const EXISTING_BUCKET: &str = "inspector-sbom-reports";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bucket that exists, the destination's required members only",
            create: true,
            bucket: EXISTING_BUCKET.to_string(),
            report_format: "CYCLONEDX_1_4",
            key_prefix: None,
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: true,
        },
        Row {
            case: "a bucket that was never created",
            create: false,
            bucket: "inspector-sbom-ghost".to_string(),
            report_format: "CYCLONEDX_1_4",
            key_prefix: None,
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: false,
        },
        Row {
            // The shortest name S3's naming rules allow.
            case: "the shortest bucket name, created",
            create: true,
            bucket: "isc".to_string(),
            report_format: "SPDX_2_3",
            key_prefix: None,
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: true,
        },
        Row {
            case: "the shortest bucket name, never created",
            create: false,
            bucket: "isd".to_string(),
            report_format: "SPDX_2_3",
            key_prefix: None,
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: false,
        },
        Row {
            case: "the longest bucket name, created, every optional member sent",
            create: true,
            bucket: longest_bucket_name(),
            report_format: "SPDX_2_3",
            key_prefix: Some("exports/nightly"),
            expected_bucket_owner: true,
            // `ResourceStringComparison` admits EQUALS and NOT_EQUALS.
            // Source: `smithy_query(query="closure", operation="CreateSbomExport")`.
            filter_criteria: Some(json!({
                "resourceType": [{ "comparison": "EQUALS", "value": "AWS_EC2_INSTANCE" }],
            })),
            accepted: true,
        },
        Row {
            case: "a dotted, digit-bearing bucket name, created",
            create: true,
            bucket: "inspector.sbom.7.dots".to_string(),
            report_format: "CYCLONEDX_1_4",
            key_prefix: Some("p"),
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: true,
        },
        Row {
            case: "a dotted bucket name that was never created",
            create: false,
            bucket: "inspector.sbom.9.dots".to_string(),
            report_format: "CYCLONEDX_1_4",
            key_prefix: Some("p"),
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: false,
        },
        Row {
            // Resolution is exact-name: a name that merely STARTS WITH an existing bucket's
            // name is a different bucket.
            case: "a name that only has an existing bucket's name as its prefix",
            create: false,
            bucket: format!("{EXISTING_BUCKET}-extra"),
            report_format: "CYCLONEDX_1_4",
            key_prefix: None,
            expected_bucket_owner: false,
            filter_criteria: None,
            accepted: false,
        },
        Row {
            // The optional members say where the objects go, who must own the bucket and what
            // the report covers; none of them changes which bucket is resolved.
            case: "every optional member on a bucket that does not exist",
            create: false,
            bucket: "inspector-sbom-prefixed-ghost".to_string(),
            report_format: "SPDX_2_3",
            key_prefix: Some("data/"),
            expected_bucket_owner: true,
            filter_criteria: Some(json!({
                "ec2InstanceTags": [{ "comparison": "EQUALS", "key": "stage", "value": "prod" }],
            })),
            accepted: false,
        },
    ]
}

/// The `s3Destination` document a row sends.
fn destination(row: &Row) -> Value {
    let mut destination = json!({ "bucketName": row.bucket, "kmsKeyArn": KEY_ARN });
    if let Some(prefix) = row.key_prefix {
        destination["keyPrefix"] = json!(prefix);
    }
    if row.expected_bucket_owner {
        destination["expectedBucketOwner"] = json!(engine::emulator_account_id());
    }
    destination
}

/// The `CreateSbomExport` request a row sends.
fn create_request(row: &Row) -> Value {
    let mut request = json!({
        "reportFormat": row.report_format,
        "s3Destination": destination(row),
    });
    if let Some(criteria) = &row.filter_criteria {
        request["resourceFilterCriteria"] = criteria.clone();
    }
    request
}

/// `GetSbomExport` for one report id: the record the create left behind.
async fn get_sbom_export(router: &MultiServiceRouter, report_id: &str) -> (u16, Value) {
    let (status, _, body) =
        inspector2(router, SBOM_GET_URI, &json!({ "reportId": report_id })).await;
    (status, body)
}

#[tokio::test]
async fn an_sbom_export_is_created_only_for_a_bucket_s3_holds() {
    let router = build_emulator();
    // Every report id this run minted, with the destination document it was created for, so a
    // refused create can be shown to have recorded nothing and an accepted one to be readable
    // back exactly as it was created.
    let mut minted: Vec<(String, Value)> = Vec::new();

    for row in rows() {
        if row.create {
            create_bucket(&router, &row.bucket).await;
        }
        let request = create_request(&row);
        let (status, error_type, body) = inspector2(&router, SBOM_CREATE_URI, &request).await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: a bucket S3 holds must be accepted, got {status} / {body} \
                 ({error_type:?})",
                row.case
            );
            let report_id = body["reportId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: an accepted create answers a reportId, got {body}",
                        row.case
                    )
                })
                .to_string();

            // Round trip: the report is readable back under the id the create minted,
            // carrying the destination it was created for.
            let (read_status, read) = get_sbom_export(&router, &report_id).await;
            assert_eq!(
                read_status, 200,
                "case {:?}: GetSbomExport({report_id:?}) must report the created record, got \
                 {read_status} / {read}",
                row.case
            );
            assert_eq!(
                read["s3Destination"],
                destination(&row),
                "case {:?}: the read must report the destination the create recorded, got {read}",
                row.case
            );
            assert_eq!(
                read["format"].as_str(),
                Some(row.report_format),
                "case {:?}: the read must report the format the create recorded, got {read}",
                row.case
            );
            minted.push((report_id, destination(&row)));
        } else {
            assert_eq!(
                (status, error_type.as_deref()),
                (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
                "case {:?}: a bucket S3 does not hold must be refused {NOT_FOUND_STATUS} \
                 {RESOURCE_NOT_FOUND}, got {status} / {body} ({error_type:?})",
                row.case
            );
            assert_eq!(
                body["message"].as_str(),
                Some(BUCKET_MISSING_MESSAGE),
                "case {:?}: unexpected refusal wording, got {body}",
                row.case
            );
            assert!(
                body.get("reportId").is_none(),
                "case {:?}: a refused create mints no report id, got {body}",
                row.case
            );
            // A refused create persists nothing: every report this run minted is still
            // readable, unchanged, and none of them was created for this row's destination.
            for (report_id, created_for) in &minted {
                let (read_status, read) = get_sbom_export(&router, report_id).await;
                assert_eq!(
                    (read_status, &read["s3Destination"]),
                    (200, created_for),
                    "case {:?}: a refused create must leave {report_id:?} as it was, got \
                     {read_status} / {read}",
                    row.case
                );
            }
        }
    }
}

/// What decides the create is the bucket's existence at the instant of the call and nothing
/// about the request: the identical request is refused before the bucket is created, accepted
/// once it exists, and refused again once it is deleted.
#[tokio::test]
async fn the_identical_create_follows_the_buckets_existence() {
    let router = build_emulator();
    let bucket = "inspector-sbom-created-later";
    let request = json!({
        "reportFormat": "CYCLONEDX_1_4",
        "s3Destination": { "bucketName": bucket, "kmsKeyArn": KEY_ARN },
    });

    let (status, error_type, body) = inspector2(&router, SBOM_CREATE_URI, &request).await;
    assert_eq!(
        (status, error_type.as_deref(), body["message"].as_str()),
        (
            NOT_FOUND_STATUS,
            Some(RESOURCE_NOT_FOUND),
            Some(BUCKET_MISSING_MESSAGE)
        ),
        "before the bucket exists the create must be refused, got {status} / {body} \
         ({error_type:?})"
    );

    create_bucket(&router, bucket).await;
    let (status, error_type, body) = inspector2(&router, SBOM_CREATE_URI, &request).await;
    assert_eq!(
        status, 200,
        "once the bucket exists the identical create must succeed, got {status} / {body} \
         ({error_type:?})"
    );
    let report_id = body["reportId"]
        .as_str()
        .unwrap_or_else(|| panic!("the accepted create answers a reportId, got {body}"))
        .to_string();

    delete_bucket(&router, bucket).await;
    let (status, error_type, body) = inspector2(&router, SBOM_CREATE_URI, &request).await;
    assert_eq!(
        (status, error_type.as_deref(), body["message"].as_str()),
        (
            NOT_FOUND_STATUS,
            Some(RESOURCE_NOT_FOUND),
            Some(BUCKET_MISSING_MESSAGE)
        ),
        "once the bucket is gone the identical create must be refused again, got {status} / \
         {body} ({error_type:?})"
    );

    // The report the accepted create left behind is untouched by either refusal.
    let (read_status, read) = get_sbom_export(&router, &report_id).await;
    assert_eq!(
        (read_status, read["s3Destination"]["bucketName"].as_str()),
        (200, Some(bucket)),
        "the recorded report must still be readable against its bucket, got {read_status} / \
         {read}"
    );
}
