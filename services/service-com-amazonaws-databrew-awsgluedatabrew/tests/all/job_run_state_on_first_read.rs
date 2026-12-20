// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: `StartJobRun` admits a run and answers its id, and that run is IN
//! FLIGHT for a span — so a read of the minted id taken straight after the start reports one
//! of the non-terminal `JobRunState` values a started run is in (`STARTING`, `RUNNING`), and
//! the run then reaches the terminal state its own WORK settled, with the `CompletedOn` and
//! `ExecutionTime` that go with it and the outputs the run wrote: `SUCCEEDED` where the
//! artifact was written, `FAILED` with the reason where the input could not be read,
//! `TIMEOUT` where the job's own period cut the work off before it began. WHICH state a run
//! reaches is its work's, never a clock's; WHEN it reports it is the window a started run is
//! in flight for. `ListJobRuns` reports the same run, and a job whose run has finished takes
//! a new run again, under an id of its own, which the listing then carries beside the first.
//!
//! The window in which the JOB is busy is the same one: a start that arrives while a run of
//! the job is in flight is refused `ConflictException`
//! (`crate::start_job_run_admits_one_of_simultaneous_starts` and
//! `crate::job_run_in_flight_window` are about that refusal).
//!
//! The rule is the RUN's rather than a job type's or an outcome's, so the table spans both
//! kinds of job (`CreateProfileJob` and `CreateRecipeJob`) and the outcomes a run's work
//! reaches, over datasets of different sizes and two forms of output prefix. What each run
//! LEAVES BEHIND is `crate::job_run_state_progression`'s; the refusal a second start inside
//! the in-flight window gets is `crate::start_job_run_serialises_a_jobs_runs`'s.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside this service
//! on one engine — what `core/router` assembles. Nothing here waits for a span: the one wait
//! is a poll for the CONDITION (`crate::databrew_harness::poll_until_terminal`).

use serde_json::{json, Value};

use crate::databrew_harness::{
    poll_until_terminal, Emulator, Reply, IN_FLIGHT_RUN_STATES, ROLE_ARN, TERMINAL_RUN_STATES,
};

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
async fn a_started_run_is_in_flight_and_then_reports_the_state_its_work_reached() {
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

        // The FIRST read of the minted id: the run is still in flight, so it is reported in
        // one of the non-terminal states a started run is in and has not completed.
        let run_uri = format!("/jobs/{job}/jobRun/{first_id}");
        let first_read = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            first_read.status, 200,
            "case {:?}: the minted RunId must resolve, got {} {:?}",
            case.case, first_read.status, first_read.body
        );
        assert!(
            IN_FLIGHT_RUN_STATES.contains(&first_read.text("State").as_str()),
            "case {:?}: expected the run in one of {IN_FLIGHT_RUN_STATES:?}, got {:?}",
            case.case,
            first_read.body
        );
        assert!(
            first_read.is_absent("CompletedOn"),
            "case {:?}: a run still in flight has not completed, got {:?}",
            case.case,
            first_read.body
        );

        // And the state the run's own work settled, reported without anybody asking for the
        // transition, with the completion that goes with it.
        let settled = poll_until_terminal(&emulator, &run_uri).await;
        let state = settled.text("State");
        assert_eq!(
            state, case.expected,
            "case {:?}: expected {}, got {state:?} {:?}",
            case.case, case.expected, settled.body
        );
        assert_eq!(
            settled.member("CompletedOn"),
            emulator.call("GET", &run_uri, None).await.member("CompletedOn"),
            "case {:?}: a finished run keeps the completion its work left it, got {:?}",
            case.case,
            settled.body
        );
        assert!(
            TERMINAL_RUN_STATES.contains(&state.as_str()),
            "case {:?}: expected a state the run no longer moves out of, got {state:?}",
            case.case
        );
        assert!(
            !settled.is_absent("CompletedOn"),
            "case {:?}: a run that has finished reports when it completed, got {:?}",
            case.case,
            settled.body
        );
        assert!(
            settled.body["ExecutionTime"].as_i64().unwrap_or(-1) >= 0,
            "case {:?}: expected the seconds the run consumed, got {:?}",
            case.case,
            settled.body["ExecutionTime"]
        );
        match case.expected {
            "FAILED" => assert!(
                !settled.text("ErrorMessage").is_empty(),
                "case {:?}: a FAILED run must report why, got {:?}",
                case.case,
                settled.body
            ),
            _ => assert!(
                settled.is_absent("ErrorMessage"),
                "case {:?}: expected no ErrorMessage, got {:?}",
                case.case,
                settled.body["ErrorMessage"]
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

/// The artifact a `SUCCEEDED` profile run leaves behind is reportable at the read that
/// finds it settled: the run carries exactly ONE `Outputs` entry, its `Location.Key` is a
/// `.json` object under the prefix the job was created with, and Amazon S3 serves the profile
/// document at that key — the run is what wrote it, so a client that polls its run is told
/// where to find it and finds it there.
///
/// The rows differ along what the rule generalises over: the prefix the output is addressed
/// by (a bare one, a nested one, none at all) and the dataset the profile is computed over
/// (how many rows, and columns of different types), so neither the key nor the statistics
/// are a property of one input.
#[tokio::test]
async fn a_settled_profile_run_reports_the_artifact_it_wrote() {
    struct Artifact {
        case: &'static str,
        /// The key prefix the job's `OutputLocation` names, `""` for a location naming no
        /// key at all.
        prefix: &'static str,
        /// The dataset's own bytes.
        body: &'static str,
        /// The rows the profile is computed over: the dataset's data rows.
        sample_size: u64,
        /// The columns, in the dataset's own order.
        columns: &'static [&'static str],
    }

    let rows = [
        Artifact {
            case: "a bare prefix over three rows",
            prefix: "profiles/",
            body: "sku,qty,colour\na,1,red\nb,,blue\nc,3,\n",
            sample_size: 3,
            columns: &["sku", "qty", "colour"],
        },
        Artifact {
            case: "a nested prefix over one row",
            prefix: "nested/under/here/",
            body: "name,size\nhalyard,2\n",
            sample_size: 1,
            columns: &["name", "size"],
        },
        Artifact {
            case: "no prefix at all, over repeated rows",
            prefix: "",
            body: "size\n1\n1\n2\n",
            sample_size: 3,
            columns: &["size"],
        },
    ];

    for (nth, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let key = format!("in/artifact-{nth}.csv");
        emulator.given_object(BUCKET, &key, row.body).await;
        let dataset = format!("artifact-ds-{nth}");
        let job = format!("artifact-job-{nth}");
        assert_eq!(
            create_dataset(&emulator, &dataset, &key).await.status,
            200,
            "case {case:?}: the dataset must be created"
        );
        let mut location = json!({"Bucket": BUCKET});
        if !row.prefix.is_empty() {
            location["Key"] = json!(row.prefix);
        }
        let created = emulator
            .call(
                "POST",
                "/profileJobs",
                Some(json!({
                    "Name": job,
                    "DatasetName": dataset,
                    "RoleArn": ROLE_ARN,
                    "LogSubscription": "DISABLE",
                    "OutputLocation": location,
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the profile job must be created, got {} {:?}",
            created.status, created.body
        );

        let run_id = start_job_run(&emulator, &job).await.text("RunId");
        let first_read =
            poll_until_terminal(&emulator, &format!("/jobs/{job}/jobRun/{run_id}")).await;
        assert_eq!(
            first_read.text("State"),
            "SUCCEEDED",
            "case {case:?}: the settled run must report what its work settled, got {:?}",
            first_read.body
        );
        let outputs = first_read.member("Outputs");
        let written = outputs
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected one Outputs entry, got {outputs:?}"));
        assert_eq!(
            written.len(),
            1,
            "case {case:?}: a profile run writes ONE document, got {outputs:?}"
        );
        let location = &written[0]["Location"];
        assert_eq!(
            location["Bucket"],
            json!(BUCKET),
            "case {case:?}: the output must name the job's bucket, got {location:?}"
        );
        let written_key = location["Key"].as_str().unwrap_or_default().to_string();
        assert!(
            written_key.starts_with(row.prefix) && written_key.ends_with(".json"),
            "case {case:?}: expected a .json key under {:?}, got {written_key:?}",
            row.prefix
        );

        // The document Amazon S3 serves at that key, computed over the dataset's rows.
        let document = emulator
            .object_text(BUCKET, &written_key)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: no object at {written_key:?}"));
        let profile: Value = serde_json::from_str(&document)
            .unwrap_or_else(|_| panic!("case {case:?}: the profile must be JSON, got {document}"));
        assert_eq!(
            profile["jobName"],
            json!(job),
            "case {case:?}: the document names the job that produced it, got {profile}"
        );
        assert_eq!(
            profile["jobRunId"],
            json!(run_id),
            "case {case:?}: the document names the run that produced it, got {profile}"
        );
        assert_eq!(
            profile["sampleSize"],
            json!(row.sample_size),
            "case {case:?}: expected {} rows profiled, got {profile}",
            row.sample_size
        );
        let profiled: Vec<&str> = profile["columns"]
            .as_array()
            .map(|columns| {
                columns
                    .iter()
                    .map(|column| column["name"].as_str().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            profiled, row.columns,
            "case {case:?}: expected the dataset's columns in order, got {profile}"
        );
    }
}


