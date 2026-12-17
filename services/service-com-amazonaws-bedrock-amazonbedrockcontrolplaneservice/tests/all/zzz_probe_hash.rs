// SPDX-License-Identifier: CC0-1.0

//! A PROBE across the three surfaces of one build workflow's ANNOTATION SET — the hash a
//! write answers, the hash a read reports and the token the next write is accepted with —
//! driven end to end over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **One annotation set, one hash**: the `annotationSetHash` an update answers is the hash a
//! read of the same pair reports, is the token the next update is accepted with, and changes
//! exactly when the corrections do — so a client that writes, re-reads and writes again walks
//! one set forward without ever re-reading a hash it was not handed.
//!
//! The per-rule tables live in the suites that own each surface
//! (`tests/all/automated_reasoning_policy_annotations.rs`,
//! `tests/all/automated_reasoning_policy_annotation_updates.rs`); this is the one row that
//! crosses them.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// `GetAutomatedReasoningPolicyAnnotations`: the pair travels as path labels.
async fn read_annotations(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/annotations",
            label(policy_arn)
        ),
        None,
    )
    .await
}

#[tokio::test]
async fn one_annotation_set_has_one_hash_across_its_write_and_its_reads() {
    let emu = emulator();
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": "probed annotations" })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    let policy_arn = created.text("policyArn");

    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/REFINE_POLICY/start",
                label(&policy_arn)
            ),
            Some(json!({
                "workflowContent": { "policyRepairAssets": { "annotations": [] } },
            })),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyBuildWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
    let id = started.text("buildWorkflowId");

    let read = read_annotations(&emu, &policy_arn, &id).await;
    assert_eq!(
        read.status, 200,
        "GetAutomatedReasoningPolicyAnnotations must answer 200, got {} {:?}",
        read.status, read.body
    );
    let token = read.text("annotationSetHash");

    // The write is accepted with the token the read handed out, and answers the hash of what
    // it wrote.
    let annotations = vec![json!({ "addRule": { "expression": "(not breakfastIncluded)" } })];
    let written = emu
        .call(
            "PATCH",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{id}/annotations",
                label(&policy_arn)
            ),
            Some(json!({
                "annotations": annotations,
                "lastUpdatedAnnotationSetHash": token,
            })),
        )
        .await;
    assert_eq!(
        written.status, 200,
        "UpdateAutomatedReasoningPolicyAnnotations must answer 200, got {} {:?}",
        written.status, written.body
    );
    let written_hash = written.text("annotationSetHash");
    assert_ne!(
        written_hash, token,
        "the corrections changed, so the hash must have: got {written_hash:?}"
    );

    // The read of the same pair reports that very hash, beside the corrections it is the
    // hash of.
    let reread = read_annotations(&emu, &policy_arn, &id).await;
    assert_eq!(
        reread.text("annotationSetHash"),
        written_hash,
        "the read must report the hash the write answered, got {:?}",
        reread.get("annotationSetHash")
    );
    assert_eq!(
        reread.get("annotations"),
        Value::Array(annotations.clone()),
        "the read must report the corrections the write left, got {:?}",
        reread.get("annotations")
    );
    assert_eq!(
        reread.instant("updatedAt"),
        written.instant("updatedAt"),
        "the read must report the instant of the write, got {:?}",
        reread.get("updatedAt")
    );

    // And that hash is the token the NEXT write is accepted with, while the one the first
    // write was made under is now stale.
    let stale = emu
        .call(
            "PATCH",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{id}/annotations",
                label(&policy_arn)
            ),
            Some(json!({ "annotations": [], "lastUpdatedAnnotationSetHash": token })),
        )
        .await;
    assert_eq!(
        stale.status, 400,
        "a write against the superseded token must be refused 400, got {} {:?}",
        stale.status, stale.body
    );
    let cleared = emu
        .call(
            "PATCH",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{id}/annotations",
                label(&policy_arn)
            ),
            Some(json!({ "annotations": [], "lastUpdatedAnnotationSetHash": written_hash })),
        )
        .await;
    assert_eq!(
        cleared.status, 200,
        "a write against the current token must be accepted, got {} {:?}",
        cleared.status, cleared.body
    );
    assert_eq!(
        cleared.text("annotationSetHash"),
        token,
        "clearing the set must report the hash the empty set is under again, got {:?}",
        cleared.get("annotationSetHash")
    );
}
