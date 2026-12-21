// SPDX-License-Identifier: CC0-1.0

//! What `ListNotebookExecutions` does with a filter value its member's `@pattern` does not
//! admit, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE: a member this listing FILTERS by is matched, not validated. The `EditorId` it
//! filters by names an editor Amazon EMR minted, so the editor surface reads the whole shape
//! of that value itself and refuses one of another form in its own sentence, naming the
//! member; the `ExecutionEngineId` beside it is a selector the listing matches, so a value
//! nothing matches is a successful EMPTY PAGE — `NotebookExecutions` present and empty —
//! rather than a refusal, whatever characters it carries. Neither is answered by the
//! constraint envelope the member's modelled expression would otherwise draw.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_refused, at, kept_alive_request, Emr};
use crate::notebook_executions::{start_request, REQUEST_VALIDATION};
use crate::refusal_messages::message;

/// The page `ListNotebookExecutions` answers `filter` with: the status, the execution names it
/// reports, and whether the member is present at all.
async fn page(emr: &Emr, filter: Value) -> (u16, Value) {
    emr.call("ListNotebookExecutions", filter).await
}

/// The execution names a 200 page reports, failing the case when the member is absent.
fn reported(case: &str, payload: &Value) -> Vec<String> {
    let executions = at(payload, &["NotebookExecutions"])
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: NotebookExecutions must be present, got {payload}")
        });
    executions
        .iter()
        .filter_map(|execution| {
            at(execution, &["NotebookExecutionName"])
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

/// RULE, first half: a filter that matches nothing is a successful empty page, whatever
/// characters the value carries.
///
/// The rows span what the rule generalises over: an execution engine id carrying a control
/// character the member's `@pattern` does not admit, one carrying a tab it does, one of the
/// cluster-id form that names no cluster, an editor id of the minted form that names no
/// editor, and the two filters together — against a store that DOES hold an execution, so an
/// empty page is a filter that matched nothing rather than an empty service.
#[tokio::test]
async fn a_filter_that_matches_nothing_is_an_empty_page() {
    let emr = Emr::new();
    let cluster = emr.run_job_flow(kept_alive_request("notebook-filters")).await;
    let held = emr
        .ok(
            "StartNotebookExecution",
            start_request("held-execution", &cluster, Some("e-ABCDEFGHIJKLMNOPQRSTUVWXYZ")),
        )
        .await;
    assert!(
        at(&held, &["NotebookExecutionId"]).as_str().is_some(),
        "the start must answer an execution id, got {held}"
    );

    let rows: Vec<(&str, Value)> = vec![
        (
            "an execution engine id carrying a control character",
            json!({ "ExecutionEngineId": "j-KKKKKKKKKKKK\u{1}KKKKKKKKKKKK" }),
        ),
        (
            "an execution engine id carrying a tab",
            json!({ "ExecutionEngineId": "j-KKKK\tKKKK" }),
        ),
        (
            "an execution engine id of the cluster form that names no cluster",
            json!({ "ExecutionEngineId": "j-ZZZZZZZZZZZZZ" }),
        ),
        (
            "an editor id of the minted form that names no editor",
            json!({ "EditorId": "e-ZZZZZZZZZZZZZZZZZZZZZZZZZZ" }),
        ),
        (
            "both filters, neither matching",
            json!({
                "EditorId": "e-ZZZZZZZZZZZZZZZZZZZZZZZZZZ",
                "ExecutionEngineId": "j-KKKK\u{1}KKKK",
            }),
        ),
    ];

    for (case, filter) in rows {
        let (status, payload) = page(&emr, filter).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a filter that matches nothing is a successful page, got {status} \
             with {payload}"
        );
        assert_eq!(
            reported(case, &payload),
            Vec::<String>::new(),
            "case {case:?}: expected an empty page, got {payload}"
        );
        assert!(
            payload.get("Marker").is_none_or(Value::is_null),
            "case {case:?}: an empty page pages no further, got {payload}"
        );
    }

    // The execution the account DOES hold is still listed, so every empty page above was a
    // filter that matched nothing.
    let (status, payload) = page(&emr, json!({})).await;
    assert_eq!(
        status, 200,
        "the unfiltered listing must answer 200, got {status} with {payload}"
    );
    assert_eq!(
        reported("the unfiltered listing", &payload),
        vec!["held-execution".to_string()],
        "the unfiltered listing must report the held execution, got {payload}"
    );
}

/// RULE, second half: the `EditorId` is an id the editor surface reads the shape of, so a
/// value of another form is refused in that surface's own sentence — naming the member and
/// quoting the value as sent — rather than in the constraint envelope its `@pattern` would
/// draw.
///
/// The rows span what the rule generalises over: a control character inside an otherwise
/// well-formed editor id, a tab the member's `@pattern` admits, another resource's prefix and
/// no prefix at all.
#[tokio::test]
async fn an_editor_id_of_another_form_is_refused_by_the_editor_surfaces_own_sentence() {
    let emr = Emr::new();
    let rows: [(&str, &str); 4] = [
        (
            "a control character inside the body",
            "e-KKKKKKKKKKKK\u{1}KKKKKKKKKKKK",
        ),
        ("a tab inside the body", "e-KKKK\tKKKK"),
        ("another resource's prefix", "j-ABCDEFGHIJKLM"),
        ("no prefix at all", "editor"),
    ];

    for (case, editor_id) in rows {
        let case = format!("ListNotebookExecutions filtering by {case}");
        let (status, payload) = page(&emr, json!({ "EditorId": editor_id })).await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            message(&case, &payload),
            format!("editorId '{editor_id}' is not valid."),
            "case {case:?}: unexpected message in {payload}"
        );
    }
}
