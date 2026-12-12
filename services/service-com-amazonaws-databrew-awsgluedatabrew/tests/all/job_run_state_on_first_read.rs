// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a job run's reported state is the state its own WORK reached, and
//! it reports it as soon as that work finishes — no span defers it and no second call has
//! to materialise it.
//!
//! `StartJobRun` admits the run and hands it to a task of its own, which reads the dataset,
//! applies the recipe or computes the profile, writes what it produced and records what it
//! came to against the run. So the FIRST read of the minted id already reports the terminal
//! `JobRunState` that work settled — `SUCCEEDED` where the artifact was written, `FAILED`
//! with the reason where the input could not be read, `TIMEOUT` where the job's own period
//! cut the work off before it began — with the `CompletedOn` and `ExecutionTime` that go
//! with it, and `ListJobRuns` reports the same. A job whose run has finished takes a new run
//! again, under an id of its own, which the listing then carries beside the first.
//!
//! The rule is the RUN's rather than a job type's or an outcome's, so the table spans both
//! kinds of job (`CreateProfileJob` and `CreateRecipeJob`) and the outcomes a run's work
//! reaches, over datasets of different sizes and two forms of output prefix. What each run
//! LEAVES BEHIND is `crate::job_run_state_progression`'s; the window a second start is
//! refused in — a run that is still in flight — is `crate::job_run_in_flight_window`'s.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside this service
//! on one engine — what `core/router` assembles. Nothing here waits for a span.

use serde_json::json;

use crate::databrew_harness::{Emulator, Reply, ROLE_ARN, TERMINAL_RUN_STATES};

/// The bucket every case stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-first-read";

/// The bounds a `RunId` is modelled with (model:
/// `smithy_query(query="operation", operation="StartJobRun")` — output `RunId`, `JobRunId`,
/// length 1..255).
const RUN_ID_BOUNDS: (usize, usize) = (1, 255);

/// One case: the job a run is started on, the shape of the dataset behind it, and the
/// terminal state the run's work therefore reaches.
struct Case {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object at all, so
    /// the run's work fails rather than succeeds.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The `Timeout` the job is created with, in minutes; 0 asks for none.
    timeout: i64,
    /// The terminal state the run's work reaches.
    expected: &'static str,
}

/// `CreateDataset` over the object `key`, whether or not anything is staged under it.
async fn create_dataset(emulator: &Emulator, name: &str, key: &str) -> Reply {
    emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": name,
                "Format": "CSV",
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": key}},
            })),
        )
        .await
}

/// `CreateProfileJob` or `CreateRecipeJob` for `case`, writing under its prefix.
async fn create_job(emulator: &Emulator, case: &Case, job: &str, dataset: &str) -> Reply {
    let (uri, mut body) = if case.profile {
        (
            "/profileJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "OutputLocation": {"Bucket": BUCKET, "Key": case.prefix},
            }),
        )
    } else {
        (
            "/recipeJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": {"Bucket": BUCKET, "Key": case.prefix}}],
            }),
        )
    };
    if case.timeout != 0 {
        body["Timeout"] = json!(case.timeout);
    }
    emulator.call("POST", uri, Some(body)).await
}

/// `StartJobRun` on `job`.
async fn start_job_run(emulator: &Emulator, job: &str) -> Reply {
    emulator
        .call("POST", &format!("/jobs/{job}/startJobRun"), None)
        .await
}

/// The ids `ListJobRuns` reports for `job`, across every page.
async fn listed_run_ids(emulator: &Emulator, job: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let uri = match &token {
            Some(token) => format!("/jobs/{job}/jobRuns?nextToken={token}"),
            None => format!("/jobs/{job}/jobRuns"),
        };
        let listed = emulator.call("GET", &uri, None).await;
        assert_eq!(
            listed.status, 200,
            "job {job:?}: ListJobRuns must be served, got {} {:?}",
            listed.status, listed.body
        );
        if let Some(runs) = listed.body["JobRuns"].as_array() {
            for run in runs {
                ids.push(run["RunId"].as_str().unwrap_or_default().to_string());
            }
        }
        let next = listed.text("NextToken");
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            return ids;
        }
    }
}

#[tokio::test]
async fn the_first_read_of_a_started_run_reports_the_state_its_work_reached() {
    let cases = [
        Case {
            case: "a profile job whose run writes its profile",
            object: Some("sku,qty\na,2\nb,3\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 0,
            expected: "SUCCEEDED",
        },
        Case {
            case: "a profile job whose input object was never staged",
            object: None,
            profile: true,
            prefix: "nested/under/here/",
            timeout: 0,
            expected: "FAILED",
        },
        Case {
            case: "a profile job whose timeout cuts its run off",
            object: Some("size\n1\n2\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 1,
            expected: "TIMEOUT",
        },
        Case {
            case: "a recipe job whose run writes its output",
            object: Some("name,size\nhalyard,2\nboom,7\ngaff,11\n"),
            profile: false,
            prefix: "out/",
            timeout: 0,
            expected: "SUCCEEDED",
        },
        Case {
            case: "a recipe job whose input object was never staged",
            object: None,
            profile: false,
            prefix: "out/",
            timeout: 0,
            expected: "FAILED",
        },
    ];

    for (nth, case) in cases.iter().enumerate() {
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        if let Some(object) = case.object {
            emulator.given_object(BUCKET, &key, object).await;
        }
        let dataset = format!("first-ds-{nth}");
        let job = format!("first-job-{nth}");
        assert_eq!(
            create_dataset(&emulator, &dataset, &key).await.status,
            200,
            "case {:?}: the dataset must be created",
            case.case
        );
        let created = create_job(&emulator, case, &job, &dataset).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the job must be created, got {} {:?}",
            case.case, created.status, created.body
        );

        let started = start_job_run(&emulator, &job).await;
        assert_eq!(
            started.status, 200,
            "case {:?}: the first StartJobRun must be served, got {} {:?}",
            case.case, started.status, started.body
        );
        let first_id = started.text("RunId");
        let (shortest, longest) = RUN_ID_BOUNDS;
        assert!(
            (shortest..=longest).contains(&first_id.chars().count()),
            "case {:?}: expected a RunId of {shortest}..{longest} characters, got {first_id:?}",
            case.case
        );

        // The FIRST read of the minted id: the state the run's own work reached, with the
        // completion that goes with it. Nothing was read before it, so nothing materialised
        // the run's end on a read.
        let run_uri = format!("/jobs/{job}/jobRun/{first_id}");
        let first_read = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            first_read.status, 200,
            "case {:?}: the minted RunId must resolve, got {} {:?}",
            case.case, first_read.status, first_read.body
        );
        let state = first_read.text("State");
        assert_eq!(
            state, case.expected,
            "case {:?}: expected {}, got {state:?} {:?}",
            case.case, case.expected, first_read.body
        );
        assert!(
            TERMINAL_RUN_STATES.contains(&state.as_str()),
            "case {:?}: expected a state the run no longer moves out of, got {state:?}",
            case.case
        );
        assert!(
            !first_read.is_absent("CompletedOn"),
            "case {:?}: a run that has finished reports when it completed, got {:?}",
            case.case,
            first_read.body
        );
        assert!(
            first_read.body["ExecutionTime"].as_i64().unwrap_or(-1) >= 0,
            "case {:?}: expected the seconds the run consumed, got {:?}",
            case.case,
            first_read.body["ExecutionTime"]
        );
        match case.expected {
            "FAILED" => assert!(
                !first_read.text("ErrorMessage").is_empty(),
                "case {:?}: a FAILED run must report why, got {:?}",
                case.case,
                first_read.body
            ),
            _ => assert!(
                first_read.is_absent("ErrorMessage"),
                "case {:?}: expected no ErrorMessage, got {:?}",
                case.case,
                first_read.body["ErrorMessage"]
            ),
        }

        // `ListJobRuns` reads the same run out of the same store.
        let listed = emulator
            .call("GET", &format!("/jobs/{job}/jobRuns"), None)
            .await;
        assert_eq!(
            listed.body["JobRuns"][0]["State"],
            json!(case.expected),
            "case {:?}: ListJobRuns must report the state DescribeJobRun did, got {:?}",
            case.case,
            listed.body["JobRuns"]
        );

        // A job whose run has finished takes a new run again, under an id of its own, and
        // the listing then carries both.
        let again = start_job_run(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {:?}: a start after the run is terminal must be served, got {} {:?}",
            case.case, again.status, again.body
        );
        let second_id = again.text("RunId");
        assert_ne!(
            second_id, first_id,
            "case {:?}: the admitted start must mint a new id, got {first_id:?} twice",
            case.case
        );
        let mut both = vec![first_id.clone(), second_id.clone()];
        both.sort();
        let mut listed = listed_run_ids(&emulator, &job).await;
        listed.sort();
        assert_eq!(
            listed, both,
            "case {:?}: the admitted start must record its run beside the first",
            case.case
        );
    }
}
