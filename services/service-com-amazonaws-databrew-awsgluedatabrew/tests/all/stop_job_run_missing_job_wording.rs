// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a `ResourceNotFoundException` message names the identifier whose
//! resolution FAILED at the site stating it — the one that site resolves first — worded in
//! the sentence that site words such a refusal in. The operations the model binds under a
//! job's RUN collection (`DescribeJobRun` and `StopJobRun` on `Name` + `RunId`, and
//! `ListJobRuns` on `Name`) state a missing JOB with the definite article and the kind in
//! LOWER case, where every lookup of the job itself states the capitalised bare kind; the
//! stop's sentence carries no terminating period while the read's and the listing's do. The
//! run STOP resolves the `RunId` path label ahead of the job name, so the only VARIABLE
//! part of its sentence is that run id — not the `Name` the request carried — while the run
//! READ and the run LISTING name the job name they failed to resolve.
//!
//! The table spans what the rule generalises over: the form of the run id the stop's
//! sentence names (the `db_` shape this service mints, a shape it mints nothing of, and the
//! modelled `JobRunId` bounds — `len 1..255`) crossed with the form of the job name the
//! request carried (the modelled `JobName` bounds — `len 1..240` — a plain name and a name
//! carrying a space), because neither the job name nor the length of the run id may change
//! which identifier the stop reports or which sentence it is stated in. The neighbours that
//! must NOT be reworded are asserted beside it: the run READ's own sentence about the job
//! name, the (job, run) PAIR sentence of a run an existing job never minted, and the
//! bare-kind sentence every job-only lookup states.

use serde_json::json;

use crate::databrew_harness::{label, Emulator, Reply, ROLE_ARN};

/// The sentence the run STOP words a missing JOB with, in its period-less form: the
/// definite article, the kind in lower case, the identifier the stop failed to resolve —
/// the run id the request addressed — and the predicate.
fn stop_missing_job_message(run_id: &str) -> String {
    format!("The job {run_id} wasn't found")
}

/// The sentence the run READ states for the same missing job — the one form that ends in a
/// period, naming the job name that read resolves first.
fn described_missing_job_message(job: &str) -> String {
    format!("The job {job} wasn't found.")
}

/// The sentence a run of an EXISTING job that was never minted is refused with: the pair
/// of identifiers the request carried.
fn pair_message(job: &str, run_id: &str) -> String {
    format!("Job Run with job name: {job} and runId: {run_id} was not found.")
}

/// The forms a job name takes. `JobName` is `len 1..240` and the name may carry a space
/// (`smithy_query(query="shape", shape="JobName")` and
/// `StopJobRunRequest$Name`'s own documentation).
fn job_name_forms() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "stop-absent-job".to_string()),
        ("one character, the modelled minimum", "j".to_string()),
        ("240 characters, the modelled maximum", "j".repeat(240)),
        ("a name carrying a space", "a job with a space".to_string()),
    ]
}

/// The forms a run id takes. `JobRunId` is `len 1..255` and states no pattern
/// (`smithy_query(query="shape", shape="JobRunId")`), so a caller may address a run by any
/// text of that length — including one shaped like the ids this service mints and one
/// shaped like nothing it mints.
fn run_id_forms() -> Vec<(&'static str, String)> {
    vec![
        (
            "an id of the shape this service mints",
            format!("db_{}", "a".repeat(64)),
        ),
        (
            "an id of no shape this service mints",
            "not-an-id-this-service-mints".to_string(),
        ),
        ("one character, the modelled minimum", "r".to_string()),
        ("255 characters, the modelled maximum", "r".repeat(255)),
    ]
}

/// `StopJobRun` on `job`/`run_id`.
async fn stop(emulator: &Emulator, job: &str, run_id: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/jobs/{}/jobRun/{}/stopJobRun", label(job), label(run_id)),
            None,
        )
        .await
}

/// A stop addressed at a job this account holds nothing under is refused 404
/// `ResourceNotFoundException` whose message states the RUN ID the stop was asked for, in
/// the run-addressing definite-article form with no terminating period — whatever the run
/// id's form and whatever job name the request carried.
#[tokio::test]
async fn a_stop_of_a_missing_job_states_the_run_id_in_the_article_form() {
    let emulator = Emulator::new();

    for (name_form, job) in job_name_forms() {
        for (id_form, run_id) in run_id_forms() {
            let case = format!("{name_form} / {id_form}");
            let refused = stop(&emulator, &job, &run_id).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
                refused.status,
                refused.body
            );
            let expected = stop_missing_job_message(&run_id);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
            // The job name is NOT what the stop reports: the sentence that would name it is
            // a different string from the one answered.
            assert_ne!(
                refused.error_message(),
                stop_missing_job_message(&job),
                "case {case:?}: the stop must name the run id it failed to resolve, not the \
                 job name, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// The reported identifier is a function of the REQUEST's run id: two stops of one missing
/// job differing only in the run id answer two different messages, while two stops carrying
/// one run id against two different missing jobs answer the same one.
#[tokio::test]
async fn the_stop_sentence_tracks_the_run_id_and_not_the_job_name() {
    let emulator = Emulator::new();

    let absent = "no-such-job";
    let other_absent = "another-absent-job";
    let first_run = "db_000000000000000000000001";
    let second_run = "db_000000000000000000000002";

    let first = stop(&emulator, absent, first_run).await;
    let second = stop(&emulator, absent, second_run).await;
    assert_eq!(
        (first.error_message(), second.error_message()),
        (
            stop_missing_job_message(first_run),
            stop_missing_job_message(second_run)
        ),
        "case \"one job, two run ids\": each stop names the run id it was asked for, got \
         {:?} and {:?}",
        first.error_message(),
        second.error_message()
    );

    let elsewhere = stop(&emulator, other_absent, first_run).await;
    assert_eq!(
        elsewhere.error_message(),
        first.error_message(),
        "case \"two jobs, one run id\": the job name is no part of the stop's sentence, got \
         {:?} and {:?}",
        elsewhere.error_message(),
        first.error_message()
    );
}

/// The site decides the wording and the identifier, and nothing else does: the run READ
/// states its own sentence about the job name for the same missing job, a run of an
/// EXISTING job states the pair sentence, and the job-only lookups keep the bare-kind
/// sentence their kind is worded with.
#[tokio::test]
async fn the_neighbouring_sites_keep_their_own_sentences() {
    let emulator = Emulator::new();

    let absent = "no-such-job";
    let run_id = "db_000000000000000000000001";

    // The run READ of the same missing job: the article sentence about the JOB NAME, ending
    // in a period.
    let described = emulator
        .call("GET", &format!("/jobs/{absent}/jobRun/{run_id}"), None)
        .await;
    assert_eq!(
        described.error_message(),
        described_missing_job_message(absent),
        "case \"DescribeJobRun of a missing job\": expected the read's own sentence, got {:?}",
        described.error_message()
    );

    // The run LISTING of the same missing job states that same article sentence: it, too,
    // addresses the job's runs rather than the job.
    let listed = emulator
        .call("GET", &format!("/jobs/{absent}/jobRuns"), None)
        .await;
    assert_eq!(
        listed.error_message(),
        described_missing_job_message(absent),
        "case \"ListJobRuns of a missing job\": expected the run sites' article sentence, got {:?}",
        listed.error_message()
    );

    // The stop states its own form about its own identifier, so the read's sentence is not
    // its sentence.
    let stopped = stop(&emulator, absent, run_id).await;
    assert_eq!(
        stopped.error_message(),
        stop_missing_job_message(run_id),
        "case \"StopJobRun of a missing job\": expected the run id in the period-less form, \
         got {:?}",
        stopped.error_message()
    );
    assert_ne!(
        stopped.error_message(),
        described.error_message(),
        "case \"the two run sites\": each states its own recorded form, got {:?} twice",
        stopped.error_message()
    );

    // A job that DOES exist: the run half is what did not resolve, and the pair sentence
    // the READ states for it is untouched — while the stop of an id the job holds nothing
    // under is served, as a stop only ASKS for a run to be stopped.
    let job = "stoppable-job";
    let created = emulator
        .call(
            "POST",
            "/recipeJobs",
            Some(json!({
                "Name": job,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": {"Bucket": "brew-bucket", "Key": "out/"}}],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the job whose runs are addressed must be created, got {} {:?}",
        created.status, created.body
    );
    let pair_miss = emulator
        .call("GET", &format!("/jobs/{job}/jobRun/{run_id}"), None)
        .await;
    assert_eq!(
        pair_miss.error_message(),
        pair_message(job, run_id),
        "case \"a run an existing job never minted\": expected the pair sentence, got {:?}",
        pair_miss.error_message()
    );
    let stopped_unknown = stop(&emulator, job, run_id).await;
    assert_eq!(
        stopped_unknown.status, 200,
        "case \"a stop of an unminted run of an existing job\": expected it served, got {} {:?}",
        stopped_unknown.status, stopped_unknown.body
    );

    // An operation bound at the job itself addresses no run, so it states the sentence
    // the job kind's own lookups state, about the job name.
    for (case, method, uri) in [
        ("DescribeJob", "GET", format!("/jobs/{absent}")),
        ("StartJobRun", "POST", format!("/jobs/{absent}/startJobRun")),
        ("DeleteJob", "DELETE", format!("/jobs/{absent}")),
    ] {
        let refused = emulator.call(method, &uri, None).await;
        assert_eq!(
            refused.error_message(),
            format!("Job {absent} wasn't found."),
            "case {case:?}: a job-only lookup keeps the job kind's sentence, got {:?}",
            refused.error_message()
        );
    }
}
