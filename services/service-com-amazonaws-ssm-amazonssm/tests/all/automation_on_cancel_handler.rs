// SPDX-License-Identifier: CC0-1.0

//! The step a CANCELLATION of an Automation execution processes: a step's `onCancel`.
//!
//! Two rules, both end to end through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol"):
//!
//! 1. when a cancellation reaches an automation inside a step that declares a handler
//!    (`onCancel: step:<name>`), the cancelled step ends `Cancelled`, that handler step is
//!    PROCESSED, the step the cancelled step would otherwise have flowed to stays `Pending`,
//!    and the execution ends `Cancelled` whatever the handler itself came to;
//! 2. the handler is resolved against the runbook's own steps when the document is WRITTEN:
//!    content whose `onCancel` names a step the runbook does not declare is refused
//!    `InvalidDocumentContent`, and no document of that name is created.
//!
//! Both are tables. The rows of the first differ along what the automation was standing at,
//! what the handler itself does and what the handler's own flow members say; the rows of the
//! second along where in the body the handler stands, which format the content is written in
//! and whether the name it gives is one the runbook declares.
//!
//! An automation is `Pending` until the service picks it up, so a case that cancels a RUNNING
//! automation moves the clock to that instant through the service's own state ([`pick_up`])
//! and then reads the execution until it has come to rest ([`at_rest`]) — the run a parked
//! step is owed is performed by whichever call finds it owed, so nothing here depends on how
//! fast the host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{automation, ComAmazonawsSsmAmazonssmState};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router_with_engine, REGION};

/// The runtime an `aws:executeScript` handler declares, from the published `python3.x`
/// runtimes that action takes.
const RUNTIME: &str = "python3.11";

/// A wait no case of this suite lets the clock reach, so the automation stands at the step
/// the cancellation arrives inside.
const A_LONG_WAIT: &str = "PT5M";

/// How long a case gives the automation to come to rest.
///
/// Each read performs the runs the execution's parked steps are owed, so one read is normally
/// enough for every runbook here; this is generous headroom for a loaded host — a script step
/// waits for an interpreter this emulator may be running another test's script in — and the
/// loop waits for the CONDITION, a terminal status, rather than for a span.
const REST_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look of that loop waits before looking again, so it costs nothing while the
/// service gets on with the work.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// Read `execution_id` until it has come to rest, and answer what it came to rest as.
async fn at_rest(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let began = ::std::time::Instant::now();
    let mut last = Value::Null;
    while began.elapsed() < REST_DEADLINE {
        last = read(router, case, execution_id).await;
        if automation::TERMINAL_STATUSES.contains(&text(&last, "AutomationExecutionStatus").as_str())
        {
            return last;
        }
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    panic!("case {case:?}: the automation never came to rest, last read {last}")
}

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// Create an Automation runbook of `name` with `content`, asserting it succeeded.
async fn runbook(router: &MultiServiceRouter, name: &str, content: &Value) {
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created}"
    );
}

/// Start an automation, asserting it succeeded, and answering the id it minted.
async fn started(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "StartAutomationExecution", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the start, got {status} with {response}"
    );
    text(&response, "AutomationExecutionId")
}

/// Read one execution back, asserting the read succeeded.
async fn read(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let (status, response) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {response}"
    );
    response["AutomationExecution"].clone()
}

/// Let the clock reach the pickup every execution of [`REGION`] is waiting for, without
/// touching the waits its steps are in.
fn pick_up(engine: &Arc<engine::InMemoryEngine>) {
    let long_ago = SystemTime::now() - Duration::from_secs(3_600);
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(long_ago);
        }
    }
}

/// Each step execution a read reports, by name, at the status it reports.
fn step_statuses(execution: &Value) -> BTreeMap<String, String> {
    execution["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| (text(step, "StepName"), text(step, "StepStatus")))
        .collect()
}

/// The step execution `name` names, out of a read.
fn step(execution: &Value, name: &str) -> Value {
    execution["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|step| text(step, "StepName") == name)
        .unwrap_or(Value::Null)
}

/// ONE `aws:executeScript` handler step, whose script answers `reached`.
fn script_handler(name: &str) -> Value {
    json!({
        "name": name,
        "action": "aws:executeScript",
        "inputs": {
            "Runtime": RUNTIME,
            "Handler": "handler",
            "Script": "def handler(events, context):\n    return {\"reached\": [\"cancel-path\"]}\n",
            "InputPayload": {},
        },
        "outputs": [{"Name": "reached", "Selector": "$.Payload.reached", "Type": "StringList"}],
    })
}

/// One row of the cancellation table.
struct CancelRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The runbook the case creates and starts.
    content: Value,
    /// The step statuses the ended execution must report, by step name.
    steps: Vec<(&'static str, &'static str)>,
    /// The handler's own outputs, for a handler that produces some.
    outputs: Option<(&'static str, Value)>,
}

/// RULE: a cancellation processes the step the cancelled step's `onCancel` names before the
/// execution ends — the cancelled step ends `Cancelled`, the handler is RUN, the step the
/// cancelled step would have flowed to next stays `Pending`, and the execution ends
/// `Cancelled` whatever the handler came to. A cancelled step that declares no handler ends
/// the execution where it stands.
///
/// The rows differ along what the automation was standing at (a wait the clock would have
/// ended, and a pause only a caller's signal would have carried on), what the handler does (a
/// script that produces outputs, a wait, and a script that raises), what the handler's own
/// flow members say, and whether a handler is declared at all.
#[tokio::test]
async fn a_cancellation_processes_the_handler_the_cancelled_step_names() {
    let (router, engine) = router_with_engine();

    let rows: Vec<CancelRow> = vec![
        CancelRow {
            case: "a waiting step whose handler runs a script",
            content: json!({
                "schemaVersion": "0.3",
                "description": "a hold with a cancellation handler",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": A_LONG_WAIT},
                        "nextStep": "afterHold",
                        "onCancel": "step:onCancelled",
                    },
                    {
                        "name": "afterHold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "isEnd": true,
                    },
                    script_handler("onCancelled"),
                ],
            }),
            steps: vec![
                ("hold", "Cancelled"),
                ("afterHold", "Pending"),
                ("onCancelled", "Success"),
            ],
            outputs: Some(("onCancelled", json!({"reached": ["cancel-path"]}))),
        },
        CancelRow {
            case: "a paused step whose handler waits",
            content: json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:pause",
                        "inputs": {},
                        "nextStep": "afterHold",
                        "onCancel": "step:cleanup",
                    },
                    {
                        "name": "afterHold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "isEnd": true,
                    },
                    {"name": "cleanup", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                ],
            }),
            steps: vec![
                ("hold", "Cancelled"),
                ("afterHold", "Pending"),
                ("cleanup", "Success"),
            ],
            outputs: None,
        },
        CancelRow {
            case: "a handler that names a next step of its own",
            content: json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": A_LONG_WAIT},
                        "nextStep": "afterHold",
                        "onCancel": "step:cleanup",
                    },
                    {
                        "name": "afterHold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "isEnd": true,
                    },
                    {
                        "name": "cleanup",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "nextStep": "afterCleanup",
                    },
                    {
                        "name": "afterCleanup",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                    },
                ],
            }),
            steps: vec![
                ("hold", "Cancelled"),
                ("afterHold", "Pending"),
                ("cleanup", "Success"),
                ("afterCleanup", "Pending"),
            ],
            outputs: None,
        },
        CancelRow {
            case: "a handler whose own script raises",
            content: json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": A_LONG_WAIT},
                        "onCancel": "step:onCancelled",
                    },
                    {
                        "name": "onCancelled",
                        "action": "aws:executeScript",
                        "inputs": {
                            "Runtime": RUNTIME,
                            "Handler": "handler",
                            "Script": "def handler(events, context):\n    \
                                       raise ValueError(\"the handler itself failed\")\n",
                            "InputPayload": {},
                        },
                    },
                ],
            }),
            steps: vec![("hold", "Cancelled"), ("onCancelled", "Failed")],
            outputs: None,
        },
        CancelRow {
            case: "a cancelled step that declares no handler at all",
            content: json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": A_LONG_WAIT},
                        "nextStep": "afterHold",
                    },
                    {
                        "name": "afterHold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "isEnd": true,
                    },
                ],
            }),
            steps: vec![("hold", "Cancelled"), ("afterHold", "Pending")],
            outputs: None,
        },
    ];

    for (position, row) in rows.into_iter().enumerate() {
        let CancelRow {
            case,
            content,
            steps,
            outputs,
        } = row;
        let name = format!("OnCancel-{position}");
        runbook(&router, &name, &content).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        pick_up(&engine);
        // The read is what materialises the pickup the clock now owes, so the automation is
        // standing at its first step when the cancellation arrives.
        let standing = read(&router, case, &id).await;
        let status = text(&standing, "AutomationExecutionStatus");
        assert!(
            ["InProgress", "Waiting"].contains(&status.as_str()),
            "case {case:?}: expected the automation to be running before the cancellation, got \
             {status:?} in {standing}"
        );

        let (stopped, refusal) = call(
            &router,
            "StopAutomationExecution",
            &json!({"AutomationExecutionId": id, "Type": "Cancel"}),
        )
        .await;
        assert_eq!(
            stopped, 200,
            "case {case:?}: expected the cancellation to be applied, got {stopped} with \
             {refusal}"
        );

        let ended = at_rest(&router, case, &id).await;
        assert_eq!(
            text(&ended, "AutomationExecutionStatus"),
            "Cancelled",
            "case {case:?}: expected the cancelled automation to end Cancelled, got {ended}"
        );
        assert_eq!(
            step_statuses(&ended),
            steps
                .iter()
                .map(|(name, status)| ((*name).to_string(), (*status).to_string()))
                .collect::<BTreeMap<String, String>>(),
            "case {case:?}: expected each step at its own status, got {ended}"
        );
        if let Some((handler, expected)) = outputs {
            for (output, values) in expected.as_object().cloned().unwrap_or_default() {
                assert_eq!(
                    step(&ended, handler)["Outputs"][&output],
                    values,
                    "case {case:?}: expected the handler's output {output} to be {values}, got \
                     {ended}"
                );
            }
        }
    }
}

/// RULE: a runbook's `onCancel` is resolved against the steps the runbook declares when the
/// document is WRITTEN — content naming a step the body does not declare is refused
/// `InvalidDocumentContent` stating that name and the member that named it, and no document of
/// that name is created, so a read of it afterwards is the modelled document miss.
///
/// The rows differ along where in the body the handler stands, how many steps the body
/// declares, which format the content is written in, and whether the name it gives is one the
/// body declares.
#[tokio::test]
async fn an_on_cancel_naming_an_absent_step_is_refused_at_the_write() {
    let (router, _engine) = router_with_engine();

    // (case, DocumentFormat, content, the step name the refusal must name — or None for
    // content whose handler names a step the body declares)
    let rows: Vec<(&str, &str, String, Option<&str>)> = vec![
        (
            "the first step of a body naming a step nothing declares",
            "JSON",
            json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "onCancel": "step:onCancelledLater",
                    },
                ],
            })
            .to_string(),
            Some("onCancelledLater"),
        ),
        (
            "a later step of a body whose earlier steps resolve",
            "JSON",
            json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "first",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "onCancel": "step:cleanup",
                    },
                    {
                        "name": "second",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "onCancel": "step:absentCleanup",
                    },
                    {"name": "cleanup", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                ],
            })
            .to_string(),
            Some("absentCleanup"),
        ),
        (
            "YAML content naming a step nothing declares",
            "YAML",
            concat!(
                "schemaVersion: '0.3'\n",
                "mainSteps:\n",
                "  - name: hold\n",
                "    action: aws:sleep\n",
                "    onCancel: step:missingHandler\n",
                "    inputs:\n",
                "      Duration: PT0S\n",
            )
            .to_string(),
            Some("missingHandler"),
        ),
        (
            "a handler the body declares after the step that names it",
            "JSON",
            json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {
                        "name": "hold",
                        "action": "aws:sleep",
                        "inputs": {"Duration": "PT0S"},
                        "onCancel": "step:cleanup",
                    },
                    {"name": "cleanup", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                ],
            })
            .to_string(),
            None,
        ),
        (
            "YAML content whose handler the body declares",
            "YAML",
            concat!(
                "schemaVersion: '0.3'\n",
                "mainSteps:\n",
                "  - name: hold\n",
                "    action: aws:sleep\n",
                "    onCancel: step:cleanup\n",
                "    inputs:\n",
                "      Duration: PT0S\n",
                "  - name: cleanup\n",
                "    action: aws:sleep\n",
                "    inputs:\n",
                "      Duration: PT0S\n",
            )
            .to_string(),
            None,
        ),
    ];

    for (position, (case, format, content, absent)) in rows.into_iter().enumerate() {
        let name = format!("OnCancelWrite-{position}");
        let (status, response) = call(
            &router,
            "CreateDocument",
            &json!({
                "Name": name,
                "DocumentType": "Automation",
                "DocumentFormat": format,
                "Content": content,
            }),
        )
        .await;
        let Some(absent) = absent else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the runbook to be created, got {status} with {response}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidDocumentContent"),
            "case {case:?}: expected the write to be refused, got {status} with {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("Unknown step name: \"{absent}\" in onCancel"),
            "case {case:?}: expected the refusal to name the step and the member, got {response}"
        );

        // No document was created, so a read of that name is the modelled miss.
        let (read_status, missing) =
            call(&router, "DescribeDocument", &json!({"Name": name})).await;
        assert_eq!(
            (read_status, error_code(&missing).as_str()),
            (400, "InvalidDocument"),
            "case {case:?}: expected no document of that name to exist, got {read_status} with \
             {missing}"
        );
        assert_eq!(
            error_message(&missing),
            format!("Document with name {name} does not exist."),
            "case {case:?}: expected the document miss to name the document, got {missing}"
        );
    }
}
