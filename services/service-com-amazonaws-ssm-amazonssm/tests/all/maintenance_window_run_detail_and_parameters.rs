// SPDX-License-Identifier: CC0-1.0

//! What a run of a maintenance window STATES about how it ended, and what one of its
//! invocations states about the parameters it ran with.
//!
//! The rules asserted here:
//!
//! 1. A run a cancel stopped EXPLAINS its status: "the details explaining the status. Not
//!    available for all status values" (`MaintenanceWindowExecution$StatusDetails`), and what
//!    explains the status of a cancelled run is the cancellation itself — the one sentence
//!    Systems Manager states for a cancelled orchestration
//!    (`state::maintenance_window_runs::EXECUTION_CANCELLED_DETAIL`), reported by BOTH reads of
//!    the run (the listing of a window's runs and the read of one) while it is still stopping
//!    what it dispatched as much as once it has stopped. A run nothing cancelled explains
//!    itself: a status that holds no failure is reported with no detail at all.
//! 2. An invocation reports "the parameters that were provided for the invocation when it was
//!    run" (`MaintenanceWindowExecutionTaskInvocationIdentity$Parameters`): the inputs of the
//!    call the dispatch makes in the service its task's `TaskArn` names, keyed in lower camel
//!    case, as the single read of the invocation and the listing of its task execution's
//!    invocations both report them.
//!
//! Every case goes through the front door a client uses, over the emulator the harness in
//! `all/ec2_instance_managed_nodes.rs` publishes, and the runbooks and the service role the
//! tasks run as are created over the service's own operations.
//!
//! Nothing here sleeps for a transition: a window's `CreatedDate` is moved BACK through the
//! engine so an occurrence its own schedule names has already passed, and every read that waits
//! looks AGAIN until the condition holds or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::maintenance_window_runs::{
    EXECUTION_CANCELLED_DETAIL, RUN_STEP,
};

use crate::ec2_instance_managed_nodes::{Emulator, REGION};

/// The schedule every window below carries: one occurrence an hour, the series anchored at the
/// window's creation, so moving the creation back by [`PERIOD`] makes exactly one occurrence
/// due.
const SCHEDULE: &str = "rate(1 hour)";

/// One period of [`SCHEDULE`].
const PERIOD: Duration = Duration::from_secs(3_600);

/// How long a read that waits for a run to get somewhere keeps looking. Generous: the condition
/// is what the suite waits for, never a span of time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long such a read waits before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// The trust policy a maintenance window's service role carries: the service that runs the task
/// is the principal that assumes it.
const SSM_TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ssm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The AWS-managed policy AWS publishes for a maintenance window's service role.
const MANAGED_WINDOW_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonSSMMaintenanceWindowRole";

/// The command document Systems Manager publishes for running shell commands, which a
/// `RUN_COMMAND` task below names.
const SHELL: &str = "AWS-RunShellScript";

/// One Systems Manager call that must be served.
async fn ssm(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = emulator.ssm(REGION, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be served, got {status}: {answered}"
    );
    answered
}

/// Create the service role a window task runs as and answer its ARN.
async fn window_service_role(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", name),
                ("AssumeRolePolicyDocument", SSM_TRUST_POLICY),
            ],
        )
        .await;
    emulator
        .iam(
            case,
            "AttachRolePolicy",
            &[("RoleName", name), ("PolicyArn", MANAGED_WINDOW_POLICY)],
        )
        .await;
    Emulator::answered(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: the role must report its ARN, got {created}"))
}

/// Create the runbook `name`: one step that finishes at once, so an `AUTOMATION` task naming it
/// starts an execution Automation admits.
async fn given_runbook(emulator: &Emulator, case: &str, name: &str) {
    ssm(
        emulator,
        case,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": json!({
                "schemaVersion": "0.3",
                "mainSteps": [{
                    "name": "settle",
                    "action": "aws:sleep",
                    "inputs": { "Duration": "PT0S" },
                }],
            })
            .to_string(),
        }),
    )
    .await;
}

/// Create a window on [`SCHEDULE`], register `tasks` with it, and move the window back so its
/// one occurrence has just passed — the controllable clock this suite drives the scheduler
/// with, rather than waiting for an hour to come round.
async fn window_running_its_tasks(
    emulator: &Emulator,
    case: &str,
    name: &str,
    service_role: &str,
    tasks: &[Value],
) -> String {
    let created = ssm(
        emulator,
        case,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": SCHEDULE,
            "Duration": 2,
            "Cutoff": 0,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    let window_id = created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string();
    for task in tasks {
        let mut request = task.clone();
        request["WindowId"] = json!(window_id);
        request["ServiceRoleArn"] = json!(service_role);
        ssm(emulator, case, "RegisterTaskWithMaintenanceWindow", &request).await;
    }
    let aged = PERIOD + RUN_STEP + Duration::from_secs(1);
    {
        let state = emulator.ssm_state();
        let mut store = state.lock();
        let window = store
            .maintenance_window_mut(REGION, &window_id)
            .unwrap_or_else(|| panic!("case {case:?}: the created window must be held"));
        window.created_date = window
            .created_date
            .checked_sub(aged)
            .unwrap_or(window.created_date);
    }
    window_id
}

/// The runs `window_id` holds, as the LISTING of a window's runs reports them.
async fn runs(emulator: &Emulator, case: &str, window_id: &str) -> Vec<Value> {
    let listed = ssm(
        emulator,
        case,
        "DescribeMaintenanceWindowExecutions",
        &json!({ "WindowId": window_id }),
    )
    .await;
    listed["WindowExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `Status` a reported record carries.
fn status_of(reported: &Value) -> String {
    reported["Status"].as_str().unwrap_or_default().to_string()
}

/// Whether `status` is a terminal `MaintenanceWindowExecutionStatus`: `PENDING` and
/// `IN_PROGRESS` are still going, and `CANCELLING` is still stopping.
fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        "SUCCESS" | "FAILED" | "TIMED_OUT" | "CANCELLED" | "SKIPPED_OVERLAPPING"
    )
}

/// Look at `window_id`'s runs again until one of them satisfies `reached`, or until [`DEADLINE`]
/// passes.
async fn run_until(
    emulator: &Emulator,
    case: &str,
    window_id: &str,
    what: &str,
    reached: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(emulator, case, window_id).await;
        if let Some(found) = listed.iter().find(|run| reached(run)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} with nothing but the clock running, got {listed:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The run `run_id` as the single read of one reports it.
async fn read_run(emulator: &Emulator, case: &str, run_id: &str) -> Value {
    ssm(
        emulator,
        case,
        "GetMaintenanceWindowExecution",
        &json!({ "WindowExecutionId": run_id }),
    )
    .await
}

/// The run `run_id` as the listing of its window's runs reports it.
async fn listed_run(emulator: &Emulator, case: &str, window_id: &str, run_id: &str) -> Value {
    runs(emulator, case, window_id)
        .await
        .into_iter()
        .find(|run| run["WindowExecutionId"].as_str() == Some(run_id))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report the run {run_id}"))
}

/// `StatusDetails` as a row states it: the sentence reported, or `None` where the record reports
/// the member not at all.
fn reported_detail(reported: &Value) -> Option<String> {
    reported["StatusDetails"].as_str().map(str::to_string)
}

/// Assert that both reads of `run_id` report `wanted` as the detail explaining its status.
async fn assert_detail(
    emulator: &Emulator,
    case: &str,
    window_id: &str,
    run_id: &str,
    wanted: Option<&str>,
) {
    let wanted = wanted.map(str::to_string);
    for (which, reported) in [
        ("the listing of the window's runs", listed_run(emulator, case, window_id, run_id).await),
        ("the read of the one run", read_run(emulator, case, run_id).await),
    ] {
        assert_eq!(
            reported_detail(&reported),
            wanted,
            "case {case:?}: expected {which} to explain the status with {wanted:?}, got \
             {reported}"
        );
    }
}

/// RULE 1: a run a cancel stopped explains its status with the cancellation, on both reads and
/// at both stages of the stop; a run nothing cancelled reports no detail at all.
///
/// The rows differ along what the run was carrying when the cancel landed — one task, two tasks
/// of one priority group, and a group still queued behind the running one — because what
/// explains a cancelled run is the cancellation whatever it held.
#[tokio::test]
async fn a_cancelled_run_explains_itself_on_both_reads() {
    let emulator = Emulator::new();
    let role = window_service_role(&emulator, "the cancelled runs", "window-detail-role").await;

    // (case, the runbooks to register as (runbook, priority))
    let rows: [(&str, Vec<(&str, i64)>); 3] = [
        ("one task running", vec![("detail-one", 1)]),
        (
            "two tasks sharing the running priority",
            vec![("detail-two-a", 1), ("detail-two-b", 1)],
        ),
        (
            "a group still queued behind the running one",
            vec![("detail-queued-a", 1), ("detail-queued-b", 7)],
        ),
    ];

    for (ordinal, (case, runbooks)) in rows.into_iter().enumerate() {
        let mut tasks: Vec<Value> = Vec::new();
        for (runbook, priority) in &runbooks {
            given_runbook(&emulator, case, runbook).await;
            tasks.push(json!({
                "TaskType": "AUTOMATION",
                "TaskArn": runbook,
                "Priority": priority,
                "TaskInvocationParameters": { "Automation": { "DocumentVersion": "$DEFAULT" } },
            }));
        }
        let window = window_running_its_tasks(
            &emulator,
            case,
            &format!("cancelled-detail-window-{ordinal}"),
            &role,
            &tasks,
        )
        .await;
        let run = run_until(&emulator, case, &window, "the run to open", |run| {
            !status_of(run).is_empty()
        })
        .await;
        let run_id = run["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a run reports its id, got {run}"))
            .to_string();
        // Before the cancel the run has nothing to explain: it is still going, so there is no
        // outcome to report a detail for — which is also this row's premise, the cancel being
        // one that lands on a run in progress.
        let going = read_run(&emulator, case, &run_id).await;
        assert!(
            !is_terminal(&status_of(&going)),
            "case {case:?}: the cancel must land on a run still in progress, got {going}"
        );
        assert_detail(&emulator, case, &window, &run_id, None).await;

        ssm(
            &emulator,
            case,
            "CancelMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": run_id }),
        )
        .await;

        // Straight after the cancel — the run may still be stopping what it dispatched — and
        // again once it has stopped: one cancellation, reported at both stages.
        assert_detail(
            &emulator,
            case,
            &window,
            &run_id,
            Some(EXECUTION_CANCELLED_DETAIL),
        )
        .await;
        let stopped = run_until(&emulator, case, &window, "the cancelled run to stop", |run| {
            run["WindowExecutionId"].as_str() == Some(run_id.as_str())
                && is_terminal(&status_of(run))
        })
        .await;
        assert_eq!(
            status_of(&stopped),
            "CANCELLED",
            "case {case:?}: a cancelled run reports CANCELLED, got {stopped}"
        );
        assert_detail(
            &emulator,
            case,
            &window,
            &run_id,
            Some(EXECUTION_CANCELLED_DETAIL),
        )
        .await;
    }
}

/// RULE 1, the other side: a run nothing cancelled settles with no detail at all, because a
/// status that holds no failure explains itself.
#[tokio::test]
async fn an_uncancelled_run_reports_no_detail() {
    let emulator = Emulator::new();
    let case = "a run nothing cancels";
    let role = window_service_role(&emulator, case, "window-no-detail-role").await;
    given_runbook(&emulator, case, "no-detail-runbook").await;
    let window = window_running_its_tasks(
        &emulator,
        case,
        "uncancelled-detail-window",
        &role,
        &[json!({
            "TaskType": "AUTOMATION",
            "TaskArn": "no-detail-runbook",
            "Priority": 1,
            "TaskInvocationParameters": { "Automation": { "DocumentVersion": "$DEFAULT" } },
        })],
    )
    .await;

    let settled = run_until(&emulator, case, &window, "the run to settle", |run| {
        is_terminal(&status_of(run))
    })
    .await;
    let run_id = settled["WindowExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a run reports its id, got {settled}"))
        .to_string();
    assert_eq!(
        status_of(&settled),
        "SUCCESS",
        "case {case:?}: a run nothing cancelled settles on what its tasks came to, got {settled}"
    );
    assert_detail(&emulator, case, &window, &run_id, None).await;
}

/// The invocations of one task execution of `run_id`, as the listing reports them.
async fn invocations(
    emulator: &Emulator,
    case: &str,
    run_id: &str,
    task_execution_id: &str,
) -> Vec<Value> {
    let listed = ssm(
        emulator,
        case,
        "DescribeMaintenanceWindowExecutionTaskInvocations",
        &json!({ "WindowExecutionId": run_id, "TaskId": task_execution_id }),
    )
    .await;
    listed["WindowExecutionTaskInvocationIdentities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The one task execution of `run_id`, waited for until the run has recorded it.
async fn one_task_execution(emulator: &Emulator, case: &str, run_id: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = ssm(
            emulator,
            case,
            "DescribeMaintenanceWindowExecutionTasks",
            &json!({ "WindowExecutionId": run_id }),
        )
        .await;
        let identities = listed["WindowExecutionTaskIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(found) = identities
            .first()
            .and_then(|identity| identity["TaskExecutionId"].as_str())
        {
            return found.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the run to hold its task execution, got {listed}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE 2: an invocation reports the parameters of the call its dispatch makes, in lower camel
/// case, through the single read of it and through the listing of its task execution's
/// invocations alike.
///
/// The rows differ along the task TYPE and what the registration states for it: the version and
/// the parameters an `AUTOMATION` task's runbook is started with, an `AUTOMATION` task that
/// states nothing but its runbook, and a `RUN_COMMAND` task's document, criteria, bounds and
/// document parameters.
#[tokio::test]
async fn an_invocation_reports_the_parameters_of_the_call_it_ran() {
    let emulator = Emulator::new();
    let case = "the parameter rows";
    let role = window_service_role(&emulator, case, "window-parameters-role").await;
    given_runbook(&emulator, case, "parameters-versioned").await;
    given_runbook(&emulator, case, "parameters-bare").await;

    // (case, the task registered, the parameters every read of its invocation must report)
    let rows: [(&str, Value, Value); 3] = [
        (
            "an AUTOMATION task naming its runbook and a document version",
            json!({
                "TaskType": "AUTOMATION",
                "TaskArn": "parameters-versioned",
                "Priority": 1,
                "TaskInvocationParameters": { "Automation": { "DocumentVersion": "$DEFAULT" } },
            }),
            json!({ "documentName": "parameters-versioned", "documentVersion": "$DEFAULT" }),
        ),
        (
            "an AUTOMATION task stating nothing but its runbook",
            json!({
                "TaskType": "AUTOMATION",
                "TaskArn": "parameters-bare",
                "Priority": 1,
            }),
            json!({ "documentName": "parameters-bare" }),
        ),
        (
            "a RUN_COMMAND task naming its document, criteria, bounds and parameters",
            json!({
                "TaskType": "RUN_COMMAND",
                "TaskArn": SHELL,
                "Priority": 1,
                "MaxConcurrency": "1",
                "MaxErrors": "0",
                "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
                "TaskInvocationParameters": {
                    "RunCommand": { "Parameters": { "commands": ["echo hello"] } },
                },
            }),
            json!({
                "documentName": SHELL,
                "targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
                "maxConcurrency": "1",
                "maxErrors": "0",
                "parameters": { "commands": ["echo hello"] },
            }),
        ),
    ];

    for (ordinal, (row, task, wanted)) in rows.into_iter().enumerate() {
        let window = window_running_its_tasks(
            &emulator,
            row,
            &format!("invocation-parameters-window-{ordinal}"),
            &role,
            &[task],
        )
        .await;
        let run = run_until(&emulator, row, &window, "the run to open", |run| {
            !status_of(run).is_empty()
        })
        .await;
        let run_id = run["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {row:?}: a run reports its id, got {run}"))
            .to_string();
        let task_execution_id = one_task_execution(&emulator, row, &run_id).await;
        let listed = invocations(&emulator, row, &run_id, &task_execution_id).await;
        let identity = listed
            .first()
            .unwrap_or_else(|| panic!("case {row:?}: the task execution holds an invocation"));
        let invocation_id = identity["InvocationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {row:?}: an invocation reports its id, got {identity}"))
            .to_string();
        let read = ssm(
            &emulator,
            row,
            "GetMaintenanceWindowExecutionTaskInvocation",
            &json!({
                "WindowExecutionId": run_id,
                "TaskId": task_execution_id,
                "InvocationId": invocation_id,
            }),
        )
        .await;

        // `Parameters` is a JSON document carried as a string, so each read is compared as the
        // document it carries.
        for (which, reported) in [("the listing", identity), ("the read", &read)] {
            let carried = reported["Parameters"].as_str().unwrap_or_else(|| {
                panic!("case {row:?}: expected {which} to report Parameters, got {reported}")
            });
            let parsed: Value = serde_json::from_str(carried).unwrap_or_else(|_| {
                panic!("case {row:?}: expected {which} to carry a JSON document, got {carried:?}")
            });
            assert_eq!(
                parsed, wanted,
                "case {row:?}: expected {which} to report {wanted}, got {carried:?}"
            );
        }

        // And the recorded spelling: the members in the order the call states them, with no
        // whitespace — which is the string a client reads.
        if ordinal == 0 {
            assert_eq!(
                read["Parameters"].as_str(),
                Some(r#"{"documentName":"parameters-versioned","documentVersion":"$DEFAULT"}"#),
                "case {row:?}: expected the document as Systems Manager states it, got {read}"
            );
        }
    }
}
