// SPDX-License-Identifier: CC0-1.0

//! A `SEQUENTIAL` array on capacity that can take NO Amazon ECS task: what orders its children,
//! and what each of them then reports — end to end over the wire.
//!
//! RULE under test: **a `dependsOn` entry whose type is `SEQUENTIAL` orders the children of the
//! array it is submitted with — child `i` is held until the child at `i - 1` is terminal, whatever
//! capacity is free — and each child is an INDEPENDENT run of the one program its job definition
//! declares, performed with the reserved array-index variable set to its own index, wherever that
//! program is performed: so each child settles with its own `arrayProperties.index`, the status its
//! program exited with and a log stream of its own holding exactly the lines it printed, the parent
//! settles on what they add up to, and the lines of child `i` are not earlier than child `i - 1`'s
//! last.**
//!
//! `SubmitJob$dependsOn`: "You can specify a `SEQUENTIAL` type dependency without specifying a job
//! ID for array jobs so that each child array job completes sequentially, starting at index 0".
//! `ArrayPropertiesDetail$index` is "the job index within the array that's associated with this
//! job … returned for array job children", `$statusSummary` is "a summary of the number of array
//! job children in each available job status … returned for parent array jobs",
//! `ContainerDetail$exitCode` is "the exit code returned upon completion" and `$logStreamName`
//! "the name of the Amazon CloudWatch Logs log stream that's associated with the container".
//! `ListJobs$arrayJobId`: "specifying an array job ID with this parameter lists all child jobs
//! from within the specified array".
//!
//! What this suite adds over [`crate::sequential_array_children_run_in_index_order`], which pins
//! the same rule for children placed as Amazon ECS TASKS, is the other placement this service
//! has: capacity that can take no task at all, where the declared program is performed in this
//! process. The ordering contract is the DEPENDENCY's, so it holds on both.
//!
//! The rows differ along what the rule generalises over: the array's SIZE and whether the program
//! each child runs states a WAIT of its own (two lines around a dwell) or ends at once (one line),
//! because the ordering must hold either way.
//!
//! Sources: `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")`,
//! `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail,JobDependency")`,
//! `smithy_query(query="shape",shape="ContainerDetail")` and
//! `smithy_query(query="shape",shape="JobStatus")`.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{describe_job, job_definition, job_queue, Batch};

/// `ArrayJobDependency$SEQUENTIAL`, spelled out rather than imported so a wrong constant in the
/// implementation cannot make this suite pass.
const SEQUENTIAL: &str = "SEQUENTIAL";

/// The terminal `JobStatus` every child of these rows reaches, and the one none of them is in.
/// Source: `smithy_query(query="shape",shape="JobStatus")`.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// The `JobStatus` values no child of a settled array is in any more.
const LIVE_STATUSES: &[&str] = &["SUBMITTED", "PENDING", "RUNNABLE", "STARTING", "RUNNING"];

/// Every `JobStatus` `ListJobs` is enumerated across, so the children are counted wherever they
/// are rather than only where this suite expects them.
const EVERY_STATUS: &[&str] = &[
    "SUBMITTED",
    "PENDING",
    "RUNNABLE",
    "STARTING",
    "RUNNING",
    "SUCCEEDED",
    "FAILED",
];

/// How many times a poll looks before it gives up: many times the spans this service owes a
/// child's lifecycle, so a loaded host delays a row instead of breaking it.
const POLLS: usize = 1_200;

/// How long one look waits before the next, well under one clock-owed span.
fn poll_interval() -> Duration {
    let span = u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500);
    Duration::from_millis((span / 10).max(5))
}

/// One row: the array's size and the program every child of it runs.
struct Row {
    case: &'static str,
    size: i32,
    /// The `sh -c` text every child's container runs.
    program: &'static str,
    /// The lines child `index` prints, in order.
    lines: fn(i32) -> Vec<String>,
}

const ROWS: &[Row] = &[
    Row {
        // A program that states a WAIT of its own, with a line on either side of it, so the
        // ordering is observable in the lines as well as in the statuses.
        case: "three children whose program dwells between two lines",
        size: 3,
        program: "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; \
                  echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
        lines: |index| vec![format!("BEGIN={index}"), format!("END={index}")],
    },
    Row {
        // The smallest array the member admits, whose program ends at once.
        case: "two children whose program ends at once",
        size: 2,
        program: "echo ONLY=$AWS_BATCH_JOB_ARRAY_INDEX",
        lines: |index| vec![format!("ONLY={index}")],
    },
];

/// The log group this row's children deliver to — one per row, so "the group holds exactly these
/// streams" is a statement about this row's own children.
fn log_group(row_index: usize) -> String {
    format!("/emulator/batch/seq-no-task-{row_index}")
}

/// `containerProperties` running `program`, delivering its output to `group` through the
/// `awslogs` driver.
fn container(program: &str, group: &str) -> Value {
    json!({
        "image": "busybox",
        "command": ["sh", "-c", program],
        "resourceRequirements": [
            {"type": "VCPU", "value": "0.25"},
            {"type": "MEMORY", "value": "512"},
        ],
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {"awslogs-group": group},
        },
    })
}

/// The events CloudWatch Logs holds in `stream` of `group`, oldest first, as (timestamp, message).
async fn delivered(batch: &Batch, group: &str, stream: &str) -> Vec<(i64, String)> {
    let (status, body) = batch
        .logs(
            "GetLogEvents",
            json!({
                "logGroupName": group,
                "logStreamName": stream,
                "startFromHead": true,
            }),
        )
        .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| {
            Some((
                event["timestamp"].as_i64()?,
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Look again until `stream` holds `wanted` events, and answer them.
async fn until_delivered(
    batch: &Batch,
    case: &str,
    group: &str,
    stream: &str,
    wanted: usize,
) -> Vec<(i64, String)> {
    for _ in 0..POLLS {
        let held = delivered(batch, group, stream).await;
        if held.len() >= wanted {
            return held;
        }
        tokio::time::sleep(poll_interval()).await;
    }
    panic!(
        "case {case}: expected {wanted} event(s) in {stream:?}, got {:?}",
        delivered(batch, group, stream).await
    );
}

/// Look again until `job_id` reports a terminal `JobStatus`, and answer its detail.
async fn until_terminal(batch: &Batch, case: &str, job_id: &str) -> Value {
    for _ in 0..POLLS {
        let detail = describe_job(batch, job_id).await;
        if detail["status"]
            .as_str()
            .is_some_and(state::is_terminal_status)
        {
            return detail;
        }
        tokio::time::sleep(poll_interval()).await;
    }
    panic!(
        "case {case}: expected {job_id} to settle, last {}",
        describe_job(batch, job_id).await
    );
}

/// The ids `ListJobs` enumerates for the array `parent_id` across every `JobStatus`, sorted.
async fn listed_children(batch: &Batch, parent_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for status in EVERY_STATUS {
        let body = batch
            .ok(
                "/v1/listjobs",
                json!({"arrayJobId": parent_id, "jobStatus": status}),
            )
            .await;
        for summary in body["jobSummaryList"].as_array().into_iter().flatten() {
            if let Some(id) = summary["jobId"].as_str() {
                ids.push(id.to_string());
            }
        }
    }
    ids.sort_unstable();
    ids
}

/// The streams `group` holds, by name.
async fn streams_of(batch: &Batch, group: &str) -> Vec<String> {
    let (_, body) = batch
        .logs("DescribeLogStreams", json!({"logGroupName": group}))
        .await;
    let mut names: Vec<String> = body["logStreams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
        .collect();
    names.sort_unstable();
    names
}

/// RULE: a `SEQUENTIAL` entry orders an array's children one at a time by index on capacity that
/// can take no Amazon ECS task, and every child is an independent run reporting its own index,
/// exit status, terminal status and log stream — with the parent's summary counting them.
#[tokio::test]
async fn a_sequential_array_runs_its_children_in_index_order_without_a_task() {
    let batch = Batch::new();
    let environment =
        managed_compute_environment(&batch, "ce-seq-no-task", state::STATE_ENABLED).await;
    let queue_arn = job_queue(&batch, "q-seq-no-task", &environment).await;

    // Every row is submitted BEFORE any is waited on, so the spans the clock owes the rows run
    // together rather than one row after another.
    let mut submitted: Vec<String> = Vec::with_capacity(ROWS.len());
    for (row_index, row) in ROWS.iter().enumerate() {
        let group = log_group(row_index);
        let (status, body) = batch
            .logs("CreateLogGroup", json!({"logGroupName": &group}))
            .await;
        assert_eq!(
            status, 200,
            "case {}: CreateLogGroup {group:?} answered {status} {body}",
            row.case
        );
        let (definition, _) = job_definition(
            &batch,
            &format!("jd-seq-no-task-{row_index}"),
            container(row.program, &group),
        )
        .await;
        let answered = batch
            .ok(
                "/v1/submitjob",
                json!({
                    "jobName": format!("seq-no-task-{row_index}"),
                    "jobQueue": &queue_arn,
                    "jobDefinition": definition,
                    "arrayProperties": {"size": row.size},
                    // The documented sequential-array form: a type with no job id, so the
                    // dependency is between the children of this very submission.
                    "dependsOn": [{"type": SEQUENTIAL}],
                }),
            )
            .await;
        submitted.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {}: expected the array's jobId, got {answered}", row.case)
                })
                .to_string(),
        );
    }

    for ((row_index, row), parent_id) in ROWS.iter().enumerate().zip(submitted.iter()) {
        let case = row.case;
        let group = log_group(row_index);

        // The PARENT settles on what its children add up to, with the summary counting them.
        let parent = until_terminal(&batch, case, parent_id).await;
        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case}: every child's program exits zero, so the parent settles {SUCCEEDED}, \
             got {parent}"
        );
        let summary = &parent["arrayProperties"]["statusSummary"];
        assert_eq!(
            parent["arrayProperties"]["size"].as_i64(),
            Some(i64::from(row.size)),
            "case {case}: expected the parent to report the array's size, got {parent}"
        );
        assert_eq!(
            summary[SUCCEEDED].as_i64(),
            Some(i64::from(row.size)),
            "case {case}: expected all {} children counted as {SUCCEEDED}, got {parent}",
            row.size
        );
        assert_eq!(
            summary[FAILED].as_i64(),
            Some(0),
            "case {case}: no child failed, so {FAILED} counts none, got {parent}"
        );
        for live in LIVE_STATUSES {
            assert_eq!(
                summary[*live].as_i64(),
                Some(0),
                "case {case}: every child is terminal, so {live} counts none, got {parent}"
            );
        }

        // `ListJobs` over the array enumerates exactly its children, under the
        // `<parent>:<index>` ids every job-addressing call takes.
        let mut wanted_ids: Vec<String> = (0..row.size)
            .map(|index| state::array_child_job_id(parent_id, index))
            .collect();
        let listed = listed_children(&batch, parent_id).await;
        wanted_ids.sort_unstable();
        assert_eq!(
            listed, wanted_ids,
            "case {case}: expected every status together to enumerate exactly the array's children"
        );

        // Each CHILD is an independent run of the one program, with its own index.
        let mut streams: Vec<String> = Vec::with_capacity(row.size as usize);
        let mut first_lines: Vec<i64> = Vec::with_capacity(row.size as usize);
        let mut last_lines: Vec<i64> = Vec::with_capacity(row.size as usize);
        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(row.size as usize);
        for index in 0..row.size {
            let child_case = format!("{case}: child {index}");
            let child_id = state::array_child_job_id(parent_id, index);
            let detail = until_terminal(&batch, &child_case, &child_id).await;
            assert_eq!(
                detail["status"].as_str(),
                Some(SUCCEEDED),
                "case {child_case}: expected the child to settle {SUCCEEDED}, got {detail}"
            );
            assert_eq!(
                detail["arrayProperties"]["index"].as_i64(),
                Some(i64::from(index)),
                "case {child_case}: expected the child to report its own index, got {detail}"
            );
            assert_eq!(
                detail["container"]["exitCode"].as_i64(),
                Some(0),
                "case {child_case}: expected the status its program exited with, got {detail}"
            );
            // WHAT holds the child back is the dependency the array form gave it: the index
            // before it, and nothing at all for index 0.
            let wanted_dependencies = if index > 0 {
                json!([{
                    "jobId": state::array_child_job_id(parent_id, index - 1),
                    "type": SEQUENTIAL,
                }])
            } else {
                json!([])
            };
            assert_eq!(
                detail["dependsOn"], wanted_dependencies,
                "case {child_case}: expected {wanted_dependencies} as the child's own \
                 dependencies, got {detail}"
            );
            let stream = detail["container"]["logStreamName"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {child_case}: expected the container to name its stream, got \
                         {detail}"
                    )
                })
                .to_string();

            // The lines that stream holds are the ones this child's own container printed, with
            // the index variable expanded to ITS index.
            let wanted = (row.lines)(index);
            let events = until_delivered(&batch, &child_case, &group, &stream, wanted.len()).await;
            let messages: Vec<String> = events.iter().map(|(_, line)| line.clone()).collect();
            assert_eq!(
                messages, wanted,
                "case {child_case}: expected exactly the lines its container printed with the \
                 index expanded to {index}, got {messages:?}"
            );
            first_lines.push(events.first().map(|(at, _)| *at).unwrap_or_default());
            last_lines.push(events.last().map(|(at, _)| *at).unwrap_or_default());
            windows.push((
                detail["startedAt"].as_i64().unwrap_or_else(|| {
                    panic!(
                        "case {child_case}: a child whose container ran reports startedAt, got \
                         {detail}"
                    )
                }),
                detail["stoppedAt"].as_i64().unwrap_or_else(|| {
                    panic!(
                        "case {child_case}: a child whose container ran reports stoppedAt, got \
                         {detail}"
                    )
                }),
            ));
            streams.push(stream);
        }

        // Each child writes to a stream of its OWN, and the group holds exactly those streams.
        let mut unique = streams.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            streams.len(),
            "case {case}: each child writes to a stream of its own, got {streams:?}"
        );
        assert_eq!(
            streams_of(&batch, &group).await,
            unique,
            "case {case}: expected {group} to hold exactly the children's own streams"
        );

        // THE ORDERING: child i runs only once child i-1 has stopped, and the lines of their
        // streams say the same.
        for index in 1..streams.len() {
            assert!(
                windows[index].0 >= windows[index - 1].1,
                "case {case}: a child of a {SEQUENTIAL} array runs only once the index before it \
                 has stopped, got the run windows {windows:?}"
            );
            assert!(
                first_lines[index] >= last_lines[index - 1],
                "case {case}: the first line of child {index} is not earlier than the last line \
                 of child {}, got {first_lines:?} against {last_lines:?}",
                index - 1
            );
        }
    }
}
