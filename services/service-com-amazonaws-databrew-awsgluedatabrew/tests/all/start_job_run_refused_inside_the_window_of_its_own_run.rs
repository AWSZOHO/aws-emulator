// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: `StartJobRun` answers the id of a run that is still being performed,
//! so the run it admitted is IN FLIGHT for a window that outlasts the call that started it —
//! and a DataBrew job runs at most ONE run at a time, so the very next `StartJobRun` a client
//! makes on that job, with nothing in between, is refused HTTP 409 `ConflictException` with
//! the fixed sentence "Job is already running.", minting and recording nothing. Inside that
//! window `DescribeJobRun` reports the run in one of the non-terminal `JobRunState` values a
//! started run is in (`smithy_query(query="shape", shape="JobRunState")`: `STARTING`,
//! `RUNNING`, beside the terminal `SUCCEEDED`, `FAILED`, `TIMEOUT` and `STOPPED`) and reports
//! no `CompletedOn`; once the run has ended it reports the state its own WORK settled, and
//! the identical start is admitted again under an id of its own.
//!
//! The run held in flight is the one this suite STARTED over the wire — nothing is seeded —
//! so what is pinned is that a client acting straight after its own start observes the run in
//! flight and the refusal that window carries. The sibling suites assert the same refusal
//! against a run held in flight by the store
//! (`crate::start_job_run_serialises_a_jobs_runs`, `crate::job_run_in_flight_window`) and
//! against starts a client makes simultaneously
//! (`crate::start_job_run_admits_one_of_simultaneous_starts`).
//!
//! The rows differ along what the rule generalises over: the kind of job
//! (`CreateProfileJob` and `CreateRecipeJob`), the outcome the run's own work reaches
//! (`SUCCEEDED` over a readable dataset, `FAILED` over an input nothing staged, `TIMEOUT`
//! where the job's own period cuts the work off), the shape of the output location and the
//! size of the dataset. The refusal names none of them, which is the point.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine — what `core/router` assembles. Nothing here waits for a span: the one wait is a
//! poll for the CONDITION (`crate::databrew_harness::poll_until_terminal`).

use serde_json::json;

use crate::databrew_harness::{
    listed_run_ids, poll_until_terminal, start_job_run, Emulator, Reply, IN_FLIGHT_RUN_STATES,
    ROLE_ARN, TERMINAL_RUN_STATES,
};

/// The bucket every row stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-own-window";

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It has no variable part: it names neither the job nor the run in flight.
const ALREADY_RUNNING: &str = "Job is already running.";

/// The status and error code `ConflictException` is modelled with
/// (`smithy_query(query="operation", operation="StartJobRun")` — `ConflictException`,
/// `@httpError(409)`).
const CONFLICT_STATUS: u16 = 409;
const CONFLICT_CODE: &str = "ConflictException";

/// One row: the job a run is started on, the shape of the dataset behind it, and the
/// terminal state that run's own work therefore reaches.
struct Row {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object at all, so the
    /// run's read of its input is what fails.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The `Timeout` the job is created with, in minutes; 0 asks for none.
    timeout: i64,
    /// The terminal state the run's work settles in.
    expected: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a profile job whose run profiles its dataset",
            object: Some("sku,qty,colour\na,2,red\nb,,blue\nc,3,\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 0,
            expected: "SUCCEEDED",
        },
        Row {
            case: "a recipe job writing into the bucket itself",
            object: Some("name,size\nhalyard,2\nboom,7\ngaff,11\n"),
            profile: false,
            prefix: "",
            timeout: 0,
            expected: "SUCCEEDED",
        },
        Row {
            case: "a recipe job whose input object was never staged",
            object: None,
            profile: false,
            prefix: "out/nested/here/",
            timeout: 0,
            expected: "FAILED",
        },
        Row {
            case: "a profile job whose own period cuts its run off",
            object: Some("size\n1\n2\n"),
            profile: true,
            prefix: "profiles/",
            timeout: 1,
            expected: "TIMEOUT",
        },
    ]
}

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

async fn create_job(emulator: &Emulator, row: &Row, job: &str, dataset: &str) -> Reply {
    let mut location = json!({"Bucket": BUCKET});
    if !row.prefix.is_empty() {
        location["Key"] = json!(row.prefix);
    }
    let (uri, mut body) = if row.profile {
        (
            "/profileJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "OutputLocation": location,
            }),
        )
    } else {
        (
            "/recipeJobs",
            json!({
                "Name": job,
                "DatasetName": dataset,
                "RoleArn": ROLE_ARN,
                "Outputs": [{"Location": location}],
            }),
        )
    };
    if row.timeout != 0 {
        body["Timeout"] = json!(row.timeout);
    }
    emulator.call("POST", uri, Some(body)).await
}

#[tokio::test]
async fn the_start_after_a_start_is_refused_until_the_run_it_admitted_has_ended() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        if let Some(object) = row.object {
            emulator.given_object(BUCKET, &key, object).await;
        }
        let dataset = format!("window-ds-{nth}");
        let job = format!("window-job-{nth}");
        assert_eq!(
            create_dataset(&emulator, &dataset, &key).await.status,
            200,
            "case {case:?}: the dataset this row reads must be created"
        );
        let created = create_job(&emulator, row, &job, &dataset).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the job must be created, got {} {:?}",
            created.status, created.body
        );

        // The start a client makes, and the run it admitted.
        let started = start_job_run(&emulator, &job).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: the first StartJobRun must be served, got {} {:?}",
            started.status, started.body
        );
        let first_id = started.text("RunId");
        assert!(
            !first_id.is_empty(),
            "case {case:?}: StartJobRun must mint a RunId, got {:?}",
            started.body
        );

        // Straight after that start, with nothing in between: the run is in flight.
        let run_uri = format!("/jobs/{job}/jobRun/{first_id}");
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&in_flight.text("State").as_str()),
            "case {case:?}: expected the run in one of {IN_FLIGHT_RUN_STATES:?}, got {:?}",
            in_flight.body
        );
        assert!(
            in_flight.is_absent("CompletedOn"),
            "case {case:?}: a run still in flight has not completed, got {:?}",
            in_flight.member("CompletedOn")
        );

        // ...and every start inside that window is refused, in the same words, recording
        // nothing: the job keeps exactly the one run its admitted start recorded.
        for attempt in ["the second start", "a start retried straight after the refusal"] {
            let refused = start_job_run(&emulator, &job).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (CONFLICT_STATUS, Some(CONFLICT_CODE)),
                "case {case:?}/{attempt}: expected {CONFLICT_CODE} {CONFLICT_STATUS}, got {} \
                 {:?} {:?}",
                refused.status,
                refused.error_type,
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                ALREADY_RUNNING,
                "case {case:?}/{attempt}: expected {ALREADY_RUNNING:?}, got {:?}",
                refused.error_message()
            );
            assert!(
                refused.is_absent("RunId"),
                "case {case:?}/{attempt}: a refused start mints no run id, got {:?}",
                refused.member("RunId")
            );
            assert_eq!(
                listed_run_ids(&emulator, &job).await,
                vec![first_id.clone()],
                "case {case:?}/{attempt}: a refused start must record no run"
            );
        }

        // Once the run has ended it reports the state its own WORK settled...
        let settled = poll_until_terminal(&emulator, &run_uri).await;
        assert_eq!(
            settled.text("State"),
            row.expected,
            "case {case:?}: expected the state the run's work settled, got {:?}",
            settled.body
        );
        assert!(
            TERMINAL_RUN_STATES.contains(&settled.text("State").as_str()),
            "case {case:?}: expected a state the run no longer moves out of, got {:?}",
            settled.body
        );
        assert!(
            !settled.is_absent("CompletedOn"),
            "case {case:?}: a run that has ended reports when it completed, got {:?}",
            settled.body
        );

        // ...and the identical start is admitted again, under an id of its own, which the
        // listing then carries beside the first.
        let again = start_job_run(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the run has ended must be served, got {} {:?}",
            again.status, again.body
        );
        let second_id = again.text("RunId");
        assert_ne!(
            second_id, first_id,
            "case {case:?}: the admitted start mints an id of its own, got {first_id:?} twice"
        );
        let mut both = vec![first_id.clone(), second_id.clone()];
        both.sort();
        assert_eq!(
            listed_run_ids(&emulator, &job).await,
            both,
            "case {case:?}: the admitted start must record its run beside the first"
        );
    }
}

/// The window a start opens belongs to the JOB whose run it is: a start of ANOTHER job made
/// inside it is admitted, and each job's run history stays its own.
#[tokio::test]
async fn the_window_a_start_opens_holds_off_only_its_own_jobs_starts() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_object(BUCKET, "in/shared.csv", "name,size\nhalyard,2\n")
        .await;
    let row = Row {
        case: "two jobs over one dataset",
        object: None,
        profile: false,
        prefix: "pair-out/",
        timeout: 0,
        expected: "SUCCEEDED",
    };
    assert_eq!(
        create_dataset(&emulator, "shared-window-ds", "in/shared.csv")
            .await
            .status,
        200,
        "the dataset both jobs read must be created"
    );
    for job in ["window-busy", "window-other"] {
        let created = create_job(&emulator, &row, job, "shared-window-ds").await;
        assert_eq!(
            created.status, 200,
            "the job {job} must be created, got {} {:?}",
            created.status, created.body
        );
    }

    let busy_run = start_job_run(&emulator, "window-busy").await.text("RunId");
    assert!(
        !busy_run.is_empty(),
        "case \"the busy job's start\": StartJobRun must mint a RunId"
    );

    let other = start_job_run(&emulator, "window-other").await;
    assert_eq!(
        other.status, 200,
        "case \"another job's start\": a run of one job must not hold another job off, got {} \
         {:?}",
        other.status, other.body
    );
    let other_run = other.text("RunId");
    assert_ne!(
        other_run, busy_run,
        "case \"another job's start\": each run carries an id of its own, got {busy_run:?} twice"
    );

    let refused = start_job_run(&emulator, "window-busy").await;
    assert_eq!(
        (refused.status, refused.error_message()),
        (CONFLICT_STATUS, ALREADY_RUNNING.to_string()),
        "case \"the busy job, started again\": expected {CONFLICT_STATUS} {ALREADY_RUNNING:?}, \
         got {} {:?}",
        refused.status,
        refused.body
    );

    assert_eq!(
        listed_run_ids(&emulator, "window-busy").await,
        vec![busy_run.clone()],
        "case \"the busy job\": the refusal must leave it the one run it holds"
    );
    assert_eq!(
        listed_run_ids(&emulator, "window-other").await,
        vec![other_run.clone()],
        "case \"another job\": its own run is the only one it holds"
    );
}
