// SPDX-License-Identifier: CC0-1.0

//! The types and amounts of sensitive data one bucket's profile reports, end to
//! end over the wire: `ListResourceProfileDetections` beside the two reads of
//! the same analysis results it is derived from.
//!
//! Each case drives the production `MultiServiceRouter` through the harness
//! `macie_session_and_custom_data_identifiers` builds, so what is pinned is the
//! HTTP behaviour and the response BODIES rather than a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one
//! request:
//!
//! * the detections of a bucket are the types of sensitive data automated
//!   sensitive data discovery found in it — one per data identifier, carrying
//!   the occurrences of that type found across the bucket's objects — so they
//!   can never disagree with the occurrences the same bucket's profile counts
//!   (`GetResourceProfile`) or with the objects it reports
//!   (`ListResourceProfileArtifacts`);
//! * a custom data identifier the account HOLDS is named by its own id, name
//!   and ARN, the ones `GetCustomDataIdentifier` reports for it;
//! * the detections are reported a page at a time, capped by the `maxResults`
//!   the request asks for;
//! * a `resourceArn` that names no S3 bucket is refused 400, and a bucket Macie
//!   holds no profile for 404.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::macie_session_and_custom_data_identifiers::{
    call_in, emulator, enable_in, error_code, error_message,
};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// The operations' URIs, from their `@http` bindings.
const DETECTIONS_URI: &str = "/resource-profiles/detections";
const PROFILE_URI: &str = "/resource-profiles";
const ARTIFACTS_URI: &str = "/resource-profiles/artifacts";
const SAMPLE_URI: &str = "/findings/sample";
const IDENTIFIERS_URI: &str = "/custom-data-identifiers";

/// The bucket every sample finding of this service applies to.
const SAMPLE_BUCKET: &str = "amzn-s3-demo-bucket";

/// The custom data identifier a sample finding of the custom-identifier type
/// names.
const SAMPLE_IDENTIFIER_NAME: &str = "sample-custom-data-identifier";

/// The ARN of the S3 bucket `name`, as a request addresses one.
fn bucket_arn(name: &str) -> String {
    format!("arn:aws:s3:::{name}")
}

/// Create the sample findings of `finding_types`, requiring the documented 200.
async fn sample(router: &MultiServiceRouter, finding_types: &[&str], case: &str) {
    let body = serde_json::json!({ "findingTypes": finding_types }).to_string();
    let (status, reply) = call_in(router, REGION, "POST", SAMPLE_URI, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSampleFindings must answer 200, got {status} with {reply:?}"
    );
}

/// `GET /resource-profiles/detections` for `bucket_name`, with the page size the
/// case asks for and the page it resumes at.
async fn read_detections(
    router: &MultiServiceRouter,
    bucket_name: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut uri = format!("{DETECTIONS_URI}?resourceArn={}", bucket_arn(bucket_name));
    if let Some(value) = max_results {
        uri.push_str(&format!("&maxResults={value}"));
    }
    if let Some(value) = next_token {
        uri.push_str(&format!("&nextToken={value}"));
    }
    call_in(router, REGION, "GET", &uri, "").await
}

/// The detections of `bucket_name`, requiring the documented 200.
async fn detections_of(
    router: &MultiServiceRouter,
    bucket_name: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
    case: &str,
) -> Value {
    let (status, reply) = read_detections(router, bucket_name, max_results, next_token).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a bucket Macie holds a profile for must answer 200, got {status} with \
         {reply:?}"
    );
    reply
}

/// Each detection of `reply` as `(type, id, name, arn, count, suppressed)`.
type DetectionRow = (String, Value, Value, Value, i64, bool);

/// The detections of `reply`, each as that row.
fn detection_rows(reply: &Value, case: &str) -> Vec<DetectionRow> {
    let detections = reply["detections"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: detections must be an array, got {reply:?}"));
    detections
        .iter()
        .map(|detection| {
            (
                detection["type"].as_str().unwrap_or_default().to_string(),
                detection["id"].clone(),
                detection["name"].clone(),
                detection["arn"].clone(),
                detection["count"].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}: count must be a number, got {detection:?}")
                }),
                detection["suppressed"].as_bool().unwrap_or_else(|| {
                    panic!("case {case:?}: suppressed must be a boolean, got {detection:?}")
                }),
            )
        })
        .collect()
}

/// The detections a bucket reports are the types of sensitive data Macie found
/// in it, and their occurrences sum to the occurrences the same bucket's profile
/// counts — the two reads rest on the same analysis results, so neither can
/// report something the other does not.
///
/// The rows differ along what the rule generalises over: how many objects Macie
/// analysed, how many types one object's result reports, the same type found in
/// two objects, a custom data identifier beside the managed ones, and a report
/// that analyses no object at all.
#[tokio::test]
async fn a_bucket_reports_the_types_macie_found_and_their_occurrences() {
    /// What one set of sampled finding types must leave in the detections: the
    /// identifiers they name, in the order the read reports them.
    struct Row {
        case: &'static str,
        sampled: &'static [&'static str],
        identifiers: &'static [&'static str],
    }
    let rows: &[Row] = &[
        Row {
            case: "a policy finding alone, which analyses no object",
            sampled: &["Policy:IAMUser/S3BucketPublic"],
            identifiers: &[],
        },
        Row {
            case: "one object with one type of sensitive data",
            sampled: &["SensitiveData:S3Object/Financial"],
            identifiers: &["CREDIT_CARD_NUMBER"],
        },
        Row {
            case: "one object with two types",
            sampled: &["SensitiveData:S3Object/Multiple"],
            identifiers: &["CREDIT_CARD_NUMBER", "USA_SOCIAL_SECURITY_NUMBER"],
        },
        Row {
            case: "the same type found in two objects",
            sampled: &[
                "SensitiveData:S3Object/Financial",
                "SensitiveData:S3Object/Multiple",
            ],
            identifiers: &["CREDIT_CARD_NUMBER", "USA_SOCIAL_SECURITY_NUMBER"],
        },
        Row {
            case: "a custom data identifier beside the managed ones",
            sampled: &[
                "SensitiveData:S3Object/Credentials",
                "SensitiveData:S3Object/CustomIdentifier",
                "Policy:IAMUser/S3BucketPublic",
            ],
            identifiers: &[SAMPLE_IDENTIFIER_NAME, "AWS_CREDENTIALS"],
        },
    ];

    for row in rows {
        // One emulator per row, so each row's detections are its own results and
        // nothing else's.
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        sample(&router, row.sampled, row.case).await;

        let reply = detections_of(&router, SAMPLE_BUCKET, None, None, row.case).await;
        let reported = detection_rows(&reply, row.case);

        // Every detection names the identifier that detected the data: a
        // managed one by the type of sensitive data it detects, a custom one by
        // its name.
        let named: Vec<String> = reported
            .iter()
            .map(|(identifier_type, id, name, ..)| {
                let named = if identifier_type == "MANAGED" { id } else { name };
                named.as_str().unwrap_or_default().to_string()
            })
            .collect();
        assert_eq!(
            named, row.identifiers,
            "case {:?}: expected the detections of {:?}, got {reported:?}",
            row.case, row.identifiers
        );

        // The occurrences of every type sum to the occurrences the bucket's own
        // profile counts, because both are the same analysis results read two
        // ways.
        let counted: i64 = reported.iter().map(|(.., count, _)| *count).sum();
        let (status, profile) = call_in(
            &router,
            REGION,
            "GET",
            &format!("{PROFILE_URI}?resourceArn={}", bucket_arn(SAMPLE_BUCKET)),
            "",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: GetResourceProfile must answer 200, got {status} with {profile:?}",
            row.case
        );
        assert_eq!(
            profile["statistics"]["totalDetections"].as_i64(),
            Some(counted),
            "case {:?}: the detections must sum to the occurrences the profile counts, got \
             {profile:?} beside {reported:?}",
            row.case
        );

        // A bucket with detections has the objects they were found in, so the
        // third read of the plane agrees too.
        let (status, artifacts) = call_in(
            &router,
            REGION,
            "GET",
            &format!("{ARTIFACTS_URI}?resourceArn={}", bucket_arn(SAMPLE_BUCKET)),
            "",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: ListResourceProfileArtifacts must answer 200, got {status} with \
             {artifacts:?}",
            row.case
        );
        let analysed = artifacts["artifacts"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            analysed > 0,
            !reported.is_empty(),
            "case {:?}: a bucket reports types exactly when Macie analysed an object of it, got \
             {artifacts:?} beside {reported:?}",
            row.case
        );

        // A read changes nothing, so the same request answers the same thing
        // again.
        let again = detections_of(&router, SAMPLE_BUCKET, None, None, row.case).await;
        assert_eq!(
            again, reply,
            "case {:?}: a second read must report the same detections, got {again:?}",
            row.case
        );
    }
}

/// A detection of a custom data identifier this account holds names that
/// identifier's own id, name and ARN — the ones its own read reports — and the
/// detections are reported a page at a time, capped by the `maxResults` the
/// request asks for.
#[tokio::test]
async fn a_held_custom_identifier_is_named_as_its_own_read_names_it() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    let body = serde_json::json!({ "name": SAMPLE_IDENTIFIER_NAME, "regex": "[0-9]{3}" });
    let (status, created) = call_in(
        &router,
        REGION,
        "POST",
        IDENTIFIERS_URI,
        &body.to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateCustomDataIdentifier must answer 200, got {status} with {created:?}",
        "a held custom data identifier"
    );
    let id = created["customDataIdentifierId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create must report a customDataIdentifierId, got {created:?}"))
        .to_string();

    let (status, identifier) = call_in(
        &router,
        REGION,
        "GET",
        &format!("{IDENTIFIERS_URI}/{id}"),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: GetCustomDataIdentifier must answer 200, got {status} with {identifier:?}",
        "a held custom data identifier"
    );

    sample(
        &router,
        &[
            "SensitiveData:S3Object/CustomIdentifier",
            "SensitiveData:S3Object/Credentials",
            "SensitiveData:S3Object/Personal",
        ],
        "a held custom data identifier",
    )
    .await;

    let reply = detections_of(
        &router,
        SAMPLE_BUCKET,
        None,
        None,
        "a held custom data identifier",
    )
    .await;
    let reported = detection_rows(&reply, "a held custom data identifier");
    let custom = reported
        .first()
        .unwrap_or_else(|| panic!("the bucket must report the custom detection, got {reply:?}"));
    assert_eq!(
        (
            custom.0.as_str(),
            custom.1.as_str(),
            custom.2.as_str(),
            custom.3.as_str()
        ),
        (
            "CUSTOM",
            Some(id.as_str()),
            identifier["name"].as_str(),
            identifier["arn"].as_str()
        ),
        "case {:?}: a detection must name the identifier as its own read does, got {custom:?} \
         beside {identifier:?}",
        "a held custom data identifier"
    );

    // Three types were found, so a page of one is followed twice and a page of
    // three is the whole set.
    for (case, asked, pages) in [("one at a time", 1, 3), ("every type at once", 3, 1)] {
        let mut seen: Vec<DetectionRow> = Vec::new();
        let mut token: Option<String> = None;
        let mut taken = 0;
        loop {
            let page = detections_of(&router, SAMPLE_BUCKET, Some(asked), token.as_deref(), case)
                .await;
            let rows = detection_rows(&page, case);
            let cap = usize::try_from(asked).unwrap_or_default();
            assert!(
                rows.len() <= cap,
                "case {case:?}: a page reports at most {asked} detections, got {}",
                rows.len()
            );
            seen.extend(rows);
            taken += 1;
            token = page["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                taken <= pages,
                "case {case:?}: paging must end after {pages} page(s), got {taken}"
            );
        }
        assert_eq!(
            taken, pages,
            "case {case:?}: pages of {asked} must take {pages} page(s), got {taken}"
        );
        assert_eq!(
            seen, reported,
            "case {case:?}: the pages together must report every type the one page reported"
        );
    }
}

/// A `resourceArn` that names no S3 bucket is refused 400, and a bucket Macie
/// holds no profile for 404 — before and after anything was reported about any
/// bucket.
#[tokio::test]
async fn a_bucket_with_no_profile_has_no_detections_to_report() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    sample(&router, &["SensitiveData:S3Object/Financial"], "seeded").await;

    for (case, value) in [
        ("a value that is no ARN", "not-an-arn"),
        (
            "an ARN naming an object inside a bucket",
            "arn:aws:s3:::amzn-s3-demo-bucket/records.csv",
        ),
    ] {
        let (status, reply) = call_in(
            &router,
            REGION,
            "GET",
            &format!("{DETECTIONS_URI}?resourceArn={value}"),
            "",
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {reply:?}"
        );
        let message = error_message(&reply);
        let expected = format!("Invalid resource arn [{value}]");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    let (status, reply) = read_detections(&router, "records-archive", None, None).await;
    assert_eq!(
        status, 404,
        "case {:?}: expected 404, got {status} with {reply:?}",
        "a bucket Macie holds nothing about"
    );
    assert_eq!(
        error_code(&reply),
        "ResourceNotFoundException",
        "case {:?}: expected ResourceNotFoundException, got {reply:?}",
        "a bucket Macie holds nothing about"
    );
    let message = error_message(&reply);
    let expected = "The S3 bucket doesn't exist: records-archive";
    assert_eq!(
        message, expected,
        "case {:?}: expected {expected:?}, got {message:?}",
        "a bucket Macie holds nothing about"
    );
}
