// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a DataBrew job runs at most ONE run at a time, and the window in
//! which a job is busy belongs to a run a CLIENT STARTED: `StartJobRun` answers the id of a
//! run that is still in flight, so the very client that started it finds the job busy — a
//! further `StartJobRun` on that job while its run is in a non-terminal `JobRunState`
//! (`smithy_query(query="shape",shape="JobRunState")`: `STARTING`, `RUNNING`, `STOPPING`,
//! beside the terminal `SUCCEEDED`, `FAILED`, `TIMEOUT` and `STOPPED`) is refused HTTP 409
//! `ConflictException` with the fixed sentence "Job is already running.", minting and
//! recording nothing. Once that run is no longer in flight the identical start is admitted
//! again under an id of its own, which the listing then carries beside the first.
//!
//! That is the refusal a client serialises its runs by: it starts, catches
//! `ConflictException` and backs off, so the job records ONE run per start that was
//! admitted. What `crate::job_run_in_flight_window` asserts for a run SEEDED in flight, this
//! suite asserts for the only sequence a client can actually drive — start, then start again
//! — which is what makes the one-run-at-a-time rule decidable over the wire.
//!
//! The rows differ along what the rule generalises over: the kind of job
//! (`CreateProfileJob` and `CreateRecipeJob`), the outcome the run's own work reaches
//! (`SUCCEEDED` over a readable dataset, `FAILED` over an input nothing staged, `TIMEOUT`
//! where the job's own period cuts the work off), the shape of the output location (a bare
//! prefix, a nested prefix, the bucket itself) and the size of the dataset. The refusal
//! names none of them, which is the point.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine — what `core/router` assembles. Nothing here waits for a span: the one wait is a
//! poll for the CONDITION (`crate::databrew_harness::poll_until_terminal`).

use serde_json::json;

use crate::databrew_harness::{
    poll_until_terminal, Emulator, Reply, IN_FLIGHT_RUN_STATES, ROLE_ARN, TERMINAL_RUN_STATES,
};

/// The bucket every row stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-serialised";

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It has no variable part: it names neither the job nor the run in flight.
const ALREADY_RUNNING: &str = "Job is already running.";

/// One row: the job started, and the terminal state its run's own work reaches.
struct Row {
    case: &'static str,
    /// The bytes staged as the dataset's object, or `None` to stage NO object at all, so
    /// the run's read of its input is what fails.
    object: Option<&'static str>,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
    /// The `Timeout` the job is created with, in minutes; 0 asks for none.
    timeout: i64,
    /// The terminal state the run settles in.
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
            case: "a profile job whose input object was never staged",
            object: None,
            profile: true,
            prefix: "nested/under/here/",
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
            prefix: "out/",
            timeout: 0,
            expected: "FAILED",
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

/// `StartJobRun` on `job`.
async fn start(emulator: &Emulator, job: &str) -> Reply {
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
            let mut sorted = ids;
            sorted.sort();
            return sorted;
        }
    }
}

/// Stage the object, the dataset and the job of `row` in the bucket the caller created,
/// and answer the job's name.
async fn given_job(emulator: &Emulator, row: &Row, nth: usize) -> String {
    let case = row.case;
    let key = format!("in/data-{nth}.csv");
    if let Some(object) = row.object {
        emulator.given_object(BUCKET, &key, object).await;
    }
    let dataset = format!("serialised-ds-{nth}");
    let job = format!("serialised-job-{nth}");
    assert_eq!(
        create_dataset(emulator, &dataset, &key).await.status,
        200,
        "case {case:?}: the dataset this row reads must be created"
    );
    let created = create_job(emulator, row, &job, &dataset).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the job must be created, got {} {:?}",
        created.status, created.body
    );
    job
}

#[tokio::test]
async fn a_second_start_while_the_started_run_is_in_flight_is_refused() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let job = given_job(&emulator, row, nth).await;

        // The start a client makes: it is admitted, and the run it answers is still in
        // flight — which is what makes the job observably busy.
        let started = start(&emulator, &job).await;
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

        // Every start inside that window is refused, in the same words, and records
        // nothing: the job keeps exactly the one run it has, however often the refusal is
        // repeated.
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
                vec![first_id.clone()],
                "case {case:?}/{attempt}: a refused start must record no run"
            );
        }

        // And the run the refusal was decided against really is in flight: a read of it
        // reports one of the non-terminal states, with no completion to report yet.
        let run_uri = format!("/jobs/{job}/jobRun/{first_id}");
        let in_flight = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            in_flight.status, 200,
            "case {case:?}: the minted RunId must resolve, got {} {:?}",
            in_flight.status, in_flight.body
        );
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&in_flight.text("State").as_str()),
            "case {case:?}: expected the started run in one of {IN_FLIGHT_RUN_STATES:?}, \
             got {:?}",
            in_flight.body
        );
        assert!(
            in_flight.is_absent("CompletedOn"),
            "case {case:?}: a run in flight has not completed, got {:?}",
            in_flight.member("CompletedOn")
        );

        // Nobody asks for the transition: the run reaches the terminal state its own work
        // settled, and the read that reports it is the condition this waits for.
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

        // Once the run is no longer in flight the identical start is admitted again, under
        // an id of its own, which the listing then carries beside the first.
        let again = start(&emulator, &job).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a start after the run is terminal must be served, got {} {:?}",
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

        // The second run is in flight in its turn, so the refusal is the job's standing
        // rule rather than something only the first run earned.
        let refused_again = start(&emulator, &job).await;
        assert_eq!(
            refused_again.status, 409,
            "case {case:?}: a start while the SECOND run is in flight must be refused too, \
             got {} {:?}",
            refused_again.status, refused_again.body
        );
        assert_eq!(
            refused_again.error_message(),
            ALREADY_RUNNING,
            "case {case:?}: expected {ALREADY_RUNNING:?}, got {:?}",
            refused_again.error_message()
        );
    }
}

/// The window belongs to the JOB whose run it is: a start of ANOTHER job inside it is
/// admitted, and each job's run history stays its own.
#[tokio::test]
async fn the_busy_window_of_a_started_run_holds_off_only_its_own_jobs_starts() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    let row = Row {
        case: "two jobs over one dataset",
        object: Some("name,size\nhalyard,2\nboom,7\n"),
        profile: false,
        prefix: "pair-out/",
        timeout: 0,
        expected: "SUCCEEDED",
    };
    let busy_job = given_job(&emulator, &row, 0).await;
    let other_job = given_job(&emulator, &row, 1).await;

    let busy = start(&emulator, &busy_job).await;
    assert_eq!(
        busy.status, 200,
        "case \"the busy job's start\": expected 200, got {} {:?}",
        busy.status, busy.body
    );
    let busy_run = busy.text("RunId");

    let other = start(&emulator, &other_job).await;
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

    let refused = start(&emulator, &busy_job).await;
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
        listed_run_ids(&emulator, &busy_job).await,
        vec![busy_run.clone()],
        "case \"the busy job\": the refusal must leave it the one run it holds"
    );
    assert_eq!(
        listed_run_ids(&emulator, &other_job).await,
        vec![other_run.clone()],
        "case \"another job\": its own run is the only one it holds"
    );
}
