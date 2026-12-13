// SPDX-License-Identifier: CC0-1.0

//! The success STATUS a create of this service is answered with, over the WORK the request
//! declares.
//!
//! The rule under test: the status a successful call is answered with belongs to the
//! OPERATION, not to the request, so every `CreateJob` that mints a job is answered with the
//! status this service serves a minted job with — HTTP 200, the status the recorded wire
//! serves and the status every other create of this model declares, stated once in
//! `SUCCESS_STATUS` in `src/ops/create_job.rs` because this one operation's `@http` binding
//! in the model snapshot declares 201 instead, which the wire does not serve. The status
//! therefore does not move with the work the caller submits, and a create this service
//! REFUSES keeps the status its own modelled error declares, so the 200 is a success status
//! rather than a blanket answer.
//!
//! The rows below differ along the work the template declares — no step at all, one step of
//! one task, one step whose parameter space holds several tasks, and several steps, the last
//! of which is the shape a caller submits when it wants work scheduled onto a worker. That
//! is the dimension a create's status must be independent of, and the dimension the suites
//! that drive the scheduler vary.
//!
//! Each row is read back after the create: the job through `GetJob`, its steps through
//! `ListSteps` and each step's tasks through `ListTasks`, so the status is asserted of a
//! create that really did mint the work it was handed rather than of a hollow success. The
//! work a created job holds is owed by the clock, so every read here polls for the CONDITION
//! instead of waiting out a span.
//!
//! Every assertion is driven through a request on the harness the other suites use, so
//! routing, deserialization, constraint validation, the handler and serialization all run,
//! exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, is_resource_id, string_at, Emulator};

/// The status this service answers a create that minted a resource with.
const CREATE_STATUS: u16 = 200;

/// The status a read of an existing resource is answered with, from the `@http` binding of
/// every `Get*` and `List*` of this model (`code: 200`).
const READ_STATUS: u16 = 200;

/// How long a row waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template declaring `steps`, written in JSON.
fn template(name: &str, steps: Value) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// One step of the template: `tasks` tasks under `name`.
///
/// A step with no parameter space is one task; a step whose parameter space declares an `INT`
/// parameter over `tasks` points is that many.
fn step(name: &str, tasks: i64) -> Value {
    let script = json!({"actions": {"onRun": {"command": "echo", "args": ["one"]}}});
    if tasks <= 1 {
        return json!({"name": name, "script": script});
    }
    json!({
        "name": name,
        "parameterSpace": {"taskParameterDefinitions": [{
            "name": "Frame",
            "type": "INT",
            "range": (1..=tasks).collect::<Vec<i64>>(),
        }]},
        "script": script,
    })
}

/// Look again at `path`'s `member` list until it holds `wanted` entries, and answer them.
///
/// The work a created job holds is owed by the clock, so this waits for the CONDITION rather
/// than for a span.
async fn listed_until(
    emulator: &Emulator,
    case: &str,
    path: &str,
    member: &str,
    wanted: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (status, body) = emulator.get(path).await;
        assert_eq!(
            status, READ_STATUS,
            "case {case:?}: expected GET {path} to answer {READ_STATUS}, got {status} with \
             {body}"
        );
        let entries = body
            .get(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a {member} list in {body}"));
        if entries.len() == wanted {
            return entries;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} entries in {member} of GET {path}, last read \
             {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

#[tokio::test]
async fn a_create_answers_the_operations_own_status_whatever_work_it_declares() {
    let name = "create status over declared work";
    let emulator = Emulator::new();
    let farm_id = emulator.farm(name).await;
    let queue_id = emulator.queue(&farm_id, name).await;
    let jobs = format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs");

    // The rows: the work one create declares, from none at all up to several steps of
    // several tasks. Nothing here is what decides the status, which is the point.
    let rows: Vec<(&str, Vec<(&str, i64)>)> = vec![
        ("no step at all", vec![]),
        ("one step of one task", vec![("Render", 1)]),
        ("one step of several tasks", vec![("Render", 4)]),
        ("several steps", vec![("Prepare", 1), ("Render", 3)]),
    ];

    for (case, declared) in rows {
        let steps = Value::Array(
            declared
                .iter()
                .map(|(step_name, tasks)| step(step_name, *tasks))
                .collect(),
        );
        let (status, created) = emulator
            .post(
                &jobs,
                json!({
                    "template": template(case, steps),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, CREATE_STATUS,
            "case {case:?}: expected HTTP {CREATE_STATUS} from the create, got {status} with \
             {created}"
        );
        let job_id = string_at(&created, "jobId");
        assert!(
            is_resource_id(&job_id, "job"),
            "case {case:?}: expected a minted id of the modelled form \
             ^job-[0-9a-f]{{32}}$, got {job_id:?}"
        );

        // The create minted a job: its own reader reports it under the name the template
        // declared.
        let job_path = format!("{jobs}/{job_id}");
        let (status, job) = emulator.get(&job_path).await;
        assert_eq!(
            status, READ_STATUS,
            "case {case:?}: expected the created job to be readable at GET {job_path} with \
             HTTP {READ_STATUS}, got {status} with {job}"
        );
        assert_eq!(
            string_at(&job, "name"),
            case,
            "case {case:?}: expected GetJob to report the name the template declared, got {job}"
        );

        // …and the work that template declared, step by step and task by task.
        let listed = listed_until(
            &emulator,
            case,
            &format!("{job_path}/steps"),
            "steps",
            declared.len(),
        )
        .await;
        for (step_name, tasks) in &declared {
            let summary = listed
                .iter()
                .find(|summary| string_at(summary, "name") == *step_name)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a step named {step_name:?} in {listed:?}")
                });
            let step_id = string_at(summary, "stepId");
            let tasks_path = format!("{job_path}/steps/{step_id}/tasks");
            let listed_tasks =
                listed_until(&emulator, case, &tasks_path, "tasks", *tasks as usize).await;
            assert_eq!(
                listed_tasks.len(),
                *tasks as usize,
                "case {case:?}: expected step {step_name:?} to hold the {tasks} tasks its \
                 parameter space declares, got {listed_tasks:?}"
            );
        }
    }

    // A create this service refuses keeps the status its own modelled error declares, so the
    // success status above is not a blanket answer: a template that is not a document at all
    // is a 400 `ValidationException` (`httpError` 400 on `CreateJob`).
    let case = "a template that cannot be read";
    let (status, refused) = emulator
        .post(
            &jobs,
            json!({
                "template": "{ this is not a job template",
                "templateType": "JSON",
                "priority": 50,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "ValidationException".to_string()),
        "case {case:?}: expected a 400 ValidationException, got {status} with {refused}"
    );
}
