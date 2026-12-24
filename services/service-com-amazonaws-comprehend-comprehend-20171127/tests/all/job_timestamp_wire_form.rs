// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM every instant an analysis-job projection reports carries.
//!
//! THE RULE, asserted over a set of families, projections and clock readings rather
//! than over one response: a `Timestamp` member of this service is serialized over
//! `awsJson1_1` as epoch seconds carrying at most MILLISECONDS, whatever finer tick the
//! host clock the stored instant was read from offers. A member carrying the raw
//! sub-millisecond reading of a process clock is a shape no AWS response has, so a
//! strict date deserializer either rejects it or reads a different instant, and a
//! describe-and-wait loop that measures a job's duration against AWS mis-measures it
//! here.
//!
//! The rule is a property of the store's one reading of an instant
//! (`crate::state::reported_instant`), so the suite drives it through BOTH projections
//! of an analysis-job record — the family's `Describe*` and its `List*` — for every
//! family whose pair is implemented, over the sub-second ticks the resolution has to
//! drop. The response is read as the serializer WROTE it, not as a JSON parser
//! re-renders it, because the fraction's digits are the thing under test.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::{
    InputDataConfig, OutputDataConfig,
};
use service_com_amazonaws_comprehend_comprehend_20171127::state::{
    job_output_s3_uri, service_state, AnalysisJob, JobFamily,
};

use crate::comprehend_client::{
    json_target, Comprehend, JSON_CONTENT_TYPE, JSON_URI, REGION,
};

/// Far enough ahead that nothing the clock owes a SEEDED record falls due while the
/// suite runs, so the status and the instants a seeded job reports are the seeded ones.
const WELL_AFTER_THE_SUITE: Duration = Duration::from_secs(3_600);

/// The role every seeded job names, in the form the modelled `IamRoleArn` pattern
/// requires.
const DATA_ACCESS_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendRole";

/// The most fractional digits an epoch-seconds timestamp of this service may carry:
/// three, i.e. milliseconds.
const MAX_FRACTION_DIGITS: usize = 3;

/// One analysis-job family, as the model names the two operations that project a
/// persisted record.
struct Family {
    /// The family the record is keyed by in the store.
    family: JobFamily,
    /// The operation that reports ONE record.
    describe: &'static str,
    /// The output member `describe` reports the record under.
    properties: &'static str,
    /// The operation that enumerates the family's records.
    list: &'static str,
    /// The output member `list` reports its page under.
    properties_list: &'static str,
    /// The `LanguageCode` a record of this family carries, or `None` for a family
    /// whose properties shape models none (dominant-language detects the language,
    /// custom classification reads it from its classifier).
    language_code: Option<&'static str>,
}

/// Every family whose `Describe*`/`List*` pair projects an [`AnalysisJob`]. The rule
/// holds for each; the families whose operations are still stubs answer 501 and have
/// nothing to project.
const FAMILIES: &[Family] = &[
    Family {
        family: JobFamily::DominantLanguageDetection,
        describe: "DescribeDominantLanguageDetectionJob",
        properties: "DominantLanguageDetectionJobProperties",
        list: "ListDominantLanguageDetectionJobs",
        properties_list: "DominantLanguageDetectionJobPropertiesList",
        language_code: None,
    },
    Family {
        family: JobFamily::EntitiesDetection,
        describe: "DescribeEntitiesDetectionJob",
        properties: "EntitiesDetectionJobProperties",
        list: "ListEntitiesDetectionJobs",
        properties_list: "EntitiesDetectionJobPropertiesList",
        language_code: Some("en"),
    },
    Family {
        family: JobFamily::KeyPhrasesDetection,
        describe: "DescribeKeyPhrasesDetectionJob",
        properties: "KeyPhrasesDetectionJobProperties",
        list: "ListKeyPhrasesDetectionJobs",
        properties_list: "KeyPhrasesDetectionJobPropertiesList",
        language_code: Some("en"),
    },
    Family {
        family: JobFamily::PiiEntitiesDetection,
        describe: "DescribePiiEntitiesDetectionJob",
        properties: "PiiEntitiesDetectionJobProperties",
        list: "ListPiiEntitiesDetectionJobs",
        properties_list: "PiiEntitiesDetectionJobPropertiesList",
        language_code: Some("en"),
    },
    Family {
        family: JobFamily::SentimentDetection,
        describe: "DescribeSentimentDetectionJob",
        properties: "SentimentDetectionJobProperties",
        list: "ListSentimentDetectionJobs",
        properties_list: "SentimentDetectionJobPropertiesList",
        language_code: Some("en"),
    },
    Family {
        family: JobFamily::TargetedSentimentDetection,
        describe: "DescribeTargetedSentimentDetectionJob",
        properties: "TargetedSentimentDetectionJobProperties",
        list: "ListTargetedSentimentDetectionJobs",
        properties_list: "TargetedSentimentDetectionJobPropertiesList",
        language_code: Some("en"),
    },
    Family {
        family: JobFamily::DocumentClassification,
        describe: "DescribeDocumentClassificationJob",
        properties: "DocumentClassificationJobProperties",
        list: "ListDocumentClassificationJobs",
        properties_list: "DocumentClassificationJobPropertiesList",
        language_code: None,
    },
];

/// One clock reading a record can hold, as a sub-second offset from a whole second.
///
/// The rows differ along what the rule generalises over: where below a second the
/// stored instant sits and how fine the tick it carries is — none at all, whole
/// milliseconds, a tick finer than a millisecond, and the finest tick a second can hold.
struct Tick {
    case: &'static str,
    /// What the stored instant carries below its whole second.
    sub_second: Duration,
    /// The whole milliseconds that offset leaves, which is what a response reports.
    reported_millis: u32,
    /// The terminal status the seeded job holds — both a job that finished and one
    /// stopped before completion report an `EndTime`.
    job_status: &'static str,
}

const TICKS: &[Tick] = &[
    Tick {
        case: "on a whole second",
        sub_second: Duration::ZERO,
        reported_millis: 0,
        job_status: "COMPLETED",
    },
    Tick {
        case: "on a whole millisecond",
        sub_second: Duration::from_millis(250),
        reported_millis: 250,
        job_status: "COMPLETED",
    },
    Tick {
        case: "a microsecond past a millisecond",
        sub_second: Duration::from_micros(250_001),
        reported_millis: 250,
        job_status: "STOPPED",
    },
    Tick {
        case: "a nanosecond past a millisecond",
        sub_second: Duration::from_nanos(250_000_001),
        reported_millis: 250,
        job_status: "COMPLETED",
    },
    Tick {
        case: "the finest tick below the next second",
        sub_second: Duration::from_nanos(999_999_999),
        reported_millis: 999,
        job_status: "STOPPED",
    },
];

/// How long after submission a seeded job ended. Carries a sub-millisecond tick of its
/// own, so `EndTime` exercises the resolution rather than inheriting `SubmitTime`'s.
const RAN_FOR: Duration = Duration::from_nanos(1_234_567_891);

/// A fixed instant in the past, on a whole second, every seeded instant is laid out
/// from — so the suite asserts on instants it chose rather than on the host clock.
fn base_second() -> SystemTime {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs();
    UNIX_EPOCH + Duration::from_secs(seconds - 3_600)
}

/// `at` as whole milliseconds since the epoch — the value a response reports it as.
fn epoch_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .expect("the instant is after the epoch")
            .as_millis(),
    )
    .expect("the instant fits in epoch milliseconds")
}

/// Seed one terminal job of `family`, submitted at `submitted_at` and ended
/// `RAN_FOR` later, and hand back its `JobId`.
///
/// Seeded through `state::service_state`, exactly as a handler reaches the store, so
/// the record each call below reads is the one a submission would have left — with the
/// one difference the suite needs: the instants are CHOSEN, so what a response reports
/// can be compared against them. The due instants are pushed past the suite, so the
/// seeded status and `EndTime` do not move while it runs.
fn seed_job(
    comprehend: &Comprehend,
    family: &Family,
    submitted_at: SystemTime,
    job_status: &str,
    language_code: Option<&str>,
) -> String {
    let state = service_state(&**comprehend.engine())
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let (seq, job_id) = store.mint_job_id(submitted_at);
    let job_arn = ::emulator_server::emulator_arn(
        "comprehend",
        REGION,
        &format!("{}/{job_id}", family.family.arn_resource_type()),
    );
    let submitted_uri = "s3://timestamp-form-bucket/output/";
    store.insert_analysis_job(
        family.family,
        AnalysisJob {
            seq,
            job_id: job_id.clone(),
            job_arn,
            job_name: Some(format!("timestamp-form-{seq}")),
            job_status: job_status.to_string(),
            message: None,
            submit_time: submitted_at,
            end_time: Some(submitted_at + RAN_FOR),
            in_progress_due_at: SystemTime::now() + WELL_AFTER_THE_SUITE,
            terminal_due_at: SystemTime::now() + WELL_AFTER_THE_SUITE,
            stopped_due_at: None,
            terminal_outcome: None,
            input_data_config: InputDataConfig {
                s3_uri: "s3://timestamp-form-bucket/input/".to_string(),
                ..InputDataConfig::default()
            },
            output_data_config: OutputDataConfig {
                s3_uri: job_output_s3_uri(submitted_uri, family.family, &job_id),
                ..OutputDataConfig::default()
            },
            language_code: language_code.map(str::to_string),
            data_access_role_arn: DATA_ACCESS_ROLE_ARN.to_string(),
            volume_kms_key_id: None,
            vpc_config: None,
            tags: Vec::new(),
            client_request_token: None,
            mode: None,
            redaction_config: None,
            entity_recognizer_arn: None,
            flywheel_arn: None,
            document_classifier_arn: None,
            request_digest: format!("timestamp-form-{seq}"),
        },
    );
    job_id
}

/// Call `operation` with `body` and hand back the response body EXACTLY as the
/// serializer wrote it, so a number's own digits can be read.
async fn raw_call(comprehend: &Comprehend, operation: &str, body: &Value) -> String {
    let response = comprehend
        .framed(
            JSON_URI,
            ::bytes::Bytes::from(serde_json::to_vec(body).expect("the request body serializes")),
            &[
                ("content-type", JSON_CONTENT_TYPE),
                ("x-amz-target", &json_target(operation)),
            ],
        )
        .await;
    let status = response.status().as_u16();
    let text = String::from_utf8(response.body().as_ref().to_vec())
        .expect("the response body is UTF-8 JSON");
    assert_eq!(status, 200, "{operation}: expected 200, got {status}: {text}");
    text
}

/// The text `member` is written as in `body`, taken from the serialized response rather
/// than from a re-rendering of it: everything after the member's key up to the end of
/// the value.
fn written_value<'a>(body: &'a str, member: &str) -> Option<&'a str> {
    let key = format!("\"{member}\":");
    let start = body.find(&key)? + key.len();
    let rest = &body[start..];
    let end = rest.find([',', '}', ']']).unwrap_or(rest.len());
    Some(rest[..end].trim())
}

/// Assert that the value `member` is written as in `body` is an epoch-seconds timestamp
/// of `expected_millis`, carrying no finer resolution than a millisecond.
fn assert_reported_at_milliseconds(case: &str, body: &str, member: &str, expected_millis: i64) {
    let written = written_value(body, member)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {body}"));
    let fraction_digits = written
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    assert!(
        fraction_digits <= MAX_FRACTION_DIGITS,
        "case {case:?}: expected {member} to carry at most {MAX_FRACTION_DIGITS} fractional \
         digits, got {written:?}"
    );
    let seconds: f64 = written
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected {member} as a number, got {written:?}"));
    let reported_millis = (seconds * 1_000.0).round() as i64;
    assert_eq!(
        reported_millis, expected_millis,
        "case {case:?}: expected {member} to report {expected_millis} epoch milliseconds, got \
         {written:?}"
    );
}

/// RULE: a `Describe*DetectionJob` reports `SubmitTime` and `EndTime` as epoch seconds
/// carrying at most milliseconds — the instant's own whole milliseconds, truncated
/// rather than rounded — whatever finer tick the stored instant holds.
#[tokio::test]
async fn a_described_job_reports_its_instants_at_millisecond_resolution() {
    let comprehend = Comprehend::new();
    let base = base_second();

    for family in FAMILIES {
        for tick in TICKS {
            let submitted_at = base + tick.sub_second;
            let job_id = seed_job(
                &comprehend,
                family,
                submitted_at,
                tick.job_status,
                family.language_code,
            );
            let case = format!("{}/{}", family.describe, tick.case);
            let body = raw_call(&comprehend, family.describe, &json!({ "JobId": job_id })).await;
            let properties = written_properties(&body, family.properties, &case);

            let expected_submit = epoch_millis(base) + i64::from(tick.reported_millis);
            assert_reported_at_milliseconds(&case, properties, "SubmitTime", expected_submit);
            assert_reported_at_milliseconds(
                &case,
                properties,
                "EndTime",
                epoch_millis(submitted_at + RAN_FOR),
            );
        }
    }
}

/// RULE: the family's `List*DetectionJobs` reports the SAME instants in the same form —
/// the two projections of a record share one reading of a stored instant, so neither
/// can report a resolution the other does not.
#[tokio::test]
async fn a_listed_job_reports_the_same_instants_as_its_describe() {
    let comprehend = Comprehend::new();
    let base = base_second();

    for family in FAMILIES {
        let mut expected = Vec::new();
        for tick in TICKS {
            let submitted_at = base + tick.sub_second;
            let job_id = seed_job(
                &comprehend,
                family,
                submitted_at,
                tick.job_status,
                family.language_code,
            );
            expected.push((tick, job_id, submitted_at));
        }

        let listing = comprehend.ok(family.list, &json!({})).await;
        let page = listing[family.properties_list]
            .as_array()
            .unwrap_or_else(|| panic!("expected a {}, got {listing}", family.properties_list));
        assert_eq!(
            page.len(),
            TICKS.len(),
            "case {:?}: expected every seeded record on the page, got {listing}",
            family.list
        );

        // The page is read from the serialized answer, so each record's members are
        // matched by the `JobId` written beside them.
        let body = raw_call(&comprehend, family.list, &json!({})).await;
        for (tick, job_id, submitted_at) in &expected {
            let case = format!("{}/{}", family.list, tick.case);
            let record = written_record(&body, job_id, &case);
            let expected_submit = epoch_millis(base) + i64::from(tick.reported_millis);
            assert_reported_at_milliseconds(&case, record, "SubmitTime", expected_submit);
            assert_reported_at_milliseconds(
                &case,
                record,
                "EndTime",
                epoch_millis(*submitted_at + RAN_FOR),
            );
        }
    }
}

/// The serialized text of the single properties object `member` carries, so the members
/// read out of it are that object's own.
fn written_properties<'a>(body: &'a str, member: &str, case: &str) -> &'a str {
    let key = format!("\"{member}\":");
    let start = body
        .find(&key)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {body}"))
        + key.len();
    &body[start..]
}

/// The serialized text of the listed record carrying `job_id`, from that record's
/// `JobId` to the end of the page — the members read out of it are the ones written
/// after it, which is where its own timestamps are.
fn written_record<'a>(body: &'a str, job_id: &str, case: &str) -> &'a str {
    let key = format!("\"JobId\":\"{job_id}\"");
    let start = body
        .find(&key)
        .unwrap_or_else(|| panic!("case {case:?}: expected the record for {job_id}, got {body}"));
    &body[start..]
}
