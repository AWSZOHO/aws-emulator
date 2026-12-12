// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a DataBrew job runs at most ONE run at a time, so for as long as a
//! run of a job is IN FLIGHT — in one of the non-terminal states the model carries
//! (`smithy_query(query="shape",shape="JobRunState")`: `STARTING`, `RUNNING` and the
//! `STOPPING` a stop puts a run in, beside the terminal `SUCCEEDED`, `FAILED`, `TIMEOUT` and
//! `STOPPED`) — every further `StartJobRun` on that job is refused `ConflictException` with
//! the fixed sentence "Job is already running.", and the refused call mints and records
//! nothing: the job keeps exactly the one run, however often the refusal is repeated. The
//! window is the one a `StopJobRun` has something to stop in, and it belongs to the JOB
//! whose run it is: another job's start is admitted inside it. Once the run is no longer in
//! flight the identical start is admitted again, under an id of its own, which the listing
//! then carries beside the first.
//!
//! The run held in flight here is one nothing has performed — SEEDED in the very store the
//! handlers serve from (`crate::databrew_harness::Emulator::given_run_in_flight`) rather
//! than raced: a run STARTED over the wire reports the state its own work reached, which it
//! reaches as that work finishes (`crate::job_run_state_on_first_read`), so what this suite
//! is about is the window of a run that has NOT finished.
//!
//! The rows differ along what the rule generalises over: the kind of job
//! (`CreateProfileJob` and `CreateRecipeJob`) and the shape of the output location (a bare
//! prefix, a nested prefix and the bucket itself) — the refusal names neither, which is the
//! point.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine. Nothing here waits for a span: the one wait is a poll for the CONDITION
//! (`crate::databrew_harness::poll_until_terminal`).

use serde_json::json;

use crate::databrew_harness::{
    poll_until_terminal, Emulator, Reply, IN_FLIGHT_RUN_STATES, ROLE_ARN,
};

/// The bucket each row stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-in-flight";

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It names neither the job nor the run, so nothing of the request is echoed.
const ALREADY_RUNNING: &str = "Job is already running.";

/// One row: the kind of job and where it writes.
struct Row {
    case: &'static str,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a profile job writing under a prefix",
            profile: true,
            prefix: "profiles/",
        },
        Row {
            case: "a recipe job writing under a nested prefix",
            profile: false,
            prefix: "out/nested/here/",
        },
        Row {
            case: "a recipe job writing into the bucket itself",
            profile: false,
            prefix: "",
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
    let (uri, body) = if row.profile {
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
    emulator.call("POST", uri, Some(body)).await
}

async fn start(emulator: &Emulator, job: &str) -> Reply {
    emulator
        .call("POST", &format!("/jobs/{job}/startJobRun"), None)
        .await
}

/// The ids `ListJobRuns` reports for `job`.
async fn listed_run_ids(emulator: &Emulator, job: &str) -> Vec<String> {
    let listed = emulator
        .call("GET", &format!("/jobs/{job}/jobRuns"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "job {job:?}: ListJobRuns must be served, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["JobRuns"]
        .as_array()
        .map(|runs| {
            runs.iter()
                .map(|run| run["RunId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_run_in_flight_holds_a_second_start_off_and_the_refusal_records_nothing() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/data-{nth}.csv");
        emulator
            .given_object(BUCKET, &key, "name,size\nhalyard,2\nboom,7\n")
            .await;
        let dataset = format!("ds-{nth}");
        let job = format!("job-{nth}");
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

        // The job has a run in flight: nothing has performed it, so it is in one of the
        // non-terminal states a run of a started job is reported in, and nothing has
        // completed.
        let in_flight_id = emulator.given_run_in_flight(&job);
        let run_uri = format!("/jobs/{job}/jobRun/{in_flight_id}");
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            in_flight.status, 200,
            "case {case:?}: the run in flight must resolve, got {} {:?}",
            in_flight.status, in_flight.body
        );
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&in_flight.text("State").as_str()),
            "case {case:?}: expected the run in one of {IN_FLIGHT_RUN_STATES:?}, got {:?}",
            in_flight.body
        );
        assert!(
            in_flight.is_absent("CompletedOn"),
            "case {case:?}: a run in flight has not completed, got {:?}",
            in_flight.member("CompletedOn")
        );

        // Every start inside that window is refused, in the same words, and records
        // nothing: the job keeps exactly the one run it has.
        for attempt in ["the second start", "a start retried straight after the refusal"] {
            let refused = start(&emulator, &job).await;
            assert_eq!(
                refused.status, 409,
                "case {case:?}/{attempt}: ConflictException is modelled @httpError(409), \
                 got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_type.as_deref(),
                Some("ConflictException"),
                "case {case:?}/{attempt}: expected ConflictException, got {:?} {:?}",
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
                vec![in_flight_id.clone()],
                "case {case:?}/{attempt}: a refused start must record no run"
            );
        }

        // The window is also the one a stop has something to stop in: the run a caller
        // stops there reaches the terminal `STOPPED` of its own accord.
        let stopped = emulator
            .call("POST", &format!("{run_uri}/stopJobRun"), None)
            .await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: StopJobRun must be served for a run in flight, got {} {:?}",
            stopped.status, stopped.body
        );
        let settled = poll_until_terminal(&emulator, &run_uri).await;
        assert_eq!(
            settled.text("State"),
            "STOPPED",
            "case {case:?}: the stopped run must reach STOPPED, got {:?}",
            settled.body
        );

        // And once the run is no longer in flight the identical start is admitted, under an
        // id of its own, which the listing carries beside the first.
        let again = start(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the run is terminal must be served, got {} {:?}",
            again.status, again.body
        );
        let second_id = again.text("RunId");
        assert_ne!(
            second_id, in_flight_id,
            "case {case:?}: the admitted start mints a new id, got {in_flight_id:?} twice"
        );
        let mut both = vec![in_flight_id.clone(), second_id.clone()];
        both.sort();
        let mut listed = listed_run_ids(&emulator, &job).await;
        listed.sort();
        assert_eq!(
            listed, both,
            "case {case:?}: the admitted start must record its run beside the first"
        );
    }
}

/// The window belongs to the JOB that is busy: a start of ANOTHER job is admitted while
/// this one has a run in flight, and each job's run history stays its own.
#[tokio::test]
async fn a_run_in_flight_holds_off_only_its_own_jobs_starts() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_object(BUCKET, "in/shared.csv", "name,size\nhalyard,2\n")
        .await;
    assert_eq!(
        create_dataset(&emulator, "shared-ds", "in/shared.csv")
            .await
            .status,
        200,
        "the dataset must be created"
    );
    let row = Row {
        case: "the busy job",
        profile: false,
        prefix: "busy-out/",
    };
    for job in ["job-one", "job-two"] {
        let created = create_job(&emulator, &row, job, "shared-ds").await;
        assert_eq!(
            created.status, 200,
            "the job {job} must be created, got {} {:?}",
            created.status, created.body
        );
    }

    let busy_run = emulator.given_run_in_flight("job-one");

    let other = start(&emulator, "job-two").await;
    assert_eq!(
        other.status, 200,
        "case \"another job's start\": a run of one job must not hold another job off, \
         got {} {:?}",
        other.status, other.body
    );
    let other_run = other.text("RunId");
    assert_ne!(
        other_run, busy_run,
        "case \"another job's start\": each run carries an id of its own, got {busy_run:?} twice"
    );

    let refused = start(&emulator, "job-one").await;
    assert_eq!(
        refused.status, 409,
        "case \"the busy job, started again\": expected 409, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_message(),
        ALREADY_RUNNING,
        "case \"the busy job, started again\": unexpected refusal message, got {:?}",
        refused.error_message()
    );

    assert_eq!(
        listed_run_ids(&emulator, "job-one").await,
        vec![busy_run.clone()],
        "case \"the busy job\": the refusal must leave it the one run it holds"
    );
    assert_eq!(
        listed_run_ids(&emulator, "job-two").await,
        vec![other_run.clone()],
        "case \"another job\": its own run is the only one it holds"
    );
}
