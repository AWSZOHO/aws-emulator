// SPDX-License-Identifier: CC0-1.0

//! What a medical coding job's own record settles: the statuses the clock moves it through,
//! the location its completion fills, and what each answer to the two hops its completion
//! makes — the ontology-linking plane and the object store — leaves the record saying.
//!
//! Unit coverage of [`super::MedicalCodingJob`] alone: the hops themselves are driven
//! end-to-end by the owning crate's own suite and, where the object store answers, by the
//! assembled router's.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

/// A job as its start persisted it: `SUBMITTED`, with the first transition due, and
/// configured to write under `s3_output_path`.
fn started(s3_output_path: &str, region: &str) -> MedicalCodingJob {
    let created_at = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    let mut job = MedicalCodingJob {
        job_id: "0123abcd-4567-89ef-0123-456789abcdef".to_string(),
        domain_id: "dom-0123456789abcdef0123".to_string(),
        arn: "arn:aws:health-agent:us-west-2:000000000000:domain/dom-0123456789abcdef0123\
              /medical-coding-job/0123abcd-4567-89ef-0123-456789abcdef"
            .to_string(),
        status: JobStatus::Submitted,
        status_details: None,
        medical_coding_output: None,
        created_at,
        updated_at: created_at,
        next_transition_at: Some(created_at + MEDICAL_CODING_JOB_STEP_SPAN),
        output_delivery: None,
        spec: MedicalCodingJobSpec {
            text: "Patient reports a cough.".to_string(),
            patient_context: None,
            encounter_context: None,
            output_data_config: MedicalCodingOutputDataConfig {
                s3_output_path: s3_output_path.to_string(),
            },
            dataset_id: None,
        },
    };
    job.output_delivery = job.owed_delivery(region);
    job
}

/// The clock moves a job through the modelled statuses, one step at a time, stamping each
/// transition at the instant it FELL DUE — and completing is what fills the output location
/// and leaves the write owed.
#[test]
fn the_clock_moves_a_job_to_its_terminal_status_and_fills_its_output_location() {
    let mut job = started("s3://clinic-coding-out/codes/", "us-west-2");
    let due = job
        .next_transition_at
        .expect("a started job owes its first transition");

    // One row per instant the rule distinguishes: before the first transition, at it, at the
    // second, and long after both.
    let rows: Vec<(&str, SystemTime, JobStatus)> = vec![
        ("a moment before the first transition", due - Duration::from_millis(1), JobStatus::Submitted),
        ("the instant the first transition fell due", due, JobStatus::InProgress),
        (
            "the instant the second fell due",
            due + MEDICAL_CODING_JOB_STEP_SPAN,
            JobStatus::Succeeded,
        ),
        (
            "long after both",
            due + 100 * MEDICAL_CODING_JOB_STEP_SPAN,
            JobStatus::Succeeded,
        ),
    ];
    for (case, now, expected) in &rows {
        job.apply_due_transitions(*now);
        assert_eq!(
            job.status, *expected,
            "case {case:?}: expected {expected:?}, got {job:?}"
        );
        assert!(
            job.updated_at <= *now,
            "case {case:?}: a transition is stamped at the instant it fell due, got {job:?}"
        );
    }

    assert_eq!(
        job.medical_coding_output.as_ref().map(|output| output.uri.as_str()),
        Some(
            "s3://clinic-coding-out/codes/0123abcd-4567-89ef-0123-456789abcdef/\
             medical-codes.json"
        ),
        "a completed job reports the object it writes, got {job:?}"
    );
    assert!(
        job.next_transition_at.is_none() && job.delivery_is_due(),
        "a terminal job owes no transition and still owes its write, got {job:?}"
    );
}

/// What each answer to the hops a completed job makes leaves the record saying.
#[test]
fn an_answer_to_each_hop_settles_the_record_it_is_about() {
    // One row per answer either hop can give, with what the record must then report.
    enum Answer {
        /// The object store took the document.
        Stored,
        /// The object store ANSWERED a refusal.
        StoreRefused,
        /// Nothing answered the write.
        StoreSilent,
        /// The ontology-linking plane ANSWERED that it could not link the text.
        TextUnlinkable,
    }
    /// One row: the answer, and what the record must then report — its status, its status
    /// detail, whether it reports an output location, and whether the write is still owed.
    struct Settled {
        case: &'static str,
        answer: Answer,
        status: JobStatus,
        detail: Option<&'static str>,
        reports_output: bool,
        still_owed: bool,
    }
    let rows: Vec<Settled> = vec![
        Settled {
            case: "the store took the document",
            answer: Answer::Stored,
            status: JobStatus::Succeeded,
            detail: None,
            reports_output: true,
            still_owed: false,
        },
        Settled {
            case: "the store refused it",
            answer: Answer::StoreRefused,
            status: JobStatus::Failed,
            detail: Some(CODES_NOT_STORED_DETAIL),
            reports_output: false,
            still_owed: false,
        },
        Settled {
            case: "nothing answered the write",
            answer: Answer::StoreSilent,
            status: JobStatus::Succeeded,
            detail: None,
            reports_output: true,
            still_owed: true,
        },
        Settled {
            case: "the linking plane could not link the text",
            answer: Answer::TextUnlinkable,
            status: JobStatus::Failed,
            detail: Some(CODES_NOT_GENERATED_DETAIL),
            reports_output: false,
            still_owed: false,
        },
    ];
    for row in &rows {
        let Settled {
            case,
            answer,
            status,
            detail,
            reports_output,
            still_owed,
        } = row;
        let mut job = started("s3://clinic-coding-out", "eu-west-1");
        let due = job.next_transition_at.expect("a started job owes a transition");
        job.apply_due_transitions(due + MEDICAL_CODING_JOB_STEP_SPAN);
        let completed_at = job.updated_at;

        match answer {
            Answer::Stored => job.settle_delivery(Some(true)),
            Answer::StoreRefused => job.settle_delivery(Some(false)),
            Answer::StoreSilent => job.settle_delivery(None),
            Answer::TextUnlinkable => job.settle_unlinkable_text(),
        }

        assert_eq!(
            (
                job.status,
                job.status_details.as_deref(),
                job.medical_coding_output.is_some(),
                job.delivery_is_due(),
            ),
            (*status, *detail, *reports_output, *still_owed),
            "case {case:?}: expected ({status:?}, {detail:?}, {reports_output}, {still_owed}), \
             got {job:?}"
        );
        assert_eq!(
            job.updated_at, completed_at,
            "case {case:?}: settling a hop does not move the instant the transition fell due, \
             got {job:?}"
        );
        // Whatever the record settled on, its reader projects exactly that.
        let reported = job.get_output();
        assert_eq!(
            (
                reported.job_status.as_str(),
                reported.status_details.as_deref(),
                reported.medical_coding_output.is_some(),
            ),
            (status.as_wire(), *detail, *reports_output),
            "case {case:?}: the reader projects the settled record, got {reported:?}"
        );
    }
}

/// Where a job's document goes, over the shapes a configured output path takes.
#[test]
fn the_output_location_sits_under_the_configured_path() {
    // The rows differ along the shape of the configured path, which is what the derivation
    // generalises over; the job id and the object name are the service's own.
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        (
            "a bucket root",
            "s3://clinic-coding-out",
            Some(
                "s3://clinic-coding-out/0123abcd-4567-89ef-0123-456789abcdef/medical-codes.json",
            ),
        ),
        (
            "a prefix with a trailing separator",
            "s3://clinic-coding-out/2026/01/",
            Some(
                "s3://clinic-coding-out/2026/01/0123abcd-4567-89ef-0123-456789abcdef/\
                 medical-codes.json",
            ),
        ),
        (
            "a prefix with no trailing separator",
            "s3://clinic-coding-out/codes",
            Some(
                "s3://clinic-coding-out/codes/0123abcd-4567-89ef-0123-456789abcdef/\
                 medical-codes.json",
            ),
        ),
        // A configured path with no room left under it for an object location inside the
        // bound the member it fills declares reports none at all.
        (
            "a path with no room left for an object location",
            &LONG_OUTPUT_PATH,
            None,
        ),
    ];
    for (case, configured, expected) in &rows {
        let job = started(configured, "us-east-1");
        let located = job.output_location().map(|output| output.uri);
        assert_eq!(
            located.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?}, got {located:?}"
        );
        assert_eq!(
            job.owed_delivery("us-east-1").is_some(),
            expected.is_some(),
            "case {case:?}: a job delivers exactly where it reports a location, got {job:?}"
        );
    }
}

/// A configured path long enough that no object location fits under it inside the modelled
/// `S3Uri` bound (`@length ..1024`).
static LONG_OUTPUT_PATH: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("s3://clinic-coding-out/{}", "p".repeat(1_000)));
