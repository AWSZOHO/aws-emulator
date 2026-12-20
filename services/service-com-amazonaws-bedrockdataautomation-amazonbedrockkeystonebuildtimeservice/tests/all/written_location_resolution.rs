// SPDX-License-Identifier: CC0-1.0

//! Whether the PLACE a submission of this service WRITES into is one the account's object
//! store holds — the one question BOTH of this service's submissions that carry such a
//! location put, asked here of each of them over the same wire.
//!
//! RULE. A member naming the place a job writes its results into is accepted when Amazon S3
//! holds the BUCKET that place names — the object under it is not there yet, so the bucket is
//! what has to be — and a submission naming one the store does not hold is refused `400`
//! `ValidationException` with the sentence that operation states, minting nothing. The
//! question is the same for every operation that asks it, so this service's two submissions
//! that name a written location —
//! `InvokeDataAutomationLibraryIngestionJob`'s `outputConfiguration.s3Uri` and
//! `InvokeBlueprintOptimizationAsync`'s `outputConfiguration.s3Object.s3Uri` — resolve a
//! location they both name ALIKE, whichever of them was handed it. Only the envelope differs:
//! each operation keeps its own fixed sentence.
//!
//! So every row below is submitted to both operations and their verdicts are compared, with
//! the object store mounted beside this service on one engine — the way the assembled
//! emulator runs them — and the buckets created through S3's own front door, so the answer is
//! grounded in what S3 holds rather than in anything this suite seeded. The rows span the
//! form of the written location (a bucket root, a root with a bare separator, a prefix, a key
//! nothing has written yet, a dotted bucket name) and the reasons a store holds no bucket for
//! it (a name nothing created, and names Amazon S3 holds no bucket under at all — which the
//! modelled `S3Uri` `@pattern` admits).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state::library_ingestion::INVALID_INGESTION_INPUT_MESSAGE;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state::s3_location::INVALID_S3_URI_MESSAGE;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The Region every case signs for, and the Region the buckets are created in. `us-east-1`,
/// so `CreateBucket` carries no location constraint.
const REGION: &str = "us-east-1";

/// A bucket the object store holds, created through S3's own front door.
const OUTPUT_BUCKET: &str = "bda-written-output";

/// A second held bucket, named with the periods an Amazon S3 bucket name may carry.
const DOTTED_BUCKET: &str = "bda.written.west";

/// The sample objects an optimization submission reads, staged under [`OUTPUT_BUCKET`] so no
/// row is refused for a location it READS.
const SAMPLE_ASSET_KEY: &str = "samples/asset.pdf";

/// The ground truth beside [`SAMPLE_ASSET_KEY`].
const SAMPLE_TRUTH_KEY: &str = "samples/truth.json";

/// Bytes for a staged sample: a submission names the object, no row reads it.
const SAMPLE_BYTES: &[u8] = b"a staged sample";

/// This service, with Amazon S3 beside it on the same engine when `with_object_store`.
fn emulator(with_object_store: bool) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    if with_object_store {
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
    }
    router
}

/// A SigV4 `Authorization` header for `signing_name`: the route key is resolved from it.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// One request against this service's restJson1 wire, answered as (status, decoded body).
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization("bedrock"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// `PUT /<bucket>` against the emulator's S3 front door — `CreateBucket`, so the bucket a row
/// names is one the object store itself holds.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{bucket}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(Bytes::new())
        .expect("a valid S3 request");
    let status = router.dispatch(request).await.status().as_u16();
    assert_eq!(
        status, 200,
        "bucket {bucket:?}: expected CreateBucket 200, got {status}"
    );
}

/// `PUT /<bucket>/<key>` against the same front door — `PutObject`, staging a sample the way a
/// caller would have uploaded it before submitting.
async fn put_object(router: &MultiServiceRouter, bucket: &str, key: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{bucket}/{key}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(Bytes::from_static(SAMPLE_BYTES))
        .expect("a valid S3 request");
    let status = router.dispatch(request).await.status().as_u16();
    assert_eq!(
        status, 200,
        "object {key:?} in {bucket:?}: expected PutObject 200, got {status}"
    );
}

/// `CreateDataAutomationLibrary` (`PUT /data-automation-libraries/`); returns the ARN.
async fn create_library(router: &MultiServiceRouter, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name }),
    )
    .await;
    assert_eq!(
        status, 201,
        "seed {name:?}: expected CreateDataAutomationLibrary 201, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", name)
}

/// `CreateBlueprint` (`PUT /blueprints/`); returns the `blueprintArn` an optimization
/// submission references.
async fn create_blueprint(router: &MultiServiceRouter, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/blueprints/",
        &json!({
            "blueprintName": name,
            "type": "DOCUMENT",
            "schema": r#"{"class":"invoice"}"#,
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "seed {name:?}: expected CreateBlueprint 201, got {status} with {payload:?}"
    );
    let blueprint = payload
        .get("blueprint")
        .cloned()
        .unwrap_or_else(|| panic!("seed {name:?} returned no blueprint in {payload:?}"));
    string_at(&blueprint, "blueprintArn", name)
}

/// A data-automation profile ARN inside the modelled `DataAutomationProfileArn` pattern this
/// service resolves, so no row is refused for its profile.
fn profile_arn() -> String {
    format!("arn:aws:bedrock:{REGION}:000000000000:data-automation-profile/us.data-automation-v1")
}

/// The ingestion-job collection's path for one library, as the modelled `@http` URIs bind it.
fn jobs_uri(library_arn: &str) -> String {
    format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(library_arn)
    )
}

/// Which of this service's two submissions a row is handed to.
#[derive(Clone, Copy, Debug)]
enum Submission {
    /// `InvokeDataAutomationLibraryIngestionJob`, whose `outputConfiguration.s3Uri` is the
    /// place the ingestion job writes.
    Ingestion,
    /// `InvokeBlueprintOptimizationAsync`, whose `outputConfiguration.s3Object.s3Uri` is the
    /// place the optimization job writes.
    Optimization,
}

/// Both of them, so every row is asserted of each.
const SUBMISSIONS: [Submission; 2] = [Submission::Ingestion, Submission::Optimization];

impl Submission {
    /// The status this submission answers when its written location is one the store holds —
    /// each operation's own modelled success code.
    fn accepted_status(self) -> u16 {
        match self {
            Self::Ingestion => 201,
            Self::Optimization => 200,
        }
    }

    /// The fixed sentence this operation refuses an unusable S3 location with.
    fn refusal_sentence(self) -> &'static str {
        match self {
            Self::Ingestion => INVALID_INGESTION_INPUT_MESSAGE,
            Self::Optimization => INVALID_S3_URI_MESSAGE,
        }
    }
}

/// What one submission resolved: the request's answer, plus the identifier a minted job reads
/// back under.
struct Answer {
    status: u16,
    payload: Value,
    job: Option<String>,
}

/// Submit `written` as the place the job writes, through whichever operation `submission`
/// names, leaving every OTHER location it carries one the store holds.
async fn submit(
    router: &MultiServiceRouter,
    submission: Submission,
    seeds: &Seeds,
    written: &str,
) -> Answer {
    let (status, payload) = match submission {
        Submission::Ingestion => {
            call(
                router,
                "PUT",
                &jobs_uri(&seeds.library_arn),
                &json!({
                    "entityType": "VOCABULARY",
                    "operationType": "UPSERT",
                    "inputConfiguration": {
                        "inlinePayload": {
                            "upsertEntitiesInfo": [{
                                "vocabulary": {
                                    "entityId": "acme-term",
                                    "language": "EN",
                                    "phrases": [{ "text": "acme" }],
                                },
                            }],
                        },
                    },
                    "outputConfiguration": { "s3Uri": written },
                }),
            )
            .await
        }
        Submission::Optimization => {
            call(
                router,
                "POST",
                "/invokeBlueprintOptimizationAsync",
                &json!({
                    "blueprint": { "blueprintArn": seeds.blueprint_arn },
                    "samples": [{
                        "assetS3Object": { "s3Uri": seeds.sample_asset },
                        "groundTruthS3Object": { "s3Uri": seeds.sample_truth },
                    }],
                    "outputConfiguration": { "s3Object": { "s3Uri": written } },
                    "dataAutomationProfileArn": profile_arn(),
                }),
            )
            .await
        }
    };
    let member = match submission {
        Submission::Ingestion => "jobArn",
        Submission::Optimization => "invocationArn",
    };
    let job = payload
        .get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string);
    Answer {
        status,
        payload,
        job,
    }
}

/// Read one accepted job back through the operation that reports it, so an accepted
/// submission really minted something.
async fn read_back(
    router: &MultiServiceRouter,
    submission: Submission,
    seeds: &Seeds,
    job: &str,
    case: &str,
) {
    let uri = match submission {
        Submission::Ingestion => format!(
            "/data-automation-libraries/{}/library-ingestion-jobs/{}",
            encode_label(&seeds.library_arn),
            encode_label(job)
        ),
        Submission::Optimization => {
            format!("/getBlueprintOptimizationStatus/{}", encode_label(job))
        }
    };
    let (status, payload) = call(router, "POST", &uri, &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the accepted submission's job must read back, got {status} with \
         {payload:?}"
    );
}

/// The resources every row's submission references: a library for the ingestion job, a
/// blueprint and its staged samples for the optimization one.
struct Seeds {
    library_arn: String,
    blueprint_arn: String,
    sample_asset: String,
    sample_truth: String,
}

/// Create those resources on `router`, staging the samples only where a store holds them.
async fn seed(router: &MultiServiceRouter, name: &str, with_object_store: bool) -> Seeds {
    if with_object_store {
        for bucket in [OUTPUT_BUCKET, DOTTED_BUCKET] {
            create_bucket(router, bucket).await;
        }
        for key in [SAMPLE_ASSET_KEY, SAMPLE_TRUTH_KEY] {
            put_object(router, OUTPUT_BUCKET, key).await;
        }
    }
    Seeds {
        library_arn: create_library(router, &format!("{name}-library")).await,
        blueprint_arn: create_blueprint(router, &format!("{name}-blueprint")).await,
        sample_asset: format!("s3://{OUTPUT_BUCKET}/{SAMPLE_ASSET_KEY}"),
        sample_truth: format!("s3://{OUTPUT_BUCKET}/{SAMPLE_TRUTH_KEY}"),
    }
}

/// One row: the case, the written location, and whether the object store holds its bucket.
fn written_locations() -> Vec<(&'static str, String, bool)> {
    vec![
        (
            "a held bucket's root",
            format!("s3://{OUTPUT_BUCKET}"),
            true,
        ),
        (
            "a held bucket's root with a bare separator",
            format!("s3://{OUTPUT_BUCKET}/"),
            true,
        ),
        (
            "a prefix under a held bucket",
            format!("s3://{OUTPUT_BUCKET}/library/output/"),
            true,
        ),
        (
            "a key under a held bucket nothing has written yet",
            format!("s3://{OUTPUT_BUCKET}/library/output/run-1.json"),
            true,
        ),
        (
            "a prefix under a held bucket whose name carries periods",
            format!("s3://{DOTTED_BUCKET}/library/output/"),
            true,
        ),
        (
            "a bucket nothing created, with a prefix under it",
            "s3://bda-written-absent/library/output/".to_string(),
            false,
        ),
        (
            "a bucket nothing created, named at its root",
            "s3://bda-written-absent-root".to_string(),
            false,
        ),
        // The rows the modelled `@pattern` admits while Amazon S3 holds no bucket under such a
        // name at all, so there is nothing for any store to hold: two adjacent periods, a name
        // written as an IP address, and a reserved prefix.
        (
            "two adjacent periods in the bucket name",
            "s3://bda..written/library/output/".to_string(),
            false,
        ),
        (
            "a bucket name written as an IP address",
            "s3://192.168.5.4/library/output/".to_string(),
            false,
        ),
        (
            "the reserved xn-- bucket prefix",
            "s3://xn--bda-written/library/output/".to_string(),
            false,
        ),
    ]
}

/// RULE: both submissions that name a place the job WRITES resolve it the same way — accepted
/// when Amazon S3 holds that place's bucket, refused `400 ValidationException` with the
/// operation's own fixed sentence when it does not — and a refusal mints nothing.
#[tokio::test]
async fn both_submissions_resolve_the_place_they_write_alike() {
    let router = emulator(true);
    let seeds = seed(&router, "written-held", true).await;

    for (row, written, bucket_is_held) in written_locations() {
        let mut verdicts: Vec<(Submission, bool)> = Vec::new();
        for submission in SUBMISSIONS {
            let case = format!("{submission:?} writing into {row} ({written})");
            let answer = submit(&router, submission, &seeds, &written).await;
            if bucket_is_held {
                assert_eq!(
                    answer.status,
                    submission.accepted_status(),
                    "case {case:?}: the store holds that bucket, so expected HTTP {}, got {} \
                     with {:?}",
                    submission.accepted_status(),
                    answer.status,
                    answer.payload
                );
                let job = answer
                    .job
                    .clone()
                    .unwrap_or_else(|| panic!("case {case:?}: no job identifier in {:?}", answer.payload));
                read_back(&router, submission, &seeds, &job, &case).await;
            } else {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: the store holds no such bucket, so expected HTTP 400, got \
                     {} with {:?}",
                    answer.status, answer.payload
                );
                assert_eq!(
                    error_code(&answer.payload),
                    "ValidationException",
                    "case {case:?}: expected a ValidationException, got {:?}",
                    answer.payload
                );
                assert_eq!(
                    answer.payload.get("message").and_then(Value::as_str),
                    Some(submission.refusal_sentence()),
                    "case {case:?}: expected {:?}, got {:?}",
                    submission.refusal_sentence(),
                    answer.payload
                );
                assert!(
                    answer.job.is_none(),
                    "case {case:?}: a refusal mints nothing, got {:?}",
                    answer.payload
                );
            }
            verdicts.push((submission, answer.status != 400));
        }
        let [(first, first_admitted), (second, second_admitted)] = verdicts[..] else {
            panic!("case {row:?}: expected one verdict per submission, got {verdicts:?}")
        };
        assert_eq!(
            first_admitted, second_admitted,
            "case {row:?} ({written}): {first:?} and {second:?} must resolve the same written \
             location alike, got {first_admitted} and {second_admitted}"
        );
    }
}

/// RULE: the refusal is GROUNDED in what the object store ANSWERED, so an emulator with no
/// object store to ask establishes nothing about the place a job writes into and admits the
/// submission — both of the submissions that name such a place, since both put the one
/// question.
///
/// The rows differ along the form of the written location and the bucket name itself.
#[tokio::test]
async fn with_no_object_store_both_submissions_are_admitted() {
    let router = emulator(false);
    let seeds = seed(&router, "written-ungrounded", false).await;

    // (case, the written location)
    let rows: [(&str, &str); 3] = [
        (
            "a prefix under a bucket nothing can resolve",
            "s3://bda-written-unanswered/library/output/",
        ),
        (
            "the root of another bucket nothing can resolve",
            "s3://bda.written.unanswered",
        ),
        (
            "a key under a third bucket nothing can resolve",
            "s3://bda-written-unanswered-2/library/output/run-1.json",
        ),
    ];

    for (row, written) in rows {
        for submission in SUBMISSIONS {
            let case = format!("{submission:?} writing into {row} ({written})");
            let answer = submit(&router, submission, &seeds, written).await;
            assert_eq!(
                answer.status,
                submission.accepted_status(),
                "case {case:?}: nothing is established about that bucket with no store to ask, \
                 so expected HTTP {}, got {} with {:?}",
                submission.accepted_status(),
                answer.status,
                answer.payload
            );
        }
    }
}
