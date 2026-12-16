// SPDX-License-Identifier: CC0-1.0

//! What a pipeline's EXECUTION HISTORY reports from the moment the pipeline exists, and
//! what reading that history does to it — driven over the wire this service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rules under test:
//!
//! * creating a pipeline RUNS it once, so the FIRST `ListPipelineExecutions` a client
//!   makes for that pipeline already reports that run — one summary, carrying a
//!   `pipelineExecutionId` that satisfies the modelled `PipelineExecutionId` pattern
//!   (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`), the
//!   `CreatePipeline` member of `TriggerType` and the `executionMode` the pipeline's
//!   declaration resolved to — and `GetPipelineExecution` resolves that id to the same
//!   execution of the same pipeline;
//! * those two operations REPORT the history rather than change it: reading it again,
//!   however many times and at whatever `maxResults` page size, reports that same one
//!   execution and mints no second one, and one pipeline's history never reports
//!   another's run.
//!
//! A client that creates a pipeline and then waits for, lists or diffs its executions —
//! the standard way to confirm a pipeline is live — depends on both: an empty first read
//! leaves it with no baseline to compare against, and a read that minted a run would give
//! it a different baseline on every look.
//!
//! The rows differ along what the rules generalise over: how many actions the pipeline
//! declares, which `pipelineType` and which `ExecutionMode` its declaration states (or
//! states none of), and the `maxResults` the first read passes. Nothing here sleeps: the
//! run the creation started is reported by the create's own store write, so the first
//! read already sees it.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{
    build_stage, is_execution_id, source_stage, Emulator, ROLE_ARN,
};

/// The `ExecutionMode` a declaration stating none resolves to
/// (`PipelineDeclaration$executionMode`: "The default mode is SUPERSEDED").
const DEFAULT_EXECUTION_MODE: &str = "SUPERSEDED";

/// One pipeline whose history is read.
struct HistoryRow {
    /// What makes this row different from the others.
    case: &'static str,
    /// The pipeline's name.
    name: &'static str,
    /// The `pipelineType` the declaration states, `None` for one stating none.
    declared_type: Option<&'static str>,
    /// The `executionMode` the declaration states, `None` for one stating none.
    declared_mode: Option<&'static str>,
    /// How many actions the pipeline's second stage declares.
    build_actions: usize,
    /// The `maxResults` the FIRST read of this pipeline's history passes, `None` for a
    /// read passing none.
    page_size: Option<u32>,
    /// The `executionMode` the creation run must be reported with: the one the
    /// declaration resolved to.
    execution_mode: &'static str,
}

/// The `pipelineExecutionSummaries` `ListPipelineExecutions` reports for `pipeline`, read
/// at `page_size`.
async fn history(emulator: &Emulator, pipeline: &str, page_size: Option<u32>) -> Vec<Value> {
    let mut body = json!({"pipelineName": pipeline});
    if let Some(page_size) = page_size {
        body["maxResults"] = json!(page_size);
    }
    let listed = emulator.ok("ListPipelineExecutions", &body).await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The ids `pipelineExecutionSummaries` reports, in the order they are reported.
fn reported_ids(summaries: &[Value]) -> Vec<&str> {
    summaries
        .iter()
        .map(|summary| {
            summary["pipelineExecutionId"]
                .as_str()
                .unwrap_or_default()
        })
        .collect()
}

/// RULE: a pipeline's execution history is observable from the moment the pipeline
/// exists, and reading it leaves it exactly as it was.
#[tokio::test]
async fn a_created_pipelines_run_is_reported_by_every_read_of_its_history() {
    let rows: [HistoryRow; 6] = [
        HistoryRow {
            case: "a declaration stating neither a type nor a mode, read with no page size",
            name: "hotel-plain",
            declared_type: None,
            declared_mode: None,
            build_actions: 1,
            page_size: None,
            execution_mode: DEFAULT_EXECUTION_MODE,
        },
        HistoryRow {
            case: "a superseded-mode pipeline read at the largest page the model allows",
            name: "sierra-superseded",
            declared_type: None,
            declared_mode: Some("SUPERSEDED"),
            build_actions: 1,
            // `ListPipelineExecutionsInput$maxResults` is `@range(min: 1, max: 100)`.
            page_size: Some(100),
            execution_mode: "SUPERSEDED",
        },
        HistoryRow {
            case: "a queued-mode pipeline read at the smallest page the model allows",
            name: "quebec-queued",
            declared_type: None,
            declared_mode: Some("QUEUED"),
            build_actions: 2,
            page_size: Some(1),
            execution_mode: "QUEUED",
        },
        HistoryRow {
            case: "a parallel-mode pipeline",
            name: "papa-parallel",
            declared_type: Some("V2"),
            declared_mode: Some("PARALLEL"),
            build_actions: 1,
            page_size: Some(2),
            execution_mode: "PARALLEL",
        },
        HistoryRow {
            case: "a pipeline of the older type, with a wider build stage",
            name: "victor-v1",
            declared_type: Some("V1"),
            declared_mode: None,
            build_actions: 3,
            page_size: None,
            execution_mode: DEFAULT_EXECUTION_MODE,
        },
        HistoryRow {
            case: "a pipeline of the newer type",
            name: "whiskey-v2",
            declared_type: Some("V2"),
            declared_mode: None,
            build_actions: 2,
            page_size: Some(100),
            execution_mode: DEFAULT_EXECUTION_MODE,
        },
    ];

    let emulator = Emulator::new();
    let mut runs: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let mut declared = json!({
            "name": row.name,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": "my-bucket"},
            "stages": [source_stage("Source"), build_stage("Build", row.build_actions)],
        });
        if let Some(declared_type) = row.declared_type {
            declared["pipelineType"] = json!(declared_type);
        }
        if let Some(declared_mode) = row.declared_mode {
            declared["executionMode"] = json!(declared_mode);
        }
        emulator
            .ok("CreatePipeline", &json!({"pipeline": declared}))
            .await;

        // The FIRST read of this pipeline's history, with nothing between it and the
        // create: the run the create started is already there to be reported.
        let summaries = history(&emulator, row.name, row.page_size).await;
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: creating a pipeline runs it once, so the first read of its \
             history reports that one execution, got {summaries:?}"
        );
        let summary = &summaries[0];
        let id = summary["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the reported run carries an id, got {summary}")
            })
            .to_string();
        assert!(
            is_execution_id(&id),
            "case {case:?}: the run's id is a modelled PipelineExecutionId, got {id:?}"
        );
        assert_eq!(
            summary["trigger"]["triggerType"],
            json!("CreatePipeline"),
            "case {case:?}: the run the creation started carries the CreatePipeline \
             trigger, got {summary}"
        );
        assert_eq!(
            summary["executionMode"],
            json!(row.execution_mode),
            "case {case:?}: the run is reported with the executionMode the declaration \
             resolved to, got {summary}"
        );

        // The id a client reads out of the history is the id the model's own read of ONE
        // execution takes: a summary naming a run no `GetPipelineExecution` resolves is
        // not an execution a client can follow.
        let fetched = emulator
            .ok(
                "GetPipelineExecution",
                &json!({"pipelineName": row.name, "pipelineExecutionId": id}),
            )
            .await;
        let execution = &fetched["pipelineExecution"];
        assert_eq!(
            execution["pipelineExecutionId"],
            json!(id),
            "case {case:?}: the read of one execution reports the id it was asked for, \
             got {fetched}"
        );
        assert_eq!(
            execution["pipelineName"],
            json!(row.name),
            "case {case:?}: the run belongs to the pipeline whose creation started it, \
             got {fetched}"
        );
        assert_eq!(
            execution["pipelineVersion"],
            json!(1),
            "case {case:?}: the run ran the version the creation stored, got {fetched}"
        );
        runs.push(id);
    }

    // Reading REPORTS: every later read of every pipeline's history, at every page size,
    // reports that pipeline's one creation run and nothing else — so a client that polls
    // the history gets the same baseline on every look, and no read mints a run.
    for (row, run) in rows.iter().zip(&runs) {
        let case = row.case;
        for page_size in [None, Some(1), Some(100)] {
            let summaries = history(&emulator, row.name, page_size).await;
            assert_eq!(
                reported_ids(&summaries),
                vec![run.as_str()],
                "case {case:?}: a read at maxResults {page_size:?} reports the \
                 pipeline's own creation run and no other, got {summaries:?}"
            );
        }
    }

    // One run per pipeline, each its own: an id reported for two pipelines would make the
    // per-pipeline reads above agree without the store holding a run for each.
    let distinct: BTreeSet<&String> = runs.iter().collect();
    assert_eq!(
        distinct.len(),
        runs.len(),
        "each pipeline's creation started an execution of its own, got {runs:?}"
    );
}
