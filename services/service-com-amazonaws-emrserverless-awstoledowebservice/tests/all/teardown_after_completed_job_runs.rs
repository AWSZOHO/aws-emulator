// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENTED TEARDOWN over work that really ran: the COMPLETED branch of
//! `StopApplication`'s precondition, and that branch beside the cancelled one.
//!
//! RULE: "All scheduled and running jobs must be completed or cancelled before stopping an
//! application." A job run satisfies that sentence in either of two ways — it COMPLETED, by
//! reaching a `JobRunState` it never leaves, whatever its own work came to, or its
//! `CancelJobRun` was ACCEPTED — and a stop is admitted once every run of the application
//! satisfies it one way or the other, refused while any run satisfies it neither way (naming
//! exactly those runs), and an admitted stop carries the application to the terminal
//! `STOPPED` within a span a polling client observes, after which `DeleteApplication` is
//! accepted on it.
//!
//! The suites beside this one drive the CANCELLED branch (`stop_application_after_cancel.rs`,
//! `concurrent_submission_teardown.rs`), where every run of the application is cancelled in
//! flight. The rows here drive the COMPLETED branch with job runs whose submitted program was
//! really EXECUTED, so what each run completed as is what running its own work answered: they
//! differ along how many runs the application holds, what each run's program came to (a
//! program that ran to its end, one that raised), who started the application (`StartApplication`
//! or the submits themselves through `autoStartConfiguration`), and — in the second test — the
//! two ways of satisfying the precondition together on one application.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`)
//! beside the object store a submitted program is read from, and every wait is on a CONDITION,
//! polled for until it holds or a generous deadline passes: nothing here waits a span out and
//! nothing asserts on elapsed time.

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator, get_application, get_job_run,
    given_spark_bucket, minimal_create, put_object, settled_job_run, start_application,
    start_job_run, stop_application, EXECUTION_ROLE, SPARK_BUCKET,
};
use super::concurrent_submission_teardown::poll_until_state;

/// The fixed sentence a stop refused on this precondition carries, up to and including the
/// colon the job run ids follow. Written out here rather than read from `crate::state`, so a
/// wrong sentence in `src/` cannot make this suite pass.
const NOT_CANCELLED_PREFIX: &str = "Application has job runs that are not completed or cancelled: ";

/// The refusal a cancellation of a run that has already FINISHED carries — written out here
/// for the same reason.
const NOT_CANCELLABLE: &str = "Job run is not in a cancellable state";

/// A program that COMPUTES through the Spark runtime a submitted program runs on and then
/// ends, so the run that ran it completes as the modelled success.
const PROGRAM_THAT_RUNS_TO_ITS_END: &str = r#"
from pyspark.sql import SparkSession

spark = SparkSession.builder.appName("teardown-sum").getOrCreate()
total = spark.sparkContext.parallelize(range(1, 5), 2).map(lambda value: value * 3).sum()
if total != 30:
    raise AssertionError("the partitions did not add up: %s" % (total,))
spark.stop()
"#;

/// The exception the raising program ends on, and the message it carries: what the run that
/// ran it must report, because the failure is the PROGRAM's and not this emulator's.
const RAISED_TYPE: &str = "ValueError";
const RAISED_MESSAGE: &str = "the report has no rows to write";

/// ... and that program, which raises it after its session has run a job.
const PROGRAM_THAT_RAISES: &str = r#"
from pyspark.sql import SparkSession

spark = SparkSession.builder.appName("teardown-raiser").getOrCreate()
rows = spark.sparkContext.parallelize([1, 2], 1).map(lambda value: value + 1).collect()
raise ValueError("the report has no rows to write")
"#;

/// What one run's submitted program does, and therefore the state that run completes in.
#[derive(Clone, Copy, Debug)]
enum Work {
    /// A program that computes and ends.
    RunsToItsEnd,
    /// A program that raises.
    Raises,
}

impl Work {
    /// The program the run submits.
    fn program(self) -> &'static str {
        match self {
            Work::RunsToItsEnd => PROGRAM_THAT_RUNS_TO_ITS_END,
            Work::Raises => PROGRAM_THAT_RAISES,
        }
    }

    /// The terminal `JobRunState` running that program answers with.
    fn completed_state(self) -> &'static str {
        match self {
            Work::RunsToItsEnd => "SUCCESS",
            Work::Raises => "FAILED",
        }
    }
}

/// Stage one run's program in the object store and submit it, answering the job run id.
async fn submit(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    ordinal: usize,
    work: Work,
) -> String {
    let key = format!("teardown/{ordinal}/program.py");
    put_object(router, &key, Bytes::from(work.program().to_string())).await;
    let answer = start_job_run(
        router,
        application_id,
        json!({
            "clientToken": format!("job-teardown-{ordinal}"),
            "executionRoleArn": EXECUTION_ROLE,
            "jobDriver": {
                "sparkSubmit": { "entryPoint": format!("s3://{SPARK_BUCKET}/{key}") }
            },
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: StartJobRun {ordinal} expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .at("/jobRunId")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The state one job run reports now.
async fn job_run_state(
    router: &MultiServiceRouter,
    application_id: &str,
    job_run_id: &str,
) -> String {
    get_job_run(router, application_id, job_run_id)
        .await
        .at("/jobRun/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Read one run back once it has come to REST, and assert it completed as running its own
/// program answered.
async fn completed_as(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    job_run_id: &str,
    ordinal: usize,
    work: Work,
) {
    let settled = settled_job_run(router, application_id, job_run_id).await;
    let state = settled
        .at("/jobRun/state")
        .as_str()
        .unwrap_or_default()
        .to_string();
    let details = settled
        .at("/jobRun/stateDetails")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        state,
        work.completed_state(),
        "case {case:?}: run {ordinal} must complete as running {work:?} answered, got {state:?} \
         with {details:?}"
    );
    if matches!(work, Work::Raises) {
        for carried in [RAISED_TYPE, RAISED_MESSAGE] {
            assert!(
                details.contains(carried),
                "case {case:?}: run {ordinal} must report its program's own {carried:?}, got \
                 {details:?}"
            );
        }
    }
}

/// One row: what each run of the application submits, in submission order.
struct Row {
    case: &'static str,
    work: &'static [Work],
}

/// The rows, spanning how many runs the application holds and what each run's work came to.
const ROWS: &[Row] = &[
    Row {
        case: "one run whose program ran to its end",
        work: &[Work::RunsToItsEnd],
    },
    Row {
        case: "two runs, one whose program ran to its end and one that raised",
        work: &[Work::RunsToItsEnd, Work::Raises],
    },
];

/// The whole table: while the submitted work is still in flight the stop is refused naming
/// exactly those runs, and once every run has COMPLETED — with no cancellation anywhere, and
/// a cancel of such a run refused — the stop is admitted and carries the application to
/// `STOPPED`, which leaves it deletable.
#[tokio::test]
async fn a_stop_is_admitted_once_every_job_run_has_completed() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        given_spark_bucket(&router).await;

        let created = create_application(&router, minimal_create("tok-completed-teardown")).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateApplication expected 200, got {} with {:?}",
            created.status, created.body
        );
        let application_id = created
            .at("/applicationId")
            .as_str()
            .unwrap_or_default()
            .to_string();
        poll_until_state(&router, case, &application_id, "CREATED").await;
        let started = start_application(&router, &application_id).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartApplication expected 200, got {} with {:?}",
            started.status, started.body
        );
        poll_until_state(&router, case, &application_id, "STARTED").await;

        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.work.len());
        for (ordinal, work) in row.work.iter().enumerate() {
            job_run_ids.push(submit(&router, case, &application_id, ordinal, *work).await);
        }

        // The work is in flight: every run satisfies the precondition NEITHER way, so the
        // stop is refused and names exactly those runs.
        let mut in_flight = job_run_ids.clone();
        in_flight.sort();
        let refused = stop_application(&router, &application_id).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a stop over runs still in flight expected 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.at("/message"),
            json!(format!("{NOT_CANCELLED_PREFIX}{}", in_flight.join(", "))),
            "case {case:?}: the refusal must name exactly the runs that are neither completed \
             nor cancelled, got {:?}",
            refused.at("/message")
        );

        // Each run then comes to rest on what running its own program answered.
        for (ordinal, work) in row.work.iter().enumerate() {
            completed_as(
                &router,
                case,
                &application_id,
                &job_run_ids[ordinal],
                ordinal,
                *work,
            )
            .await;
        }

        // A run that has COMPLETED is past cancelling, so the caller has no cancel to issue
        // for it — which is what shows the stop below is admitted on the completion itself.
        let late_cancel = cancel_job_run(&router, &application_id, &job_run_ids[0], "").await;
        assert_eq!(
            late_cancel.status, 400,
            "case {case:?}: cancelling a completed run expected 400, got {} with {:?}",
            late_cancel.status, late_cancel.body
        );
        assert_eq!(
            late_cancel.at("/message"),
            json!(NOT_CANCELLABLE),
            "case {case:?}: cancelling a completed run must state the condition, got {:?}",
            late_cancel.at("/message")
        );

        let stopped = stop_application(&router, &application_id).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: StopApplication must be admitted once every run has completed, got \
             {} with {:?}",
            stopped.status, stopped.body
        );
        assert!(
            stopped.body.is_null()
                || stopped
                    .body
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty),
            "case {case:?}: StopApplication's output shape is empty, got {:?}",
            stopped.body
        );

        poll_until_state(&router, case, &application_id, "STOPPED").await;
        let deleted = delete_application(&router, &application_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        let after = get_application(&router, &application_id).await;
        assert_eq!(
            after.at("/application/state"),
            json!("TERMINATED"),
            "case {case:?}: the deleted application must report the terminal state, got {:?}",
            after.at("/application/state")
        );
    }
}

/// The two ways of satisfying the precondition TOGETHER on one application, which the rows
/// above and the cancel-only suites each drive on their own: two runs that completed on their
/// own beside one whose cancellation was accepted and whose caller asked for a shutdown grace
/// far longer than this suite, so the stop is admitted while that run is still `CANCELLING`
/// rather than on a terminal state that happened to fall due. The application is started by
/// the submits themselves, through `autoStartConfiguration`.
#[tokio::test]
async fn a_stop_is_admitted_over_completed_and_cancelling_runs_together() {
    let case = "two completed runs beside one whose cancel was accepted";
    let router = emulator();
    given_spark_bucket(&router).await;

    let created = create_application(
        &router,
        json!({
            "clientToken": "tok-mixed-teardown",
            "releaseLabel": "emr-7.0.0",
            "type": "SPARK",
            "autoStartConfiguration": { "enabled": true },
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateApplication expected 200, got {} with {:?}",
        created.status, created.body
    );
    let application_id = created
        .at("/applicationId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    poll_until_state(&router, case, &application_id, "CREATED").await;

    // Two runs left to finish on their own, submitted to an application they start
    // themselves.
    let completing = [Work::RunsToItsEnd, Work::Raises];
    let mut completed_ids: Vec<String> = Vec::with_capacity(completing.len());
    for (ordinal, work) in completing.iter().enumerate() {
        completed_ids.push(submit(&router, case, &application_id, ordinal, *work).await);
    }
    for (ordinal, work) in completing.iter().enumerate() {
        completed_as(
            &router,
            case,
            &application_id,
            &completed_ids[ordinal],
            ordinal,
            *work,
        )
        .await;
    }

    // ... and one more run, still in flight, whose cancellation is ACCEPTED.
    let cancelled_id = submit(
        &router,
        case,
        &application_id,
        completing.len(),
        Work::RunsToItsEnd,
    )
    .await;
    let cancelled = cancel_job_run(
        &router,
        &application_id,
        &cancelled_id,
        "?shutdownGracePeriodInSeconds=1800",
    )
    .await;
    assert_eq!(
        cancelled.status, 200,
        "case {case:?}: CancelJobRun expected 200, got {} with {:?}",
        cancelled.status, cancelled.body
    );
    assert_eq!(
        cancelled.at("/jobRunId"),
        json!(cancelled_id),
        "case {case:?}: CancelJobRun must answer the required jobRunId, got {:?}",
        cancelled.at("/jobRunId")
    );
    let state = job_run_state(&router, &application_id, &cancelled_id).await;
    assert_eq!(
        state, "CANCELLING",
        "case {case:?}: the cancelled run keeps the grace its caller asked for, got {state:?}"
    );

    let stopped = stop_application(&router, &application_id).await;
    assert_eq!(
        stopped.status, 200,
        "case {case:?}: StopApplication must be admitted when every run has completed or had \
         its cancel accepted, got {} with {:?}",
        stopped.status, stopped.body
    );
    poll_until_state(&router, case, &application_id, "STOPPED").await;

    let still_cancelling = job_run_state(&router, &application_id, &cancelled_id).await;
    assert_eq!(
        still_cancelling, "CANCELLING",
        "case {case:?}: the stop must be admitted on the ACCEPTED cancel, with the run still \
         cancelling, got {still_cancelling:?}"
    );

    let deleted = delete_application(&router, &application_id).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
        deleted.status, deleted.body
    );
    let after = get_application(&router, &application_id).await;
    assert_eq!(
        after.at("/application/state"),
        json!("TERMINATED"),
        "case {case:?}: the deleted application must report the terminal state, got {:?}",
        after.at("/application/state")
    );
}
