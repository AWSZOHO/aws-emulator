// SPDX-License-Identifier: CC0-1.0

//! What an `EditorId` may be, end to end over the wire.
//!
//! THE RULE: an editor id is MINTED — "the unique identifier of the editor associated with
//! the notebook execution" (`ListNotebookExecutionsInput$EditorId` doc, Smithy model) — as
//! the `e-` prefix followed by a body of ASCII letters and digits no wider than the ids
//! Amazon EMR mints, so a value of any other form names no editor the service could hold and
//! is refused as bad request input: HTTP 400 `ValidationException` carrying the sentence that
//! names the member, quotes the value and states that it is not valid. That holds on the
//! READ that filters by it (`ListNotebookExecutions`, where the alternative is an empty,
//! successful page that silently answers "no executions") exactly as on the WRITE that stores
//! it (`StartNotebookExecution`), it is judged before any state is read or written, and it is
//! the sentence a value PAST the member's own modelled bound is refused with as well.
//!
//! The rows differ along what the rule generalises over: the width of the body (one
//! character, the widest body Amazon EMR mints, one past it, far past it, and past the
//! member's own modelled bound), the prefix (none, a bare one, another resource's), and the
//! characters the body carries. The admitted half
//! is read back through the listing: a well-formed id that names no editor is NOT a refusal
//! — it is a filter that matches nothing, which is a successful empty page.
//!
//! Every case drives the real HTTP path through the harness `tests/all/job_flow_lifecycle.rs`
//! owns; an execution is only ever read back through `ListNotebookExecutions`.

use serde_json::json;
use service_com_amazonaws_emr_elasticmapreduce::state::{
    EDITOR_ID_PREFIX, MAX_EDITOR_ID_BODY_CHARS,
};

use crate::job_flow_lifecycle::{assert_refused, at, kept_alive_request, Emr};
use crate::notebook_executions::{start_request, REQUEST_VALIDATION};
use crate::refusal_messages::message;

/// The sentence Amazon EMR refuses an unusable `EditorId` with, spelled out here rather than
/// read from the service, so a drift in its wording fails these cases.
fn editor_id_refusal(editor_id: &str) -> String {
    format!("editorId '{editor_id}' is not valid.")
}

/// An editor id of `body_chars` body characters, in the form Amazon EMR mints one.
fn editor_id(body_chars: usize) -> String {
    format!("{EDITOR_ID_PREFIX}{}", "Q".repeat(body_chars))
}

/// The values no editor id could be, with the case each one stands for.
///
/// The widths are taken from the service's own statement of the body
/// ([`MAX_EDITOR_ID_BODY_CHARS`]) rather than from a literal. Two rows sit PAST the modelled
/// `@length` of the member (`XmlStringMaxLen256`, 256 characters): Amazon EMR answers this
/// refusal for them too rather than the boundary's counted constraint envelope, so the
/// sentence must not change on either side of that bound.
fn unusable_editor_ids() -> Vec<(String, String)> {
    let one_past = editor_id(MAX_EDITOR_ID_BODY_CHARS + 1);
    let far_past = editor_id(254);
    vec![
        ("one body character past the widest minted body".to_string(), one_past),
        ("a body far past any minted one".to_string(), far_past),
        (
            "one character past the member's modelled bound".to_string(),
            editor_id(255),
        ),
        (
            "far past the member's modelled bound".to_string(),
            editor_id(4_096),
        ),
        ("no prefix at all".to_string(), "SIM2REALEDITOR".to_string()),
        ("a bare prefix".to_string(), EDITOR_ID_PREFIX.to_string()),
        ("the Studio prefix".to_string(), "es-ABCDEFGHIJKLM".to_string()),
        ("the cluster prefix".to_string(), "j-ABCDEFGHIJKLM".to_string()),
        (
            "an ARN of an editor".to_string(),
            "arn:aws:elasticmapreduce:eu-west-1:000000000000:editor/e-ABCDEFGHIJKLM".to_string(),
        ),
        ("a body carrying an underscore".to_string(), "e-ABC_DEF".to_string()),
        ("a body carrying a space".to_string(), "e-ABC DEF".to_string()),
        ("a body carrying a slash".to_string(), "e-ABC/DEF".to_string()),
        ("a body of another script".to_string(), "e-ЭДИТОР".to_string()),
        ("the empty value".to_string(), String::new()),
    ]
}

/// The values that ARE editor ids: the narrowest body, the widest body Amazon EMR mints, and
/// bodies of mixed case and digits.
fn usable_editor_ids() -> Vec<(String, String)> {
    vec![
        ("a one-character body".to_string(), editor_id(1)),
        (
            "the widest minted body".to_string(),
            editor_id(MAX_EDITOR_ID_BODY_CHARS),
        ),
        (
            "a body of letters and digits".to_string(),
            "e-9UXBARS8QCWKUWR9MEEZ4HQMU".to_string(),
        ),
        ("a lower-case body".to_string(), "e-roundtrip".to_string()),
    ]
}

/// THE RULE on the READ: every value that is no editor id is refused, and the listing answers
/// no page at all for it.
#[tokio::test]
async fn a_list_filtered_by_an_unusable_editor_id_is_refused() {
    let emr = Emr::new();

    for (case, value) in unusable_editor_ids() {
        let (status, payload) = emr
            .call("ListNotebookExecutions", json!({ "EditorId": &value }))
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            message(&case, &payload),
            editor_id_refusal(&value),
            "case {case:?}: unexpected message in {payload}"
        );
        assert!(
            at(&payload, &["NotebookExecutions"]).is_null(),
            "case {case:?}: a refusal reports no executions, got {payload}"
        );
    }
}

/// THE SAME RULE on the WRITE: `StartNotebookExecution` refuses the same values with the same
/// sentence, and records nothing — the listing that follows every refusal still reports the
/// one execution the account holds.
#[tokio::test]
async fn an_execution_cannot_be_started_for_an_unusable_editor_id() {
    let emr = Emr::new();
    let cluster = emr.run_job_flow(kept_alive_request("editor-id-write")).await;
    // One execution the account does hold, so each refusal below is a rejected editor id
    // rather than a blanket refusal of the operation.
    let held = emr
        .ok(
            "StartNotebookExecution",
            start_request("held", &cluster, Some("e-HELD")),
        )
        .await;
    let held_id = at(&held, &["NotebookExecutionId"])
        .as_str()
        .unwrap_or_else(|| panic!("StartNotebookExecution must answer an id, got {held}"))
        .to_string();

    for (case, value) in unusable_editor_ids() {
        let (status, payload) = emr
            .call(
                "StartNotebookExecution",
                start_request(&format!("for-{case}"), &cluster, Some(&value)),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            message(&case, &payload),
            editor_id_refusal(&value),
            "case {case:?}: unexpected message in {payload}"
        );
    }

    // Nothing of the refused requests was recorded: the account still holds exactly the one
    // execution that was started with an editor id the rule admits.
    let listed = emr.ok("ListNotebookExecutions", json!({})).await;
    let ids: Vec<String> = at(&listed, &["NotebookExecutions"])
        .as_array()
        .map(|executions| {
            executions
                .iter()
                .map(|execution| {
                    execution["NotebookExecutionId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![held_id],
        "case \"after the refusals\": the account must hold exactly the one execution it \
         started, got {listed}"
    );
}

/// THE OTHER HALF of the rule: an editor id of the form Amazon EMR mints is served — the
/// execution started for it is reported back under that id, and the SAME form naming no
/// editor at all is a filter that matches nothing rather than a refusal.
#[tokio::test]
async fn an_editor_id_of_the_minted_form_filters_rather_than_refuses() {
    let emr = Emr::new();
    let cluster = emr.run_job_flow(kept_alive_request("editor-id-read")).await;

    for (case, value) in usable_editor_ids() {
        // The execution this editor ran, which the filter must report back for it.
        let started = emr
            .ok(
                "StartNotebookExecution",
                start_request(&case, &cluster, Some(&value)),
            )
            .await;
        let started_id = at(&started, &["NotebookExecutionId"])
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an id must be answered, got {started}"))
            .to_string();

        let listed = emr
            .ok("ListNotebookExecutions", json!({ "EditorId": &value }))
            .await;
        let reported: Vec<String> = at(&listed, &["NotebookExecutions"])
            .as_array()
            .map(|executions| {
                executions
                    .iter()
                    .map(|execution| {
                        (
                            execution["NotebookExecutionId"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            execution["EditorId"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .filter(|(_, editor)| editor == &value)
                    .map(|(id, _)| id)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            reported,
            vec![started_id],
            "case {case:?}: the listing must report the execution this editor ran, got {listed}"
        );
    }

    // An editor id of the same form that no execution names: a successful empty page, not a
    // refusal.
    let case = "a well-formed id no execution names";
    let listed = emr
        .ok(
            "ListNotebookExecutions",
            json!({ "EditorId": editor_id(MAX_EDITOR_ID_BODY_CHARS - 1) }),
        )
        .await;
    let reported = at(&listed, &["NotebookExecutions"])
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        reported, 0,
        "case {case:?}: expected an empty page, got {listed}"
    );
}
