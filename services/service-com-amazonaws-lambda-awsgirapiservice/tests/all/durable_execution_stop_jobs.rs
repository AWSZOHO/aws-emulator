// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DURABLE EXECUTION JOB: the bulk stop of a function's executions
//! `StopDurableExecutionsByFunction` starts, the job `GetDurableExecutionJob` and
//! `ListDurableExecutionJobs` report, and the cancellation `CancelDurableExecutionJob` accepts.
//!
//! The rule under test: a stop-by-function call RECORDS a job over the executions of the one
//! function it names — "you get a job ID back right away", `IN_PROGRESS`, counting the
//! executions that matched its filters when it counted them — and when the clock makes the
//! job's work due it stops exactly the executions that satisfy EVERY filter it carries: the
//! statuses it selects ("specify RUNNING, PAUSED, or both […] the job doesn't stop executions
//! in other statuses"), the version it covers ("if you don't specify a version, the job stops
//! the executions of all versions") and the instant it stops before. A dry run "counts the
//! matching executions without stopping them". A cancellation moves the job to `CANCELLING` and
//! then to `CANCELLED` and takes its remaining work away, leaving the executions it had not
//! reached where they are. One active job per version, and a job covering all versions blocks
//! every other job for the function.
//!
//! Every assertion is over real HTTP requests through the router — the invocations that start
//! the executions, the job calls and the reads that check them — so a transition that was never
//! persisted fails here. The rows differ along what the rule generalises over: the status
//! filter (each status on its own and both together), the version the job covers (none, the
//! unpublished version, a published one), whether it is a dry run, and the `StopReason` it
//! carries.
//!
//! The clock-driven half (a job whose work, or whose cancellation, has fallen due) is exercised
//! by moving the stored due instant into the past, so nothing here sleeps or depends on how
//! fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ROLE,
};

/// Where `Invoke`, `CreateAlias` and the job operations are bound under their API dates.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the durable-execution operations of the `2025-12-01` API date are bound.
const DURABLE_URI: &str = "/2025-12-01/functions";

/// Where the operations addressing ONE execution are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The response header `Invoke$DurableExecutionArn` is bound to.
const DURABLE_EXECUTION_ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The request header `Invoke$DurableExecutionName` is bound to.
const DURABLE_EXECUTION_NAME_HEADER: &str = "x-amz-durable-execution-name";

/// A customer managed key ARN satisfying the model's `KMSKeyArn` pattern, which the durable
/// functions here name in their `DurableConfig`.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/durable-executions";

/// The `ExecutionStatus` values this suite asserts on, from
/// `smithy_query(query="shape", shape="ExecutionStatus")`.
const STATUS_RUNNING: &str = "RUNNING";
const STATUS_PAUSED: &str = "PAUSED";
const STATUS_STOPPED: &str = "STOPPED";

/// The `DurableExecutionJobStatus` values this suite asserts on, from
/// `smithy_query(query="shape", shape="DurableExecutionJobStatus")` (`IN_PROGRESS | CANCELLING
/// | CANCELLED | COMPLETED | FAILED | TIMED_OUT`).
const JOB_IN_PROGRESS: &str = "IN_PROGRESS";
const JOB_CANCELLING: &str = "CANCELLING";
const JOB_CANCELLED: &str = "CANCELLED";
const JOB_COMPLETED: &str = "COMPLETED";

/// The one `DurableExecutionJobType` the model declares.
const JOB_TYPE: &str = "StopDurableExecutionsByFunction";

/// The unpublished version label, as the model's `Version` pattern spells it.
const VERSION_LATEST: &str = "$LATEST";

/// Lambda's canonical sentence for a resource that does not exist, which a `JobId` this
/// function holds no job under is answered with.
const RESOURCE_NOT_FOUND: &str = "The resource you requested does not exist.";

/// The sentence the durable-execution API date answers for a function it cannot resolve.
const FUNCTION_NOT_FOUND: &str = "Function not found";

/// Lambda's fixed sentence for a throttled request.
const THROTTLED: &str = "Rate Exceeded.";

/// How far into the past a due instant is moved, so the move the clock owes is observed without
/// waiting for it.
const BACKDATE: Duration = Duration::from_secs(600);

/// The path form of a `DurableExecutionArn`: the label is not greedy, so the slashes the ARN
/// carries are percent-encoded, exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// The message an error answer carries, under whichever of the two spellings the error shape it
/// renders binds it to.
fn message(answer: &Answer) -> Option<String> {
    answer
        .string("Message")
        .or_else(|| answer.string("message"))
}

/// Create the durable function `name`, publishing a version so a qualified execution resolves,
/// and bring it to `Active`.
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Publish": true,
            "DurableConfig": { "KMSKeyArn": KMS_KEY, "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {name}: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// Start a durable execution of `function` named `execution` (with `query` appended to the
/// invocation) and answer the handle the invocation reported.
///
/// The invocation is asynchronous, so the RUN of the handler happens on a task of its own:
/// [`hold_async_delivery`] then moves the instant that run falls due out of the way, which is
/// what keeps the execution live for the rest of the row without anything here waiting.
async fn start_execution(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    query: &str,
    execution: &str,
) -> String {
    let started = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations{query}"),
        "application/octet-stream",
        b"{}".to_vec(),
        &[
            ("x-amz-invocation-type", "Event".to_string()),
            (DURABLE_EXECUTION_NAME_HEADER, execution.to_string()),
        ],
    )
    .await;
    assert_eq!(
        started.status,
        202,
        "case {execution:?}: the invocation must be accepted, got {} {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    hold_async_delivery(engine);
    let arn = started
        .header(DURABLE_EXECUTION_ARN_HEADER)
        .unwrap_or_default();
    assert!(
        !arn.is_empty(),
        "case {execution:?}: the invocation must answer the execution's own ARN, got {}",
        String::from_utf8_lossy(&started.body)
    );
    arn
}

/// `StopDurableExecutionsByFunction` on `reference` (with `query` appended), carrying `body`.
async fn start_job(
    router: &MultiServiceRouter,
    reference: &str,
    query: &str,
    body: &Value,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_URI}/{reference}/durable-executions/stop{query}"),
        body,
    )
    .await
}

/// `GetDurableExecutionJob` on `reference` for the job `job_id` names.
async fn get_job(router: &MultiServiceRouter, reference: &str, job_id: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_URI}/{reference}/durable-execution-jobs/job?JobId={job_id}"),
        &Value::Null,
    )
    .await
}

/// `ListDurableExecutionJobs` on `reference`, with `query` appended.
async fn list_jobs(router: &MultiServiceRouter, reference: &str, query: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_URI}/{reference}/durable-execution-jobs{query}"),
        &Value::Null,
    )
    .await
}

/// `CancelDurableExecutionJob` on `reference` for the job `job_id` names.
async fn cancel_job(router: &MultiServiceRouter, reference: &str, job_id: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_URI}/{reference}/durable-execution-jobs/cancel?JobId={job_id}"),
        &Value::Null,
    )
    .await
}

/// `PauseDurableExecution` on the execution `arn` addresses.
async fn pause(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/pause", in_path(arn)),
        &json!({ "Reason": "paused before the job" }),
    )
    .await
}

/// `GetDurableExecution` on the execution `arn` addresses.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// Move the instant every queued asynchronous invocation's delivery attempt falls due far out,
/// so the RUN of the handler does not settle the execution while the row drives the job.
fn hold_async_delivery(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let far_out = SystemTime::now() + Duration::from_secs(3_600);
    for function in store.functions.values_mut() {
        for invocation in &mut function.async_invocations {
            invocation.attempt_due = far_out;
        }
    }
}

/// Move every pause that is still falling due into the past, so the next read materialises the
/// `RUNNING` -> `PAUSED` transition the clock owes.
fn make_pause_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - BACKDATE;
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.paused_due.is_some() {
                execution.lifecycle.paused_due = Some(past);
            }
        }
    }
}

/// Move the instant every recorded job's own WORK falls due into the past, so the next read
/// materialises the stop that job owes. This is what waiting the job out would do, without
/// waiting.
fn make_job_work_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - BACKDATE;
    for function in store.functions.values_mut() {
        for job in function.durable_execution_jobs.values_mut() {
            if job.work_due.is_some() {
                job.work_due = Some(past);
            }
        }
    }
}

/// Move the instant every accepted cancellation falls due into the past, so the next read
/// materialises the `CANCELLING` -> `CANCELLED` move the clock owes.
fn make_job_cancellation_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - BACKDATE;
    for function in store.functions.values_mut() {
        for job in function.durable_execution_jobs.values_mut() {
            if job.cancelled_due.is_some() {
                job.cancelled_due = Some(past);
            }
        }
    }
}

/// The status a read of the execution `arn` addresses reports.
async fn execution_status(router: &MultiServiceRouter, arn: &str) -> String {
    let read = get_execution(router, arn).await;
    assert_eq!(
        read.status,
        200,
        "the execution must be readable, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.string("Status").unwrap_or_default()
}

/// One row of the stop-job table: the filters the job carries and what it must leave behind.
struct JobCase {
    case: &'static str,
    /// The `Qualifier` query the job carries, and `""` for a job that covers all versions.
    query: &'static str,
    /// The `ExecutionStatuses` filter the job states.
    statuses: &'static [&'static str],
    /// The `DryRun` the job carries.
    dry_run: bool,
    /// The `StopReason` the job carries, and `None` for one that states none.
    stop_reason: Option<&'static str>,
    /// What the `Qualifier` of the recorded job must report, and `None` for a job that covers
    /// all versions.
    reported_qualifier: Option<&'static str>,
    /// The statuses the three executions must be in once the job's work has fallen due, in the
    /// order (running at `$LATEST`, paused at `$LATEST`, running at version 1).
    expected: (&'static str, &'static str, &'static str),
    /// How many executions the job must have counted as matching its filters.
    matched: i64,
}

/// The rows: each status filter on its own and both together, over all versions, over the
/// unpublished version alone and over a published one, and as a dry run.
fn job_cases() -> Vec<JobCase> {
    vec![
        JobCase {
            case: "RUNNING executions of every version",
            query: "",
            statuses: &[STATUS_RUNNING],
            dry_run: false,
            stop_reason: Some("draining the fleet"),
            reported_qualifier: None,
            expected: (STATUS_STOPPED, STATUS_PAUSED, STATUS_STOPPED),
            matched: 2,
        },
        JobCase {
            case: "PAUSED executions of every version",
            query: "",
            statuses: &[STATUS_PAUSED],
            dry_run: false,
            stop_reason: None,
            reported_qualifier: None,
            expected: (STATUS_RUNNING, STATUS_STOPPED, STATUS_RUNNING),
            matched: 1,
        },
        JobCase {
            case: "both statuses of every version",
            query: "",
            statuses: &[STATUS_RUNNING, STATUS_PAUSED],
            dry_run: false,
            stop_reason: Some("both statuses"),
            reported_qualifier: None,
            expected: (STATUS_STOPPED, STATUS_STOPPED, STATUS_STOPPED),
            matched: 3,
        },
        JobCase {
            case: "both statuses of the unpublished version alone",
            query: "?Qualifier=$LATEST",
            statuses: &[STATUS_RUNNING, STATUS_PAUSED],
            dry_run: false,
            stop_reason: None,
            reported_qualifier: Some(VERSION_LATEST),
            expected: (STATUS_STOPPED, STATUS_STOPPED, STATUS_RUNNING),
            matched: 2,
        },
        JobCase {
            case: "RUNNING executions of a published version alone",
            query: "?Qualifier=1",
            statuses: &[STATUS_RUNNING],
            dry_run: false,
            stop_reason: None,
            reported_qualifier: Some("1"),
            expected: (STATUS_RUNNING, STATUS_PAUSED, STATUS_STOPPED),
            matched: 1,
        },
        JobCase {
            case: "a dry run over both statuses of every version",
            query: "",
            statuses: &[STATUS_RUNNING, STATUS_PAUSED],
            dry_run: true,
            stop_reason: Some("counting only"),
            reported_qualifier: None,
            expected: (STATUS_RUNNING, STATUS_PAUSED, STATUS_RUNNING),
            matched: 3,
        },
    ]
}

#[tokio::test]
async fn a_stop_job_stops_exactly_the_executions_its_filters_select() {
    for case in job_cases() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-stop-job";
        create_durable_function(&router, &engine, function).await;

        // Three executions: one running at the unpublished version, one paused at it, and one
        // running at the published version — so every filter the rows state selects a
        // different subset of them.
        let running_latest =
            start_execution(&router, &engine, function, "", "running-at-latest").await;
        let paused_latest =
            start_execution(&router, &engine, function, "", "paused-at-latest").await;
        let running_version =
            start_execution(&router, &engine, function, "?Qualifier=1", "running-at-one").await;
        let accepted = pause(&router, &paused_latest).await;
        assert_eq!(
            accepted.status,
            202,
            "case {:?}: the pause must be accepted, got {} {}",
            case.case,
            accepted.status,
            String::from_utf8_lossy(&accepted.body)
        );
        make_pause_due(&engine);
        assert_eq!(
            (
                execution_status(&router, &running_latest).await,
                execution_status(&router, &paused_latest).await,
                execution_status(&router, &running_version).await,
            ),
            (
                STATUS_RUNNING.to_string(),
                STATUS_PAUSED.to_string(),
                STATUS_RUNNING.to_string(),
            ),
            "case {:?}: the three executions must start out running, paused and running",
            case.case
        );

        let mut body = json!({
            "ExecutionStatuses": case.statuses,
            "DryRun": case.dry_run,
        });
        if let Some(reason) = case.stop_reason {
            body["StopReason"] = json!(reason);
        }
        let started = start_job(&router, function, case.query, &body).await;
        assert_eq!(
            started.status,
            200,
            "case {:?}: the job must be accepted, got {} {}",
            case.case,
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let job_id = started.string("JobId").unwrap_or_default();
        assert_eq!(
            (
                job_id.is_empty(),
                started.string("JobStatus"),
                started.string("JobType"),
                started.json()["StartTimestamp"].is_number(),
            ),
            (
                false,
                Some(JOB_IN_PROGRESS.to_string()),
                Some(JOB_TYPE.to_string()),
                true,
            ),
            "case {:?}: a new job answers its id, IN_PROGRESS, its type and its start instant, \
             got {}",
            case.case,
            String::from_utf8_lossy(&started.body)
        );

        // The recorded job reports the filters it was started with and the executions it
        // counted, and nothing is stopped until its work falls due.
        let read = get_job(&router, function, &job_id).await;
        let details = read.json()["StopDurableExecutionsByFunctionDetails"].clone();
        assert_eq!(
            (
                read.status,
                read.string("JobStatus"),
                read.json()["EndTimestamp"].clone(),
                details["Qualifier"].clone(),
                details["ExecutionStatuses"].clone(),
                details["DryRun"].clone(),
                details["ApproximateExecutionsToStopCount"].clone(),
                details["StoppedExecutionCount"].clone(),
                details["StopReason"].clone(),
            ),
            (
                200,
                Some(JOB_IN_PROGRESS.to_string()),
                Value::Null,
                case.reported_qualifier.map_or(Value::Null, |q| json!(q)),
                json!(case.statuses),
                json!(case.dry_run),
                json!(case.matched),
                json!(0),
                case.stop_reason.map_or(Value::Null, |r| json!(r)),
            ),
            "case {:?}: the job must report the filters it was started with and the executions \
             it counted, got {}",
            case.case,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            (
                execution_status(&router, &running_latest).await,
                execution_status(&router, &paused_latest).await,
                execution_status(&router, &running_version).await,
            ),
            (
                STATUS_RUNNING.to_string(),
                STATUS_PAUSED.to_string(),
                STATUS_RUNNING.to_string(),
            ),
            "case {:?}: a job that has only been recorded must have stopped nothing yet",
            case.case
        );

        // The work the clock owed: exactly the executions the filters select are stopped.
        make_job_work_due(&engine);
        assert_eq!(
            (
                execution_status(&router, &running_latest).await,
                execution_status(&router, &paused_latest).await,
                execution_status(&router, &running_version).await,
            ),
            (
                case.expected.0.to_string(),
                case.expected.1.to_string(),
                case.expected.2.to_string(),
            ),
            "case {:?}: the job must stop exactly the executions its filters select",
            case.case
        );
        let finished = get_job(&router, function, &job_id).await;
        let details = finished.json()["StopDurableExecutionsByFunctionDetails"].clone();
        assert_eq!(
            (
                finished.string("JobStatus"),
                finished.json()["EndTimestamp"].is_number(),
                finished.json()["FailureReason"].clone(),
                details["StoppedExecutionCount"].clone(),
                details["ApproximateExecutionsToStopCount"].clone(),
            ),
            (
                Some(JOB_COMPLETED.to_string()),
                true,
                Value::Null,
                // "For a dry run, this value is 0."
                json!(if case.dry_run { 0 } else { case.matched }),
                json!(case.matched),
            ),
            "case {:?}: the finished job must report what it stopped, got {}",
            case.case,
            String::from_utf8_lossy(&finished.body)
        );
    }
}

#[tokio::test]
async fn a_cancelled_job_leaves_the_executions_it_had_not_reached_where_they_are() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-stop-job-cancel";
    create_durable_function(&router, &engine, function).await;
    let execution = start_execution(&router, &engine, function, "", "cancelled-job").await;

    let started = start_job(
        &router,
        function,
        "",
        &json!({ "ExecutionStatuses": [STATUS_RUNNING] }),
    )
    .await;
    let job_id = started.string("JobId").unwrap_or_default();
    assert_eq!(
        (started.status, started.string("JobStatus")),
        (200, Some(JOB_IN_PROGRESS.to_string())),
        "case \"cancel\": the job must start IN_PROGRESS, got {} {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );

    let cancelled = cancel_job(&router, function, &job_id).await;
    assert_eq!(
        (
            cancelled.status,
            cancelled.string("JobId"),
            cancelled.string("JobStatus"),
            cancelled.string("JobType"),
        ),
        (
            200,
            Some(job_id.clone()),
            Some(JOB_CANCELLING.to_string()),
            Some(JOB_TYPE.to_string()),
        ),
        "case \"cancel\": the cancellation must answer the job as CANCELLING, got {} {}",
        cancelled.status,
        String::from_utf8_lossy(&cancelled.body)
    );

    // The job's own work is no longer owed: a clock that reaches the instant the job would
    // have done it stops nothing.
    make_job_work_due(&engine);
    assert_eq!(
        execution_status(&router, &execution).await,
        STATUS_RUNNING.to_string(),
        "case \"cancel\": a cancelled job must stop no execution it had not reached"
    );

    // A repeat while the cancellation is still falling due "returns a successful response with
    // the current status".
    let repeat = cancel_job(&router, function, &job_id).await;
    assert_eq!(
        (repeat.status, repeat.string("JobStatus")),
        (200, Some(JOB_CANCELLING.to_string())),
        "case \"cancel\": a repeat must answer the current status, got {} {}",
        repeat.status,
        String::from_utf8_lossy(&repeat.body)
    );

    make_job_cancellation_due(&engine);
    let read = get_job(&router, function, &job_id).await;
    assert_eq!(
        (
            read.status,
            read.string("JobStatus"),
            read.json()["EndTimestamp"].is_number(),
        ),
        (200, Some(JOB_CANCELLED.to_string()), true),
        "case \"cancel\": the clock must make the job CANCELLED, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        execution_status(&router, &execution).await,
        STATUS_RUNNING.to_string(),
        "case \"cancel\": a cancelled job must leave its executions where they are"
    );
    let after = cancel_job(&router, function, &job_id).await;
    assert_eq!(
        (after.status, after.string("JobStatus")),
        (200, Some(JOB_CANCELLED.to_string())),
        "case \"cancel\": a cancellation of an already cancelled job must answer its status, \
         got {} {}",
        after.status,
        String::from_utf8_lossy(&after.body)
    );
}

#[tokio::test]
async fn a_cancellation_of_a_finished_job_conflicts() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-stop-job-finished";
    create_durable_function(&router, &engine, function).await;

    let started = start_job(
        &router,
        function,
        "",
        &json!({ "ExecutionStatuses": [STATUS_RUNNING] }),
    )
    .await;
    let job_id = started.string("JobId").unwrap_or_default();
    make_job_work_due(&engine);
    let finished = get_job(&router, function, &job_id).await;
    assert_eq!(
        finished.string("JobStatus"),
        Some(JOB_COMPLETED.to_string()),
        "case \"finished\": the job must have completed, got {}",
        String::from_utf8_lossy(&finished.body)
    );

    let refused = cancel_job(&router, function, &job_id).await;
    assert_eq!(
        (
            refused.status,
            refused.error_code().contains("ResourceConflictException"),
            message(&refused),
        ),
        (
            409,
            true,
            Some(format!(
                "The durable execution job {job_id} is {JOB_COMPLETED}: this operation is only \
                 valid for a durable execution job that is IN_PROGRESS, CANCELLING or CANCELLED"
            )),
        ),
        "case \"finished\": cancelling a finished job must conflict, got {} {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );
}

#[tokio::test]
async fn one_active_job_blocks_another_over_the_same_versions() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-stop-job-conflict";
    create_durable_function(&router, &engine, function).await;
    let filters = json!({ "ExecutionStatuses": [STATUS_RUNNING] });

    // A job over ONE version blocks another over that version, and leaves another version's
    // own job free to start.
    let first = start_job(&router, function, "?Qualifier=$LATEST", &filters).await;
    let first_id = first.string("JobId").unwrap_or_default();
    assert_eq!(
        first.status,
        200,
        "case \"one version\": the first job must be accepted, got {} {}",
        first.status,
        String::from_utf8_lossy(&first.body)
    );
    let same = start_job(&router, function, "?Qualifier=$LATEST", &filters).await;
    assert_eq!(
        (
            same.status,
            same.error_code().contains("ResourceConflictException"),
            message(&same),
        ),
        (
            409,
            true,
            Some(format!(
                "The durable execution job {first_id} is {JOB_IN_PROGRESS}: a function version \
                 can have one active job, and a job that covers all versions blocks every other \
                 job for the function"
            )),
        ),
        "case \"one version\": a second job over the same version must conflict, got {} {}",
        same.status,
        String::from_utf8_lossy(&same.body)
    );
    let other = start_job(&router, function, "?Qualifier=1", &filters).await;
    assert_eq!(
        other.status,
        200,
        "case \"another version\": a job over another version must be accepted, got {} {}",
        other.status,
        String::from_utf8_lossy(&other.body)
    );
    // ... and a job covering ALL versions is blocked while either of those is active.
    let all = start_job(&router, function, "", &filters).await;
    assert_eq!(
        (
            all.status,
            all.error_code().contains("ResourceConflictException"),
        ),
        (409, true),
        "case \"all versions\": a job covering all versions must be blocked by an active one, \
         got {} {}",
        all.status,
        String::from_utf8_lossy(&all.body)
    );

    // Once the active jobs have finished, a job covering all versions starts — and then blocks
    // every other job for the function.
    make_job_work_due(&engine);
    let all = start_job(&router, function, "", &filters).await;
    assert_eq!(
        all.status,
        200,
        "case \"all versions\": a job must start once nothing else is active, got {} {}",
        all.status,
        String::from_utf8_lossy(&all.body)
    );
    let blocked = start_job(&router, function, "?Qualifier=1", &filters).await;
    assert_eq!(
        (
            blocked.status,
            blocked.error_code().contains("ResourceConflictException"),
        ),
        (409, true),
        "case \"all versions\": a job covering all versions must block one over a version, got \
         {} {}",
        blocked.status,
        String::from_utf8_lossy(&blocked.body)
    );
}

#[tokio::test]
async fn the_accounts_active_jobs_are_bounded_in_each_region() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let filters = json!({ "ExecutionStatuses": [STATUS_RUNNING] });
    // "An account can have up to 5 active jobs in each Amazon Web Services Region."
    let limit = 5;
    for index in 0..limit {
        let function = format!("durable-stop-job-limit-{index}");
        create_durable_function(&router, &engine, &function).await;
        let started = start_job(&router, &function, "", &filters).await;
        assert_eq!(
            started.status,
            200,
            "case \"job {index}\": a job inside the account's limit must be accepted, got {} {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
    }
    let function = "durable-stop-job-limit-past";
    create_durable_function(&router, &engine, function).await;
    let refused = start_job(&router, function, "", &filters).await;
    assert_eq!(
        (
            refused.status,
            refused.error_code().contains("TooManyRequestsException"),
            refused.string("Reason"),
            message(&refused),
        ),
        (
            429,
            true,
            Some("ConcurrentJobLimitExceeded".to_string()),
            Some(THROTTLED.to_string()),
        ),
        "case \"past the limit\": a job past the account's active-job limit must be throttled, \
         got {} {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );

    // The limit counts ACTIVE jobs: once the ones in flight have finished, a job starts again.
    make_job_work_due(&engine);
    let accepted = start_job(&router, function, "", &filters).await;
    assert_eq!(
        accepted.status,
        200,
        "case \"after the limit\": a job must be accepted once none is active, got {} {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
}

#[tokio::test]
async fn the_listing_reports_the_functions_jobs_newest_first() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-stop-job-listing";
    create_durable_function(&router, &engine, function).await;

    // Three jobs, each started once the one before it has finished: a dry run over all
    // versions, a stop over the unpublished version, and a stop over the published one.
    let mut jobs: Vec<String> = Vec::new();
    for (query, dry_run) in [("", true), ("?Qualifier=$LATEST", false), ("?Qualifier=1", false)] {
        let started = start_job(
            &router,
            function,
            query,
            &json!({ "ExecutionStatuses": [STATUS_RUNNING], "DryRun": dry_run }),
        )
        .await;
        assert_eq!(
            started.status,
            200,
            "case {query:?}: the job must be accepted, got {} {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        jobs.push(started.string("JobId").unwrap_or_default());
        make_job_work_due(&engine);
    }

    let listed = list_jobs(&router, function, "").await;
    let ids: Vec<String> = listed.json()["Jobs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|job| job["JobId"].as_str().unwrap_or_default().to_string())
        .collect();
    let newest_first: Vec<String> = jobs.iter().rev().cloned().collect();
    assert_eq!(
        (listed.status, ids.clone(), listed.json()["NextMarker"].clone()),
        (200, newest_first.clone(), Value::Null),
        "case \"every job\": the listing must report every job of the function newest first, \
         got {}",
        String::from_utf8_lossy(&listed.body)
    );

    // A version-scoped listing reports only the jobs started for that version, never one that
    // covers all versions.
    let scoped = list_jobs(&router, function, "?Qualifier=1").await;
    assert_eq!(
        (
            scoped.status,
            scoped.json()["Jobs"]
                .as_array()
                .map(|jobs| jobs
                    .iter()
                    .map(|job| job["JobId"].as_str().unwrap_or_default().to_string())
                    .collect::<Vec<String>>())
                .unwrap_or_default(),
        ),
        (200, vec![jobs[2].clone()]),
        "case \"one version\": the listing must report only that version's jobs, got {}",
        String::from_utf8_lossy(&scoped.body)
    );

    // The filters select on what the jobs recorded: their status, their type and whether they
    // are dry runs.
    let dry = list_jobs(&router, function, "?DryRun=true").await;
    assert_eq!(
        (
            dry.status,
            dry.json()["Jobs"]
                .as_array()
                .map(|jobs| jobs
                    .iter()
                    .map(|job| job["JobId"].as_str().unwrap_or_default().to_string())
                    .collect::<Vec<String>>())
                .unwrap_or_default(),
        ),
        (200, vec![jobs[0].clone()]),
        "case \"dry runs\": the listing must report only the dry-run jobs, got {}",
        String::from_utf8_lossy(&dry.body)
    );
    let by_status = list_jobs(
        &router,
        function,
        &format!("?JobStatuses={JOB_CANCELLED}&JobType={JOB_TYPE}"),
    )
    .await;
    assert_eq!(
        (by_status.status, by_status.json()["Jobs"].clone()),
        (200, json!([])),
        "case \"a status nothing is in\": the listing must report no job, got {}",
        String::from_utf8_lossy(&by_status.body)
    );

    // One page at a time, continued by the marker the page before it answered.
    let first = list_jobs(&router, function, "?MaxItems=1").await;
    let marker = first.string("NextMarker").unwrap_or_default();
    assert_eq!(
        (
            first.status,
            first.json()["Jobs"].as_array().map(Vec::len),
            marker.clone(),
        ),
        (200, Some(1), newest_first[0].clone()),
        "case \"one page\": the page must report one job and the marker to continue after it, \
         got {}",
        String::from_utf8_lossy(&first.body)
    );
    let second = list_jobs(&router, function, &format!("?MaxItems=1&Marker={marker}")).await;
    assert_eq!(
        (
            second.status,
            second.json()["Jobs"]
                .as_array()
                .and_then(|jobs| jobs.first().cloned())
                .map(|job| job["JobId"].as_str().unwrap_or_default().to_string()),
        ),
        (200, Some(newest_first[1].clone())),
        "case \"the next page\": the marker must continue after the job it names, got {}",
        String::from_utf8_lossy(&second.body)
    );
}

#[tokio::test]
async fn a_job_operation_refuses_what_it_cannot_resolve() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-stop-job-refusals";
    create_durable_function(&router, &engine, function).await;
    let started = start_job(
        &router,
        function,
        "?Qualifier=1",
        &json!({ "ExecutionStatuses": [STATUS_RUNNING] }),
    )
    .await;
    let job_id = started.string("JobId").unwrap_or_default();

    // A job id this function holds nothing under.
    let unknown = get_job(&router, function, "no-such-job").await;
    assert_eq!(
        (
            unknown.status,
            unknown.error_code().contains("ResourceNotFoundException"),
            message(&unknown),
        ),
        (404, true, Some(RESOURCE_NOT_FOUND.to_string())),
        "case \"unknown job\": the read must answer the canonical not-found, got {} {}",
        unknown.status,
        String::from_utf8_lossy(&unknown.body)
    );

    // A request naming a version the job was not started for: "if the job wasn't started for
    // that version or covers all versions, this operation returns a ResourceNotFoundException".
    let other_version = get_job(&router, &format!("{function}:$LATEST"), &job_id).await;
    assert_eq!(
        (
            other_version.status,
            message(&other_version),
        ),
        (404, Some(RESOURCE_NOT_FOUND.to_string())),
        "case \"another version\": a job of another version must not be reachable, got {} {}",
        other_version.status,
        String::from_utf8_lossy(&other_version.body)
    );
    let at_its_version = get_job(&router, &format!("{function}:1"), &job_id).await;
    assert_eq!(
        (at_its_version.status, at_its_version.string("JobId")),
        (200, Some(job_id.clone())),
        "case \"its own version\": the job must be reachable at the version it covers, got {} {}",
        at_its_version.status,
        String::from_utf8_lossy(&at_its_version.body)
    );

    // A function this account does not hold.
    for answer in [
        get_job(&router, "no-such-function", &job_id).await,
        list_jobs(&router, "no-such-function", "").await,
        cancel_job(&router, "no-such-function", &job_id).await,
        start_job(
            &router,
            "no-such-function",
            "",
            &json!({ "ExecutionStatuses": [STATUS_RUNNING] }),
        )
        .await,
    ] {
        assert_eq!(
            (
                answer.status,
                answer.error_code().contains("ResourceNotFoundException"),
                message(&answer),
            ),
            (404, true, Some(FUNCTION_NOT_FOUND.to_string())),
            "case \"absent function\": every job operation must answer the durable API date's \
             own not-found, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
    }

    // A marker the listing never issued.
    let marker = list_jobs(&router, function, "?Marker=not-a-marker").await;
    assert_eq!(
        (
            marker.status,
            marker.error_code().contains("InvalidParameterValueException"),
            message(&marker),
        ),
        (400, true, Some("Invalid Marker".to_string())),
        "case \"an unissued marker\": the listing must refuse it, got {} {}",
        marker.status,
        String::from_utf8_lossy(&marker.body)
    );
}
