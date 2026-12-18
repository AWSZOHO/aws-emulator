// SPDX-License-Identifier: CC0-1.0

//! Where an asynchronous analysis job says its output is.
//!
//! RULE: the `OutputDataConfig$S3Uri` an analysis job reports is the job's OWN output
//! location, never the URI its submission supplied. The member documents the
//! submitted URI as a prefix only — "the location is used as the prefix for the actual
//! location of the output file", the service "creates an output file in a directory
//! specific to the job", and the `S3Uri` field then "contains the location of the
//! output file, called `output.tar.gz`" — so the value is
//! `<submitted-prefix>/<account-id>-<job-type-code>-<JobId>/output/output.tar.gz` for
//! a family whose output is that one archive, and the job's output DIRECTORY
//! `<submitted-prefix>/<account-id>-<job-type-code>-<JobId>/output/` for a family
//! whose output is a file per analysed input file, which has no single output file to
//! name: the member documents that exception too — "for a PII entity detection job,
//! the output file is plain text, not a compressed archive. The output file name is
//! the same as the input file, with `.out` appended at the end". It
//! is a property of the JOB rather than of its outcome: resolved when the job is
//! created, it is the same value in every status the job reaches and in every
//! projection of the record, so a family's `List*DetectionJobs` page and its
//! `Describe*DetectionJob` answer agree member for member.
//!
//! So the suites below are TABLES over the analysis-job families × the forms a
//! submitted prefix takes (trailing slash, none, a nested prefix, the bucket root),
//! read back through each family's `List*DetectionJobs` and its `Describe*`, and over
//! the families once more for a job STOPPED before any run of it could finish.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only
// because every call below is awaited sequentially on a current-thread runtime with
// nothing in the background.
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::comprehend_client::{Comprehend, ACCOUNT_ID};

/// The bucket every submission reads its input from.
const INPUT_BUCKET: &str = "job-output-input";

/// The bucket every submission writes its output under — a different bucket from the
/// input's, so no row is refused for naming an output location under the input one.
const OUTPUT_BUCKET: &str = "job-output-results";

/// The role ARN a submission names; the modelled `IamRoleArn` form.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendRole";

/// A customer key on the output configuration, so each row also shows that resolving
/// the location leaves the REST of the submitted output configuration alone.
const OUTPUT_KMS_KEY: &str = "arn:aws:kms:eu-west-1:000000000000:key/1234-5678";

/// Longest a suite waits for the clock to owe a job the status a stop asked for. A
/// stopped job walks one phase span (`crate::state::STOPPING_SPAN`) to `STOPPED`;
/// this leaves ample head-room on a loaded machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How often a suite looks again while waiting for that status.
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// One asynchronous analysis-job family, as the model names its operations and shapes.
struct Family {
    start: &'static str,
    describe: &'static str,
    /// The output member `describe` reports the record under.
    properties: &'static str,
    stop: &'static str,
    /// The operation that enumerates this family's jobs and the member it reports its
    /// page under. `None` for a family whose `List*DetectionJobs` is still a scaffold
    /// stub (the PII family), which is read back through its `Describe*` alone.
    list: Option<(&'static str, &'static str)>,
    /// The job-type code AWS names this family's per-job output directory after,
    /// `<account-id>-<code>-<JobId>`: the fixed text of the location the family
    /// reports.
    analysis_type: &'static str,
    /// Does this family's request shape declare a `LanguageCode`? The
    /// dominant-language family's does not — the language is what that job detects.
    models_language_code: bool,
    /// The analysis `Mode` a submission must name, for the family whose request
    /// requires one (the PII family's `Mode` is `@required`); `None` for every other
    /// family, whose request models none.
    mode: Option<&'static str>,
    /// Is this family's output the one compressed archive `OutputDataConfig$S3Uri`
    /// documents, so the location it reports names that file? The PII family's is
    /// not: `PiiOutputDataConfig$S3Uri` documents its output as plain text named
    /// after each input file, so what that family reports is the output DIRECTORY.
    output_is_archive: bool,
}

/// Every family whose jobs this suite submits: the five the `List*` side covers, plus
/// the PII family, whose code is read back through its `Describe*` because its `List*`
/// is still a stub.
const FAMILIES: &[Family] = &[
    Family {
        start: "StartDominantLanguageDetectionJob",
        describe: "DescribeDominantLanguageDetectionJob",
        properties: "DominantLanguageDetectionJobProperties",
        stop: "StopDominantLanguageDetectionJob",
        list: Some((
            "ListDominantLanguageDetectionJobs",
            "DominantLanguageDetectionJobPropertiesList",
        )),
        analysis_type: "LANGUAGE",
        models_language_code: false,
        mode: None,
        output_is_archive: true,
    },
    Family {
        start: "StartEntitiesDetectionJob",
        describe: "DescribeEntitiesDetectionJob",
        properties: "EntitiesDetectionJobProperties",
        stop: "StopEntitiesDetectionJob",
        list: Some((
            "ListEntitiesDetectionJobs",
            "EntitiesDetectionJobPropertiesList",
        )),
        // Named after the named-entity recognition the job performs.
        analysis_type: "NER",
        models_language_code: true,
        mode: None,
        output_is_archive: true,
    },
    Family {
        start: "StartKeyPhrasesDetectionJob",
        describe: "DescribeKeyPhrasesDetectionJob",
        properties: "KeyPhrasesDetectionJobProperties",
        stop: "StopKeyPhrasesDetectionJob",
        list: Some((
            "ListKeyPhrasesDetectionJobs",
            "KeyPhrasesDetectionJobPropertiesList",
        )),
        analysis_type: "KP",
        models_language_code: true,
        mode: None,
        output_is_archive: true,
    },
    Family {
        start: "StartSentimentDetectionJob",
        describe: "DescribeSentimentDetectionJob",
        properties: "SentimentDetectionJobProperties",
        stop: "StopSentimentDetectionJob",
        list: Some((
            "ListSentimentDetectionJobs",
            "SentimentDetectionJobPropertiesList",
        )),
        analysis_type: "SENTIMENT",
        models_language_code: true,
        mode: None,
        output_is_archive: true,
    },
    Family {
        start: "StartTargetedSentimentDetectionJob",
        describe: "DescribeTargetedSentimentDetectionJob",
        properties: "TargetedSentimentDetectionJobProperties",
        stop: "StopTargetedSentimentDetectionJob",
        list: Some((
            "ListTargetedSentimentDetectionJobs",
            "TargetedSentimentDetectionJobPropertiesList",
        )),
        analysis_type: "TS",
        models_language_code: true,
        mode: None,
        output_is_archive: true,
    },
    Family {
        start: "StartPiiEntitiesDetectionJob",
        describe: "DescribePiiEntitiesDetectionJob",
        properties: "PiiEntitiesDetectionJobProperties",
        stop: "StopPiiEntitiesDetectionJob",
        list: None,
        analysis_type: "PII",
        models_language_code: true,
        mode: Some("ONLY_OFFSETS"),
        output_is_archive: false,
    },
];

/// The forms the submitted `OutputDataConfig$S3Uri` takes, each a prefix the location
/// the job reports is built under.
const OUTPUT_PREFIXES: &[(&str, &str)] = &[
    ("a prefix with a trailing slash", "out/"),
    ("a prefix without a trailing slash", "out"),
    ("a nested prefix", "deep/nested/out/"),
    ("the bucket root", ""),
];

/// The `OutputDataConfig$S3Uri` a job of `family` reports, given the `submitted` URI:
/// the prefix, the directory specific to the job, and — for a family whose output is
/// the one archive the member names — that file inside it.
fn expected_output_uri(submitted: &str, family: &Family, job_id: &str) -> String {
    let directory = format!(
        "{}/{ACCOUNT_ID}-{}-{job_id}/output/",
        submitted.trim_end_matches('/'),
        family.analysis_type,
    );
    if family.output_is_archive {
        format!("{directory}output.tar.gz")
    } else {
        directory
    }
}

/// A submission to `family` writing under `output_prefix` of [`OUTPUT_BUCKET`].
fn submission(family: &Family, job_name: &str, output_prefix: &str) -> Value {
    let mut body = json!({
        "JobName": job_name,
        "InputDataConfig": { "S3Uri": format!("s3://{INPUT_BUCKET}/in/") },
        "OutputDataConfig": {
            "S3Uri": format!("s3://{OUTPUT_BUCKET}/{output_prefix}"),
            "KmsKeyId": OUTPUT_KMS_KEY,
        },
        "DataAccessRoleArn": ROLE_ARN,
    });
    if family.models_language_code {
        body["LanguageCode"] = json!("en");
    }
    if let Some(mode) = family.mode {
        body["Mode"] = json!(mode);
    }
    body
}

/// Submit `body` to `family` and return the `JobId` it minted.
async fn start(comprehend: &Comprehend, family: &Family, case: &str, body: &Value) -> String {
    let output = comprehend.ok(family.start, body).await;
    output["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JobId, got {output}"))
        .to_string()
}

/// The properties `family`'s Describe reports for `job_id`.
async fn describe(comprehend: &Comprehend, family: &Family, job_id: &str) -> Value {
    comprehend
        .ok(family.describe, &json!({ "JobId": job_id }))
        .await[family.properties]
        .clone()
}

/// The element `family`'s `List*DetectionJobs` reports for `job_id`, walked through
/// the cursor so the record is found whatever page it lands on.
async fn listed(comprehend: &Comprehend, family: &Family, case: &str, job_id: &str) -> Value {
    let Some((list, properties_list)) = family.list else {
        panic!("case {case:?}: {} models no implemented List*", family.start);
    };
    let mut request = json!({});
    loop {
        let output = comprehend.ok(list, &request).await;
        let page = output[properties_list]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a {properties_list}, got {output}"));
        if let Some(record) = page
            .iter()
            .find(|record| record["JobId"].as_str() == Some(job_id))
        {
            return record.clone();
        }
        let next = output["NextToken"].as_str().map(str::to_string);
        let Some(next) = next else {
            panic!("case {case:?}: {job_id} is missing from {list}");
        };
        request["NextToken"] = json!(next);
    }
}

/// The output configuration `family` must report for the job `job_id` submitted with
/// `submitted`: the job's own location, and every other member as submitted.
fn expected_output_config(family: &Family, submitted: &Value, job_id: &str) -> Value {
    let mut expected = submitted.clone();
    expected["S3Uri"] = json!(expected_output_uri(
        submitted["S3Uri"].as_str().unwrap_or_default(),
        family,
        job_id,
    ));
    expected
}

#[tokio::test]
async fn a_job_reports_its_own_output_location_under_the_submitted_prefix() {
    let comprehend = Comprehend::new();

    for family in FAMILIES {
        for (prefix_case, output_prefix) in OUTPUT_PREFIXES {
            let case = format!("{}/{prefix_case}", family.start);
            let body = submission(family, "output-location-job", output_prefix);
            let job_id = start(&comprehend, family, &case, &body).await;
            let expected = expected_output_config(family, &body["OutputDataConfig"], &job_id);

            // The Describe projection of the record.
            let described = describe(&comprehend, family, &job_id).await;
            assert_eq!(
                described["OutputDataConfig"], expected,
                "case {case:?}: expected the job's own output location, got {described}"
            );

            // And the List projection of the SAME record, which must agree with it.
            let Some((list, _)) = family.list else {
                continue;
            };
            let record = listed(&comprehend, family, &case, &job_id).await;
            assert_eq!(
                record["OutputDataConfig"], expected,
                "case {case:?}: {list} must report the job's own output location, got {record}"
            );
            assert_eq!(
                record["OutputDataConfig"], described["OutputDataConfig"],
                "case {case:?}: {list} and {} must report one location, got {record} and \
                 {described}",
                family.describe
            );
        }
    }
}

#[tokio::test]
async fn the_location_names_the_output_archive_only_where_the_output_is_that_archive() {
    // The job-specific directory is the same for every family; what differs is
    // WHICH location inside it the member names. `OutputDataConfig$S3Uri` names "the
    // output file, called `output.tar.gz`" for a job whose output is that one
    // compressed archive, and the member states the exception —
    // `PiiOutputDataConfig$S3Uri` repeats it — that a PII entity detection job's
    // output is plain text "with `.out` appended" to each input file's name, so such
    // a job has no single output file to name and reports the directory itself.
    let comprehend = Comprehend::new();

    for family in FAMILIES {
        for (prefix_case, output_prefix) in OUTPUT_PREFIXES {
            let case = format!("{}/{prefix_case}", family.start);
            let body = submission(family, "output-form-job", output_prefix);
            let job_id = start(&comprehend, family, &case, &body).await;
            let described = describe(&comprehend, family, &job_id).await;
            let reported = described["OutputDataConfig"]["S3Uri"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an S3Uri, got {described}"))
                .to_string();

            let directory = format!("/{ACCOUNT_ID}-{}-{job_id}/output/", family.analysis_type);
            assert!(
                reported.contains(&directory),
                "case {case:?}: expected the job's own output directory {directory:?}, got \
                 {reported:?}"
            );
            let submitted = body["OutputDataConfig"]["S3Uri"].as_str().unwrap_or_default();
            assert!(
                reported.starts_with(submitted.trim_end_matches('/')),
                "case {case:?}: expected a location under the submitted prefix \
                 {submitted:?}, got {reported:?}"
            );
            if family.output_is_archive {
                assert!(
                    reported.ends_with("/output/output.tar.gz"),
                    "case {case:?}: expected the location to name the output archive, got \
                     {reported:?}"
                );
            } else {
                assert!(
                    reported.ends_with("/output/"),
                    "case {case:?}: expected the location to name the job's output \
                     directory and no file in it, got {reported:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_job_stopped_before_it_finished_reports_the_location_it_was_created_with() {
    // The output location is a property of the job, not of its outcome: a job
    // cancelled before any run of it could write anything reports the same location
    // it reported while it was still being processed.
    let comprehend = Comprehend::new();

    for family in FAMILIES {
        let case = family.start;
        let body = submission(family, "stopped-output-location-job", "results/");
        let job_id = start(&comprehend, family, case, &body).await;
        let expected = expected_output_config(family, &body["OutputDataConfig"], &job_id);

        let pending = describe(&comprehend, family, &job_id).await;
        assert_eq!(
            pending["OutputDataConfig"], expected,
            "case {case:?}: a job that is still {} must report its own output location, \
             got {pending}",
            pending["JobStatus"]
        );

        comprehend
            .ok(family.stop, &json!({ "JobId": job_id }))
            .await;

        // Look again until the clock owes the job the status the stop asked for.
        let started = Instant::now();
        let mut seen: Vec<String> = Vec::new();
        let stopped = loop {
            let properties = describe(&comprehend, family, &job_id).await;
            let status = properties["JobStatus"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if seen.last() != Some(&status) {
                seen.push(status.clone());
            }
            if status == "STOPPED" {
                break properties;
            }
            assert!(
                status == "STOP_REQUESTED",
                "case {case:?}: expected the stop to be honoured, but the job reached \
                 {status:?}; statuses seen: {seen:?}"
            );
            assert!(
                started.elapsed() < SETTLE_TIMEOUT,
                "case {case:?}: the job never reported STOPPED; statuses seen: {seen:?}"
            );
            sleep(POLL_INTERVAL);
        };
        assert_eq!(
            stopped["OutputDataConfig"], expected,
            "case {case:?}: a STOPPED job must report the output location it was created \
             with, got {stopped}"
        );

        let Some((list, _)) = family.list else {
            continue;
        };
        let record = listed(&comprehend, family, case, &job_id).await;
        assert_eq!(
            record["JobStatus"].as_str(),
            Some("STOPPED"),
            "case {case:?}: {list} must report the stopped job, got {record}"
        );
        assert_eq!(
            record["OutputDataConfig"], expected,
            "case {case:?}: {list} must report the stopped job's own output location, \
             got {record}"
        );
    }
}
