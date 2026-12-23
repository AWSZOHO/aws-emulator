// SPDX-License-Identifier: CC0-1.0

//! A Step Functions `Task` state that asks for the run-a-job (`.sync`) integration pattern
//! over AWS Batch: the job the state submits is Batch's own, and the execution's end is that
//! job's end.
//!
//! The rule under test: **a `Task` state whose `Resource` names an optimized service
//! integration AWS publishes makes that integration's own API call — recording the HANDOVER
//! (`TaskScheduled`, naming the kind of resource, the action and the document the state
//! built), the START and the outcome in the execution's history — and, for the run-a-job
//! pattern, parks the execution at the job that call started until the invoked service
//! reports the job finished, resolving the task from that report: a job that did its work
//! succeeds the task WITH the report, and one that ended without doing its work fails it
//! under the Amazon States Language's own `States.TaskFailed` carrying that report as the
//! cause.**
//!
//! Two crates have to agree for that to hold — Step Functions submits the job, polls it and
//! resolves the task, while AWS Batch places the job, runs its container and reports it — so
//! the suite lives here rather than in either of them. Amazon ECS, Amazon VPC and CloudWatch
//! Logs are mounted beside them because a placed Fargate job's container IS an Amazon ECS
//! task in a VPC subnet, writing to a log stream.
//!
//! The rows differ along what the rule generalises over: how the job's container ends (a
//! program that exits 0, one that exits non-zero), the revision of the pattern the `Resource`
//! asks for (`.sync` and `.sync:2`), and whether the state names the job's work through the
//! definition alone or overrides the container's command in the submission's own parameters.
//!
//! Nothing here asserts a value this emulator invented: the job is read back through Batch's
//! own `DescribeJobs` under the id the task's `TaskSubmitted` event reported, and the outcome
//! asserted on is what `DescribeExecution` reports. Every wait looks again for the CONDITION
//! until a generous deadline passes.
//!
//! The Batch estate (its network, its compute environment, its queue and the calls that read
//! a job) is the one `batch_job_dependency_gate` builds, reached through that suite rather
//! than built again here.

use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::batch_job_dependency_gate::{
    described, estate, network_of, register_definition, DEADLINE, FAILED, POLL_INTERVAL, QUEUE,
    REGION, SUCCEEDED,
};

/// The `ExecutionStatus` members this suite asserts on (`smithy_query(query="shape",
/// shape="ExecutionStatus")`), spelled out rather than imported, so a wrong constant in the
/// implementation cannot make the suite pass.
const RUNNING: &str = "RUNNING";
const EXECUTION_SUCCEEDED: &str = "SUCCEEDED";
const EXECUTION_FAILED: &str = "FAILED";

/// The Amazon States Language error name a task whose own work failed reports, which a
/// definition's `Retry` and `Catch` match on.
const TASK_FAILED: &str = "States.TaskFailed";

/// The service integration the `Resource` of every row names, and the kind of resource and
/// the action its history events report it as ("the service name of the resource in a task
/// state" and "the action of the resource called by a task state",
/// `smithy_query(query="shape",shape="TaskScheduledEventDetails")`).
const RESOURCE_TYPE: &str = "batch";
const SUBMIT_JOB_ACTION: &str = "submitJob";

/// Step Functions beside the Batch estate's own services, all on ONE engine, the way
/// `core/router/src/lib.rs` mounts every service: the job a task submits is Batch's, the task
/// it runs as is Amazon ECS's, the subnet and security group its placement names are Amazon
/// VPC's, and the stream its container writes to is CloudWatch Logs'.
///
/// Request authentication is off, as in every other suite here; the in-process callback Step
/// Functions makes signs its own request either way, and its credential scope is what routes
/// it.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(engine),
    );
    router
}

/// One Step Functions call (awsJson1_0, `AWSStepFunctions.<Operation>`), requiring a 200.
async fn sfn(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("states.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/states/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&payload).into_owned()));
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Step Functions {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// The text a member of a document carries.
fn string(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {name:?} in {body}"))
        .to_string()
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The pattern revision the `Resource` asks for, written after the action.
    pattern: &'static str,
    /// The command the job DEFINITION declares.
    declared: &'static [&'static str],
    /// The command the submission's own parameters override it with, and `None` for a row
    /// whose work is the definition's alone.
    overridden: Option<&'static [&'static str]>,
    /// The `JobStatus` the job comes to rest in, and the `ExecutionStatus` the execution
    /// waiting at it then reports.
    job_status: &'static str,
    execution_status: &'static str,
}

/// The table. Its rows differ along what the rule generalises over — see the module header.
const ROWS: &[Row] = &[
    Row {
        case: "a job whose container exits 0",
        pattern: "sync",
        declared: &["sh", "-c", "echo the batch job ran && exit 0"],
        overridden: None,
        job_status: SUCCEEDED,
        execution_status: EXECUTION_SUCCEEDED,
    },
    Row {
        case: "a job whose container exits non-zero",
        pattern: "sync",
        declared: &["sh", "-c", "echo the batch job gave up && exit 7"],
        overridden: None,
        job_status: FAILED,
        execution_status: EXECUTION_FAILED,
    },
    Row {
        case: "the pattern's second revision over a job that exits 0",
        pattern: "sync:2",
        declared: &["sh", "-c", "exit 0"],
        overridden: None,
        job_status: SUCCEEDED,
        execution_status: EXECUTION_SUCCEEDED,
    },
    Row {
        case: "a container command the submission's own parameters override",
        pattern: "sync",
        declared: &["sh", "-c", "exit 0"],
        overridden: Some(&["sh", "-c", "exit 9"]),
        job_status: FAILED,
        execution_status: EXECUTION_FAILED,
    },
];

/// The `Parameters` the `Task` state of `row` builds, which IS `SubmitJob`'s request: the
/// members an integration's parameters are written in, PascalCase.
fn parameters(row: &Row, index: usize, definition: &str) -> Value {
    let mut built = json!({
        "JobName": format!("sfn-batch-sync-job-{index}"),
        "JobQueue": QUEUE,
        "JobDefinition": definition,
    });
    if let Some(command) = row.overridden {
        built["ContainerOverrides"] = json!({ "Command": command });
    }
    built
}

/// Create the state machine of `row` and answer its ARN.
async fn create_machine(
    router: &MultiServiceRouter,
    row: &Row,
    index: usize,
    definition: &str,
) -> String {
    let created = sfn(
        router,
        row.case,
        "CreateStateMachine",
        &json!({
            "name": format!("sfn-batch-sync-{index}"),
            "definition": json!({
                "StartAt": "Job",
                "States": {
                    "Job": {
                        "Type": "Task",
                        "Resource": format!(
                            "arn:aws:states:::{RESOURCE_TYPE}:{SUBMIT_JOB_ACTION}.{}",
                            row.pattern
                        ),
                        "Parameters": parameters(row, index, definition),
                        "End": true
                    }
                }
            })
            .to_string(),
            "roleArn": format!(
                "arn:aws:iam::{}:role/StepFunctionsBatchRole",
                engine::EMULATOR_ACCOUNT_ID
            ),
        }),
    )
    .await;
    string(row.case, &created, "stateMachineArn")
}

/// The events `GetExecutionHistory` reports for `execution_arn`.
async fn history(router: &MultiServiceRouter, case: &str, execution_arn: &str) -> Vec<Value> {
    let answered = sfn(
        router,
        case,
        "GetExecutionHistory",
        &json!({ "executionArn": execution_arn }),
    )
    .await;
    answered["events"].as_array().cloned().unwrap_or_default()
}

/// The types of those events, in the order the history reports them.
fn types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The one event of `kind` the history carries.
fn event_of<'a>(case: &str, events: &'a [Value], kind: &str) -> &'a Value {
    let found: Vec<&Value> = events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some(kind))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one {kind} event, got {:?}",
        types(events)
    );
    found[0]
}

/// The execution once it has left `RUNNING`: the span its job is held for is the invoked
/// service's own, so this waits for the CONDITION rather than for a stretch of time.
async fn settled_execution(
    router: &MultiServiceRouter,
    case: &str,
    execution_arn: &str,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = sfn(
            router,
            case,
            "DescribeExecution",
            &json!({ "executionArn": execution_arn }),
        )
        .await;
        if reported.get("status").and_then(Value::as_str) != Some(RUNNING) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to leave {RUNNING}, last {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The history once the task's submission is recorded, which is what carries the id of the
/// job the starting call accepted.
async fn submitted_history(
    router: &MultiServiceRouter,
    case: &str,
    execution_arn: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let events = history(router, case, execution_arn).await;
        if types(&events).iter().any(|kind| kind == "TaskSubmitted") {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task's submission in the history, got {:?}",
            types(&events)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The document an event's `details` member carries under `member`.
fn details<'a>(case: &str, event: &'a Value, member: &str) -> &'a Value {
    event
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: expected {member:?} in {event}"))
}

/// RULE: a `.sync` `Task` state over the optimized Batch integration records the handover,
/// the start and the submission of its call, parks at the job that call started, and ends as
/// that job ended — with the job's own report as the task's result or as the failure's cause.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_batch_task_records_its_handover_and_ends_as_its_job_did() {
    let router = router();
    let (subnet, security_group) = network_of(&router).await;

    // ONE estate for the whole table, and every row's definition registered before any
    // execution is started, so the rows' jobs run beside each other rather than one after
    // another.
    let mut definitions = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("sfn-batch-sync-definition-{index}");
        register_definition(&router, &name, row.declared).await;
        definitions.push(name);
    }
    estate(&router, &subnet, &security_group).await;

    let mut started = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let machine = create_machine(&router, row, index, &definitions[index]).await;
        let execution = sfn(
            &router,
            row.case,
            "StartExecution",
            &json!({
                "stateMachineArn": machine,
                "name": format!("sfn-batch-sync-run-{index}"),
            }),
        )
        .await;
        started.push(string(row.case, &execution, "executionArn"));
    }

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let execution_arn = &started[index];

        // The HANDOVER is recorded before the work is started and before the call answers:
        // the kind of resource, the action the `Resource` named — the pattern included,
        // since the action is everything after the kind — and the document the state built.
        let events = submitted_history(&router, case, execution_arn).await;
        let scheduled = event_of(case, &events, "TaskScheduled");
        let scheduled = details(case, scheduled, "taskScheduledEventDetails");
        assert_eq!(
            (
                scheduled.get("resourceType").and_then(Value::as_str),
                scheduled.get("resource").and_then(Value::as_str),
                scheduled.get("region").and_then(Value::as_str),
            ),
            (
                Some(RESOURCE_TYPE),
                Some(format!("{SUBMIT_JOB_ACTION}.{}", row.pattern).as_str()),
                Some(REGION),
            ),
            "case {case:?}: expected the handover to name the work the Resource did, got \
             {scheduled}"
        );
        let sent: Value = serde_json::from_str(&string(case, scheduled, "parameters"))
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the parameters must be a document, got {error}")
            });
        assert_eq!(
            sent,
            parameters(row, index, &definitions[index]),
            "case {case:?}: expected the document the state built, got {sent}"
        );

        // The SUBMISSION carries what the starting call answered, which is where the id of
        // the job the pattern parked at comes from.
        let submitted = event_of(case, &events, "TaskSubmitted");
        let submitted = details(case, submitted, "taskSubmittedEventDetails");
        let answered: Value = serde_json::from_str(&string(case, submitted, "output"))
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the submission must be a document, got {error}")
            });
        let job_id = string(case, &answered, "JobId");

        // The job is Batch's own: it is read back through that service's own report, which
        // is also what the pattern polls.
        let reported = settled_execution(&router, case, execution_arn).await;
        let detail = described(&router, case, &job_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(row.job_status),
            "case {case:?}: expected the job to rest {}, got {detail}",
            row.job_status
        );
        assert_eq!(
            reported.get("status").and_then(Value::as_str),
            Some(row.execution_status),
            "case {case:?}: expected the execution to end {}, got {reported}",
            row.execution_status
        );

        // And the task reports the invoked service's own report of the job: as the result
        // for a job that did its work, and as the failure's cause for one that did not.
        let outcome: Value = match row.execution_status {
            EXECUTION_SUCCEEDED => serde_json::from_str(&string(case, &reported, "output"))
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the result must be the job's report, got {error}")
                }),
            _ => {
                assert_eq!(
                    reported.get("error").and_then(Value::as_str),
                    Some(TASK_FAILED),
                    "case {case:?}: expected the task's own failure, got {reported}"
                );
                serde_json::from_str(&string(case, &reported, "cause")).unwrap_or_else(
                    |error| {
                        panic!("case {case:?}: the cause must be the job's report, got {error}")
                    },
                )
            }
        };
        assert_eq!(
            (
                outcome.get("JobId").and_then(Value::as_str),
                outcome.get("Status").and_then(Value::as_str),
            ),
            (Some(job_id.as_str()), Some(row.job_status)),
            "case {case:?}: expected the report of the job the task submitted, got {outcome}"
        );

        // The documented event sequence of such a task, in order: the state entered, the
        // work handed over, started and submitted, the outcome, and the execution's own end
        // — a state whose task failed is never exited.
        let expected: Vec<&str> = match row.execution_status {
            EXECUTION_SUCCEEDED => vec![
                "ExecutionStarted",
                "TaskStateEntered",
                "TaskScheduled",
                "TaskStarted",
                "TaskSubmitted",
                "TaskSucceeded",
                "TaskStateExited",
                "ExecutionSucceeded",
            ],
            _ => vec![
                "ExecutionStarted",
                "TaskStateEntered",
                "TaskScheduled",
                "TaskStarted",
                "TaskSubmitted",
                "TaskFailed",
                "ExecutionFailed",
            ],
        };
        let events = history(&router, case, execution_arn).await;
        assert_eq!(
            types(&events),
            expected,
            "case {case:?}: expected the documented history of a .sync task, got {:?}",
            types(&events)
        );
    }
}

/// RULE: a call the invoked service REFUSES is the task's own failure, named for that
/// service and for the error class its answer resolves to — never the Amazon States
/// Language's own `States.TaskFailed`, which is what a job that ENDED without doing its work
/// leaves. Nothing is submitted for such a task, so the history carries no submission.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_submission_the_service_refuses_fails_the_task_under_the_services_own_error() {
    let case = "a submission naming a queue this account holds none of";
    let router = router();
    let (subnet, security_group) = network_of(&router).await;
    let definition = "sfn-batch-refused-definition".to_string();
    register_definition(&router, &definition, &["sh", "-c", "exit 0"]).await;
    estate(&router, &subnet, &security_group).await;

    // The row's state names a job queue nothing created, which `SubmitJob` refuses with the
    // error its own model declares for a client's request.
    let row = Row {
        case,
        pattern: "sync",
        declared: &[],
        overridden: None,
        job_status: FAILED,
        execution_status: EXECUTION_FAILED,
    };
    let mut built = parameters(&row, 0, &definition);
    built["JobQueue"] = json!("sfn-batch-no-such-queue");
    let created = sfn(
        &router,
        case,
        "CreateStateMachine",
        &json!({
            "name": "sfn-batch-refused",
            "definition": json!({
                "StartAt": "Job",
                "States": {
                    "Job": {
                        "Type": "Task",
                        "Resource": format!(
                            "arn:aws:states:::{RESOURCE_TYPE}:{SUBMIT_JOB_ACTION}.sync"
                        ),
                        "Parameters": built,
                        "End": true
                    }
                }
            })
            .to_string(),
            "roleArn": format!(
                "arn:aws:iam::{}:role/StepFunctionsBatchRole",
                engine::EMULATOR_ACCOUNT_ID
            ),
        }),
    )
    .await;
    let started = sfn(
        &router,
        case,
        "StartExecution",
        &json!({
            "stateMachineArn": string(case, &created, "stateMachineArn"),
            "name": "sfn-batch-refused-run",
        }),
    )
    .await;
    let execution_arn = string(case, &started, "executionArn");
    let reported = settled_execution(&router, case, &execution_arn).await;

    assert_eq!(
        reported.get("status").and_then(Value::as_str),
        Some(EXECUTION_FAILED),
        "case {case:?}: expected the refused call to fail the execution, got {reported}"
    );
    let error = string(case, &reported, "error");
    assert!(
        error.starts_with("Batch.") && error != TASK_FAILED,
        "case {case:?}: expected the error to name AWS Batch and the class its answer \
         resolved to, got {error:?} with {reported}"
    );
    let events = history(&router, case, &execution_arn).await;
    assert_eq!(
        types(&events),
        vec![
            "ExecutionStarted",
            "TaskStateEntered",
            "TaskScheduled",
            "TaskStarted",
            "TaskFailed",
            "ExecutionFailed",
        ],
        "case {case:?}: a refused call is handed over and started, and nothing is submitted \
         for it, got {:?}",
        types(&events)
    );
}
