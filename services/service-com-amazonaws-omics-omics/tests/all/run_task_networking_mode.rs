// SPDX-License-Identifier: CC0-1.0

//! What a TASK reports about the networking its run performs it under.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes. The HTTP harness is the one `private_workflow_runs`
//! owns and the workflow definitions are `run_execution`'s; only the rows live here.
//!
//! RULE 1 — a task is a piece of the work of ONE run, so a task report carries the networking
//! mode that run performs its work under: the mode the request that started the run named,
//! else the service's own default. A reader of the task and a reader of the run therefore
//! never disagree about it, and no task of a run the store holds is reported without one.
//!
//! RULE 2 — a member naming a resource of another slice is reported only when that resource
//! exists. A task's `configuration` names the configuration resource its run was given, and
//! this emulator resolves no configuration for a run (`CreateConfiguration` holds none), so
//! no task names one rather than naming a resource that resolves to nothing.
//!
//! The rows differ along what the rules generalise over: the networking mode the start asks
//! for — none at all, and each value the modelled `NetworkingMode` admits — and whether the
//! task's command succeeds, so both terminal statuses a performed run comes to are covered.

use serde_json::{json, Value};

use crate::private_workflow_runs::{
    await_run_status, call, created_id, emulator, items, start_run, start_run_body,
};
use crate::run_execution::{speaking_document, workflow_with};

/// The `NetworkingMode` a run that named none performs its work under.
/// Source: `smithy_query(query="doc",shape="StartRunRequest",member="networkingMode")` —
/// "If not specified, this will default to RESTRICTED."
const DEFAULT_NETWORKING_MODE: &str = "RESTRICTED";

/// Every value the modelled enum admits.
/// Source: `smithy_query(query="shape",shape="NetworkingMode")` -> RESTRICTED | VPC.
const NETWORKING_MODES: &[&str] = &["RESTRICTED", "VPC"];

/// The member of a task report naming the mode its run performs it under, and the one naming
/// the configuration resource the run was given.
/// Source: `smithy_query(query="operation",operation="GetRunTask")` -> output members
/// `networkingMode` (NetworkingMode) and `configuration` (ConfigurationDetails).
const NETWORKING_MODE_MEMBER: &str = "networkingMode";
const CONFIGURATION_MEMBER: &str = "configuration";

/// One row: what the start asked for, and the mode every reader must then report.
struct Row {
    case: &'static str,
    requested: Option<&'static str>,
    expected: &'static str,
    /// Whether the task's command succeeds, so the run reaches `COMPLETED` rather than
    /// `FAILED`.
    succeeds: bool,
}

/// The table: each value of the enum asked for, the default left to the service, and both
/// outcomes performing a task comes to.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no networkingMode asked for, the task's command succeeds",
            requested: None,
            expected: DEFAULT_NETWORKING_MODE,
            succeeds: true,
        },
        Row {
            case: "no networkingMode asked for, the task's command fails",
            requested: None,
            expected: DEFAULT_NETWORKING_MODE,
            succeeds: false,
        },
        Row {
            case: "RESTRICTED asked for",
            requested: Some("RESTRICTED"),
            expected: "RESTRICTED",
            succeeds: true,
        },
        Row {
            case: "VPC asked for",
            requested: Some("VPC"),
            expected: "VPC",
            succeeds: true,
        },
        Row {
            case: "VPC asked for, the task's command fails",
            requested: Some("VPC"),
            expected: "VPC",
            succeeds: false,
        },
    ]
}

/// A string member of a document, or `None` when it carries none.
fn member_of(document: &Value, member: &str) -> Option<String> {
    document
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[tokio::test]
async fn a_task_reports_the_networking_its_run_performs_it_under() {
    let router = emulator();
    let rows = rows();

    // Every value the enum admits is asked for by some row, so the table spans the class the
    // rule generalises over rather than the one mode an example happened to name.
    for mode in NETWORKING_MODES {
        assert!(
            rows.iter().any(|row| row.requested == Some(*mode)),
            "the table must ask for {mode}, got {:?}",
            rows.iter().map(|row| row.requested).collect::<Vec<_>>()
        );
    }
    assert!(
        rows.iter().any(|row| row.requested.is_none()),
        "the table must leave the mode to the service in some row"
    );

    // Two workflows, differing only in whether the task's command succeeds, so a row reaches
    // whichever terminal status it asks for and still carries a task to read back.
    let completing = workflow_with(
        &router,
        "task-networking-completing",
        "WDL",
        &[("main.wdl", speaking_document("echo spoken"))],
        None,
    )
    .await;
    let failing = workflow_with(
        &router,
        "task-networking-failing",
        "WDL",
        &[("main.wdl", speaking_document("false"))],
        None,
    )
    .await;

    // Every run is started before any is polled, so the spans the clock owes them overlap
    // instead of adding up.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let workflow_id = if row.succeeds { &completing } else { &failing };
        let mut extra = json!({});
        if let Some(mode) = row.requested {
            extra[NETWORKING_MODE_MEMBER] = json!(mode);
        }
        let body = start_run_body(workflow_id, &format!("task-networking-{index}"), &extra);
        let (status, response) = start_run(&router, &body).await;
        let id = created_id(row.case, status, &response);

        // The start's own answer already names the mode the run will perform its work under.
        assert_eq!(
            member_of(&response, NETWORKING_MODE_MEMBER).as_deref(),
            Some(row.expected),
            "case {:?}: expected StartRun to report {NETWORKING_MODE_MEMBER} {:?}, got {:?}",
            row.case,
            row.expected,
            response
        );
        started.push((row, id));
    }

    for (row, run_id) in &started {
        let wanted = if row.succeeds { "COMPLETED" } else { "FAILED" };
        let run = await_run_status(&router, run_id, wanted).await;

        // RULE 1 over the run itself: the mode a reader of the run reports.
        let run_mode = member_of(&run, NETWORKING_MODE_MEMBER);
        assert_eq!(
            run_mode.as_deref(),
            Some(row.expected),
            "case {:?}: expected GetRun to report {NETWORKING_MODE_MEMBER} {:?}, got {run:?}",
            row.case,
            row.expected
        );

        let (status, listed) = call(&router, "GET", &format!("/run/{run_id}/task"), None).await;
        let tasks = items(row.case, status, &listed);
        assert!(
            !tasks.is_empty(),
            "case {:?}: expected the run to report the task it performed, got {listed:?}",
            row.case
        );

        for item in tasks {
            let task_id = member_of(&item, "taskId").unwrap_or_else(|| {
                panic!(
                    "case {:?}: a listed task carried no taskId, got {item:?}",
                    row.case
                )
            });
            let (status, task) = call(
                &router,
                "GET",
                &format!("/run/{run_id}/task/{task_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected 200 from GetRunTask for task {task_id}, got {task:?}",
                row.case
            );

            // RULE 1 over the task: the same mode its run performs it under, so the two
            // readers cannot disagree.
            assert_eq!(
                member_of(&task, NETWORKING_MODE_MEMBER).as_deref(),
                Some(row.expected),
                "case {:?}: expected task {task_id} to report {NETWORKING_MODE_MEMBER} {:?}, \
                 got {task:?}",
                row.case,
                row.expected
            );
            assert_eq!(
                member_of(&task, NETWORKING_MODE_MEMBER),
                run_mode,
                "case {:?}: task {task_id} and its run must agree about \
                 {NETWORKING_MODE_MEMBER}, got {task:?} against {run:?}",
                row.case
            );

            // RULE 2: no configuration resource exists for the run, so the task names none.
            assert!(
                task.get(CONFIGURATION_MEMBER).is_none_or(Value::is_null),
                "case {:?}: expected task {task_id} to name no {CONFIGURATION_MEMBER} while \
                 none exists, got {:?} in {task:?}",
                row.case,
                task.get(CONFIGURATION_MEMBER)
            );
        }
    }
}
