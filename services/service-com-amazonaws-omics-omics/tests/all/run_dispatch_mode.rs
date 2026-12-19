// SPDX-License-Identifier: CC0-1.0

//! What a run read reports about the DISPATCH the run was started in.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes. The HTTP harness is the one `private_workflow_runs`
//! owns and the batch helpers are `run_batches`'; only the rows live here.
//!
//! The rule under test: a run read states the dispatch the run was started in, read off the
//! run's own record — the standard dispatch for a run started on its own, and the batch
//! dispatch for a run a `StartRunBatch` submitted, which is the run that carries a `batchId`.
//! The member is answered although this on-disk model declares none
//! (`smithy_query(query="operation",operation="GetRun")`), so the mode and the batch one read
//! reports always agree, and a read states it without changing it.
//!
//! The rows differ along what the rule generalises over: how the run was dispatched (on its
//! own, or submitted by a batch), and more than one run of each dispatch, so what is asserted
//! is the dispatch and not one run.

use serde_json::{json, Value};

use service_com_amazonaws_omics_omics::state::{RUN_MODE_BATCH, RUN_MODE_STANDARD};

use crate::private_workflow_runs::{
    created_id, emulator, get_run, page_of, start_run, start_run_body, workflow_for_runs,
};
use crate::run_batches::{await_batch_status, batch_on_its_own_workflow, list_runs_in_batch};

/// The `BatchStatus` a batch holds once every run it planned has been submitted — the state
/// the batch's runs are records of the run store in.
/// Source: `smithy_query(query="shape",shape="BatchStatus")` -> CREATING | PENDING |
/// SUBMITTING | INPROGRESS | STOPPING | CANCELLED | FAILED | PROCESSED | RUNS_DELETING |
/// RUNS_DELETE_FAILED | RUNS_DELETED.
const SUBMITTED: &str = "INPROGRESS";

/// One run of the table: how it was dispatched, and what the read must report for it.
struct Row {
    /// How the row is named in a failure.
    case: String,
    /// The run the read addresses.
    id: String,
    /// The batch that submitted it, for a run one did.
    batch: Option<String>,
    /// The mode the read must report.
    mode: &'static str,
}

/// RULE: a run read reports the dispatch the run was started in, and that mode agrees with
/// the batch the same read reports.
#[tokio::test]
async fn a_run_read_reports_the_dispatch_the_run_was_started_in() {
    let router = emulator();
    let mut rows: Vec<Row> = Vec::new();

    // Runs started on their own, more than one, so what is asserted is the dispatch.
    let workflow_id = workflow_for_runs(&router, "dispatch-mode").await;
    for name in ["first", "second"] {
        let case = format!("a run started on its own ({name})");
        let body = start_run_body(&workflow_id, &format!("dispatch-{name}"), &json!({}));
        let (status, response) = start_run(&router, &body).await;
        let id = created_id(&case, status, &response);
        rows.push(Row {
            case,
            id,
            batch: None,
            mode: RUN_MODE_STANDARD,
        });
    }

    // And the runs ONE batch submitted, each of which carries that batch's id.
    let batch_case = "runs a batch submitted";
    let (_, batch_id) = batch_on_its_own_workflow(&router, batch_case, &["alpha", "beta"]).await;
    await_batch_status(&router, &batch_id, SUBMITTED).await;
    let (status, page) = list_runs_in_batch(&router, &batch_id, "").await;
    assert_eq!(
        status, 200,
        "case {batch_case:?}: expected 200 from ListRunsInBatch, got {page:?}"
    );
    let submitted = page_of(batch_case, "runs", &page);
    assert_eq!(
        submitted.len(),
        2,
        "case {batch_case:?}: expected the batch's two runs, got {submitted:?}"
    );
    for run in &submitted {
        let id = run
            .get("runId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {batch_case:?}: a listed run carried no runId, got {run:?}")
            })
            .to_string();
        rows.push(Row {
            case: format!("a run batch {batch_id} submitted ({id})"),
            id,
            batch: Some(batch_id.clone()),
            mode: RUN_MODE_BATCH,
        });
    }

    // The table spans both dispatches, so neither value is asserted alone.
    let modes: Vec<&str> = rows.iter().map(|row| row.mode).collect();
    assert!(
        modes.contains(&RUN_MODE_STANDARD) && modes.contains(&RUN_MODE_BATCH),
        "the table must span both dispatches, got {modes:?}"
    );

    for row in &rows {
        let Row {
            case,
            id,
            batch,
            mode,
        } = row;
        let (status, body) = get_run(&router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 reading run {id}, got {body:?}"
        );
        let reported = body.get("runMode").and_then(Value::as_str);
        assert_eq!(
            reported,
            Some(*mode),
            "case {case:?}: expected runMode {mode:?}, got {reported:?} in {body:?}"
        );
        let reported_batch = body.get("batchId").and_then(Value::as_str);
        assert_eq!(
            reported_batch,
            batch.as_deref(),
            "case {case:?}: expected batchId {batch:?} beside the mode, got \
             {reported_batch:?} in {body:?}"
        );

        // A read states the mode without changing it: the next read says the same.
        let (status, again) = get_run(&router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 reading run {id} again, got {again:?}"
        );
        assert_eq!(
            again.get("runMode"),
            body.get("runMode"),
            "case {case:?}: a second read must report the same runMode, got {again:?}"
        );
    }
}
