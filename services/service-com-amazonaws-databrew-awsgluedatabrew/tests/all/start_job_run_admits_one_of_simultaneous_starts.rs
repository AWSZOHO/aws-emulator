// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a DataBrew job runs at most ONE run at a time, and the window in
//! which a job is busy is one a CLIENT can observe — `StartJobRun` answers the id of a run
//! that is still in a non-terminal `JobRunState`
//! (`smithy_query(query="shape",shape="JobRunState")`: `STARTING`, `RUNNING`, `STOPPING`,
//! beside the terminal `SUCCEEDED`, `FAILED`, `TIMEOUT` and `STOPPED`). So of any number of
//! starts on ONE job that are in flight AT ONCE, exactly ONE is admitted (HTTP 200 with a
//! `RunId` of its own) and every other is refused HTTP 409 `ConflictException` with the fixed
//! sentence "Job is already running.", minting and recording nothing: the job holds exactly
//! the one run the admitted start recorded.
//!
//! What `crate::start_job_run_serialises_a_jobs_runs` asserts for starts a client makes one
//! after another, and `crate::job_run_in_flight_window` for a run seeded in flight, this
//! suite asserts for starts the client fires TOGETHER: the one-run-at-a-time invariant is
//! decided against the run record rather than against the order the calls happen to arrive
//! in, so a scheduler that fans out its starts still ends up with one run per job and the
//! refusal it serialises on. A start that is held off records nothing, so the invariant is
//! visible in `ListJobRuns` as well as in the refusal.
//!
//! The rows differ along what the rule generalises over: how many starts are in flight at
//! once (two, three, six), the kind of job (`CreateProfileJob` and `CreateRecipeJob`) and the
//! shape of the output location (a bare prefix, a nested prefix, the bucket itself). The
//! refusal names none of them, which is the point. The window is also per JOB, which the
//! second case asserts by firing one burst across two jobs at once.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine — what `core/router` assembles. Nothing here waits for a span: the one wait is a
//! poll for the CONDITION (`crate::databrew_harness::poll_until_terminal`).

use serde_json::json;

use crate::databrew_harness::{
    create_dataset, listed_run_ids, poll_until_terminal, start_job_run, Emulator, Reply, ROLE_ARN,
};

/// The bucket every row stages its dataset object in and writes its artifact to.
const BUCKET: &str = "brew-simultaneous";

/// The fixed sentence DataBrew refuses a start with while the job already has a run in
/// flight. It has no variable part: it names neither the job nor the run in flight.
const ALREADY_RUNNING: &str = "Job is already running.";

/// The bytes every row's dataset holds: small, because what the rows vary is the starts, not
/// the data.
const DATASET: &str = "name,size\nhalyard,2\nboom,7\n";

/// One row: how many starts are fired at once, and the job they are fired at.
struct Row {
    case: &'static str,
    /// How many `StartJobRun` calls on the one job are in flight at the same time.
    starts: usize,
    /// Whether the job is a profile job (`CreateProfileJob`) or a recipe job
    /// (`CreateRecipeJob`).
    profile: bool,
    /// The key prefix the job's output is addressed by.
    prefix: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two starts at once on a profile job",
            starts: 2,
            profile: true,
            prefix: "profiles/",
        },
        Row {
            case: "three starts at once on a recipe job",
            starts: 3,
            profile: false,
            prefix: "out/",
        },
        Row {
            case: "six starts at once on a recipe job writing under a nested prefix",
            starts: 6,
            profile: false,
            prefix: "out/nested/here/",
        },
        Row {
            case: "two starts at once on a profile job writing into the bucket itself",
            starts: 2,
            profile: true,
            prefix: "",
        },
    ]
}

/// Await every future in `calls` concurrently and collect their answers in order, so the
/// requests really are in flight at the same time rather than one after another.
///
/// A local join rather than a new dependency: the only thing this suite needs from a futures
/// library is "drive these N calls at once", for a fixed, small N.
async fn all_at_once<F: std::future::Future>(
    calls: impl Iterator<Item = F>,
) -> Vec<<F as std::future::Future>::Output> {
    let mut pending: Vec<std::pin::Pin<Box<F>>> = calls.map(Box::pin).collect();
    let mut answers: Vec<Option<F::Output>> = (0..pending.len()).map(|_| None).collect();
    std::future::poll_fn(move |cx| {
        let mut all_answered = true;
        for (index, call) in pending.iter_mut().enumerate() {
            if answers[index].is_some() {
                continue;
            }
            match call.as_mut().poll(cx) {
                std::task::Poll::Ready(answer) => answers[index] = Some(answer),
                std::task::Poll::Pending => all_answered = false,
            }
        }
        if all_answered {
            std::task::Poll::Ready(
                answers
                    .iter_mut()
                    .map(|answer| answer.take().expect("every call answered"))
                    .collect(),
            )
        } else {
            std::task::Poll::Pending
        }
    })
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

/// Stage the object, the dataset and the job of `row`, and answer the job's name.
async fn given_job(emulator: &Emulator, row: &Row, nth: usize) -> String {
    let case = row.case;
    let key = format!("in/data-{nth}.csv");
    emulator.given_object(BUCKET, &key, DATASET).await;
    let dataset = format!("simultaneous-ds-{nth}");
    let job = format!("simultaneous-job-{nth}");
    let input = json!({"S3InputDefinition": {"Bucket": BUCKET, "Key": key}});
    assert_eq!(
        create_dataset(emulator, &dataset, input).await.status,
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

/// The one `RunId` a burst of starts minted: exactly one answer is a served start, every
/// other is the job's busy refusal, and none of the refusals minted anything.
fn the_one_admitted(case: &str, replies: &[&Reply]) -> String {
    let statuses: Vec<u16> = replies.iter().map(|reply| reply.status).collect();
    let admitted: Vec<&&Reply> = replies
        .iter()
        .filter(|reply| reply.status == 200)
        .collect();
    assert_eq!(
        admitted.len(),
        1,
        "case {case:?}: a job runs at most one run at a time, so exactly one of \
         {} simultaneous starts is admitted, got statuses {statuses:?}",
        replies.len()
    );
    for refused in replies.iter().filter(|reply| reply.status != 200) {
        assert_eq!(
            refused.status, 409,
            "case {case:?}: ConflictException is modelled @httpError(409), got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ConflictException"),
            "case {case:?}: expected ConflictException, got {:?} {:?}",
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            ALREADY_RUNNING,
            "case {case:?}: expected {ALREADY_RUNNING:?}, got {:?}",
            refused.error_message()
        );
        assert!(
            refused.is_absent("RunId"),
            "case {case:?}: a refused start mints no run id, got {:?}",
            refused.member("RunId")
        );
    }
    let run_id = admitted[0].text("RunId");
    assert!(
        !run_id.is_empty(),
        "case {case:?}: the admitted start must mint a RunId, got {:?}",
        admitted[0].body
    );
    run_id
}

#[tokio::test]
async fn exactly_one_of_the_starts_in_flight_at_once_on_one_job_is_admitted() {
    for (nth, row) in rows().iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_object_store_and_iam();
        emulator.given_bucket(BUCKET).await;
        let job = given_job(&emulator, row, nth).await;

        // Every start of the burst is in flight at the same time, and the job admits one.
        let replies = all_at_once((0..row.starts).map(|_| start_job_run(&emulator, &job))).await;
        let first_id = the_one_admitted(case, &replies.iter().collect::<Vec<&Reply>>());

        // The held-off starts recorded nothing: the job holds exactly the run the admitted
        // start recorded, and that run resolves.
        assert_eq!(
            listed_run_ids(&emulator, &job).await,
            vec![first_id.clone()],
            "case {case:?}: the starts that were refused must record no run"
        );
        let run_uri = format!("/jobs/{job}/jobRun/{first_id}");
        let described = emulator.call("GET", &run_uri, None).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: the minted RunId must resolve, got {} {:?}",
            described.status, described.body
        );

        // Nobody asks for the transition: the run reaches the terminal state its own work
        // settled, and that read is the condition this waits for. A burst fired after it is
        // admitted again — exactly once, under an id of its own, which the listing then
        // carries beside the first.
        poll_until_terminal(&emulator, &run_uri).await;
        let again = all_at_once((0..row.starts).map(|_| start_job_run(&emulator, &job))).await;
        let second_id = the_one_admitted(case, &again.iter().collect::<Vec<&Reply>>());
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

/// The window belongs to the JOB whose run it is: one burst spread across two jobs admits
/// one start PER JOB, and each job's run history stays its own.
#[tokio::test]
async fn simultaneous_starts_are_admitted_one_per_job() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    let row = Row {
        case: "one burst across two jobs",
        starts: 3,
        profile: false,
        prefix: "pair-out/",
    };
    let one = given_job(&emulator, &row, 0).await;
    let two = given_job(&emulator, &row, 1).await;

    // Three starts at each job, all six in flight at once.
    let mut fired: Vec<&str> = Vec::new();
    for job in [one.as_str(), two.as_str()] {
        for _ in 0..row.starts {
            fired.push(job);
        }
    }
    let replies = all_at_once(fired.iter().map(|job| start_job_run(&emulator, job))).await;

    for job in [&one, &two] {
        let answers: Vec<&Reply> = replies
            .iter()
            .zip(fired.iter())
            .filter(|(_, fired_at)| *fired_at == job)
            .map(|(reply, _)| reply)
            .collect();
        let case = format!("one burst across two jobs: {job}");
        let admitted = the_one_admitted(&case, &answers);
        assert_eq!(
            listed_run_ids(&emulator, job).await,
            vec![admitted],
            "case {case:?}: each job holds only the run its own admitted start recorded"
        );
    }
}
