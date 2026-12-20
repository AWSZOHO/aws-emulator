// SPDX-License-Identifier: CC0-1.0

//! WRITING the ANNOTATION SET of an Automated Reasoning policy build workflow end-to-end:
//! `UpdateAutomatedReasoningPolicyAnnotations` replaces the corrections a build carries and
//! `GetAutomatedReasoningPolicyAnnotations` reads back exactly what it wrote, over the same
//! `MultiServiceRouter` the emulator boots.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **The update REPLACES the set**: the annotations a workflow carries afterwards are
//!    exactly the list the request submitted — not a merge of it with what was there — so
//!    the empty list clears the set and a longer list grows it. The response reports the
//!    pair it was addressed with, the hash of the set it just wrote
//!    (`smithy_query(query="operation",operation="UpdateAutomatedReasoningPolicyAnnotations")`)
//!    and the instant of the write, and a read of the same pair reports all three again.
//!    The rows span set sizes 0, 1, 2, 7 and the modelled maximum of 10, replacements in
//!    both directions and a replacement by the same content.
//!
//!    A build workflow holds the EMPTY set until a write puts corrections on it, whatever
//!    `sourceContent` its start carried, so every row below reaches the set it replaces
//!    through a write of its own.
//! 2. **`lastUpdatedAnnotationSetHash` is the concurrency token**: a write whose hash is not
//!    the hash of the set the workflow currently holds is refused 400 `ConflictException`
//!    with this service's wording, and persists NOTHING — the rows span a hash that was
//!    current before an earlier write, the hash of another set and a hash nothing ever
//!    minted, each one a value `AutomatedReasoningPolicyHash` admits. That wording is FIXED
//!    TEXT for the error class: it reads the same whichever admitted hash was quoted, which
//!    pair was addressed and what the refused write submitted, interpolating neither hash
//!    nor the pair.
//! 3. **Writes chain**: the hash one update answers is the token the next update is accepted
//!    with, so a caller can walk a workflow's annotations forward without re-reading it.
//! 4. **The set is addressed by the policy AND the workflow**: an ARN naming no policy of
//!    this account, an id nothing started, and one policy's workflow id under another policy
//!    are each refused `ResourceNotFoundException` with this service's wording for the half
//!    that is missing, and one policy's write leaves another policy's set alone.
//!
//! Every expectation is derived from the model, cited per rule
//! (`smithy_query(query="operation",operation="UpdateAutomatedReasoningPolicyAnnotations")` /
//! `query="shape"`). The requests go through `crate::support` — the ONE harness every suite
//! in this crate drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, wall_clock_seconds, Emulator, Reply, ACCOUNT, REGION};

/// The `ResourceNotFoundException` message a request addressing an Automated Reasoning
/// policy this account holds none of is answered with.
const POLICY_NOT_FOUND_MESSAGE: &str = "Policy does not exist";

/// The `ResourceNotFoundException` message a request addressed BY a `buildWorkflowId` this
/// policy holds no workflow under is answered with.
const WORKFLOW_NOT_FOUND_MESSAGE: &str = "Build WorkflowExecution not found";

/// The `ConflictException` message a write held against a hash that is not the stored set's
/// is refused with — fixed text, carrying neither the pair it addressed nor either hash.
const STALE_HASH_MESSAGE: &str = "Conflict with updating annotations: The expected annotation \
                                  set hash is different from existing one.";

/// A `buildWorkflowId` nothing has minted that is still one the member's pattern admits
/// (`^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$`), so a
/// request carrying it is refused for the resource being absent rather than for the id being
/// malformed.
const UNMINTED_WORKFLOW_ID: &str = "00000000-0000-4000-8000-000000000000";

/// A hash no annotation set digests to that is still a value
/// `AutomatedReasoningPolicyHash` admits (`@length(128, 128)`, `^[0-9a-z]{128}$`), so a
/// request carrying it reaches the handler's concurrency check.
fn unminted_hash() -> String {
    "0".repeat(128)
}

/// The LAST value `AutomatedReasoningPolicyHash` admits: 128 of the highest digit its
/// `@pattern` (`^[0-9a-z]{128}$`) allows, so a row carrying it is as far from any digest as
/// the member's own range reaches.
fn highest_admitted_hash() -> String {
    "z".repeat(128)
}

/// `current` with ONE digit changed — the NEAREST stale token a caller can quote, so the
/// refusal is shown not to be keyed to how far the submitted hash is from the stored one.
fn hash_off_by_one_digit(current: &str) -> String {
    let mut digits: Vec<char> = current.chars().collect();
    let last = digits
        .len()
        .checked_sub(1)
        .expect("a reported annotation set hash is not empty");
    digits[last] = if digits[last] == '0' { '1' } else { '0' };
    digits.into_iter().collect()
}

/// Create a policy and hand back the `policyArn` it minted.
async fn policy(emu: &Emulator, name: &str) -> String {
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": name })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// Start a `REFINE_POLICY` build and hand back the `buildWorkflowId` it minted. Its repair
/// content carries the empty annotation list the member's `@length(min: 0)` admits
/// (`AutomatedReasoningPolicyBuildWorkflowRepairContent$annotations`), since what a start
/// carries is what the build is run on rather than the set a read of it reports.
async fn start(emu: &Emulator, policy_arn: &str) -> String {
    let path = format!(
        "/automated-reasoning-policies/{}/build-workflows/REFINE_POLICY/start",
        label(policy_arn)
    );
    let started = emu
        .call(
            "POST",
            &path,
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
    started.text("buildWorkflowId")
}

/// Put `annotations` on a freshly started workflow's set — the write every row reaches the
/// set it then replaces through — and hand back the hash that write answered.
async fn seed(emu: &Emulator, policy_arn: &str, id: &str, annotations: &[Value]) -> String {
    let token = current_hash(emu, policy_arn, id).await;
    if annotations.is_empty() {
        return token;
    }
    let written = update_annotations(emu, policy_arn, id, annotations, &token).await;
    assert_eq!(
        written.status, 200,
        "the write that puts a set on a workflow must answer 200, got {} {:?}",
        written.status, written.body
    );
    written.text("annotationSetHash")
}

/// Whether two annotation lists hold the same corrections.
///
/// The digest a set is reported under is taken over its corrections in the order the union
/// declares them rather than the order they were written in, so two lists holding the same
/// corrections report one hash. No row below permutes two corrections of the SAME kind,
/// which is the one case the written order is kept in.
fn same_set(left: &[Value], right: &[Value]) -> bool {
    let mut left: Vec<String> = left.iter().map(Value::to_string).collect();
    let mut right: Vec<String> = right.iter().map(Value::to_string).collect();
    left.sort();
    right.sort();
    left == right
}

/// `GetAutomatedReasoningPolicyAnnotations`: the pair travels as path labels and the request
/// carries no body.
async fn get_annotations(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> Reply {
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

/// `UpdateAutomatedReasoningPolicyAnnotations`: `PATCH` on the same path, with the whole
/// annotation list and the concurrency token in the body.
async fn update_annotations(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    annotations: &[Value],
    last_updated_annotation_set_hash: &str,
) -> Reply {
    emu.call(
        "PATCH",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/annotations",
            label(policy_arn)
        ),
        Some(json!({
            "annotations": annotations,
            "lastUpdatedAnnotationSetHash": last_updated_annotation_set_hash,
        })),
    )
    .await
}

/// The hash a read of this pair reports for the set it currently holds.
async fn current_hash(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> String {
    let read = get_annotations(emu, policy_arn, build_workflow_id).await;
    assert_eq!(
        read.status, 200,
        "GetAutomatedReasoningPolicyAnnotations must answer 200, got {} {:?}",
        read.status, read.body
    );
    read.text("annotationSetHash")
}

/// Whether `hash` is one `AutomatedReasoningPolicyHash` admits: 128 digits of `[0-9a-z]`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyHash")`).
fn is_policy_hash(hash: &str) -> bool {
    hash.len() == 128
        && hash
            .chars()
            .all(|digit| digit.is_ascii_digit() || digit.is_ascii_lowercase())
}

/// Annotations spanning several members of `AutomatedReasoningPolicyAnnotation`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")`), so a row's
/// submitted set is not keyed to one correction's shape.
fn assorted_annotations() -> Vec<Value> {
    vec![
        json!({
            "addType": {
                "name": "Order status",
                "description": "where an order has got to",
                "values": [{ "value": "placed", "description": "the order is in" }],
            },
        }),
        json!({ "deleteType": { "name": "Order status" } }),
        json!({
            "addVariable": {
                "name": "days_since_delivery",
                "type": "number",
                "description": "how long ago the order arrived",
            },
        }),
        json!({ "deleteVariable": { "name": "days_since_delivery" } }),
        json!({ "addRule": { "expression": "days_since_delivery <= 30" } }),
        json!({ "deleteRule": { "ruleId": "R00000000002" } }),
        json!({ "ingestContent": { "content": "Refunds follow the returns window." } }),
    ]
}

/// `count` `addRule` annotations, each with its own expression, so two sets differ in SIZE
/// and in nothing else.
fn rule_annotations(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({ "addRule": { "expression": format!("rule_{index} = true") } }))
        .collect()
}

/// The rows rule 1 is asserted over: a case name, the set the build was STARTED with, and
/// the set the update submits.
fn replacement_rows() -> Vec<(&'static str, Vec<Value>, Vec<Value>)> {
    let assorted = assorted_annotations();
    vec![
        (
            "the empty set gains one annotation",
            Vec::new(),
            assorted[4..5].to_vec(),
        ),
        (
            "one annotation is replaced by a different one",
            assorted[5..6].to_vec(),
            assorted[2..3].to_vec(),
        ),
        (
            "a set of two is cleared by the empty list",
            assorted[4..6].to_vec(),
            Vec::new(),
        ),
        (
            "a set of two grows to the ten the list's maximum admits",
            rule_annotations(2),
            rule_annotations(10),
        ),
        (
            "a set of ten shrinks to two",
            rule_annotations(10),
            rule_annotations(2),
        ),
        (
            "one annotation is replaced by seven of other members",
            assorted[4..5].to_vec(),
            assorted[..7].to_vec(),
        ),
        (
            "a set is replaced by the same content",
            assorted[..2].to_vec(),
            assorted[..2].to_vec(),
        ),
        (
            "a set is replaced by itself in the other order",
            assorted[..2].to_vec(),
            vec![assorted[1].clone(), assorted[0].clone()],
        ),
    ]
}

#[tokio::test]
async fn an_update_replaces_the_whole_annotation_set() {
    let emu = emulator();
    for (index, (case, started_with, submitted)) in replacement_rows().into_iter().enumerate() {
        // One policy per row: a policy a workflow is still building admits no second start,
        // so each row's workflow is a workflow of its own policy.
        let policy_arn = policy(&emu, &format!("updated policy {index}")).await;
        let id = start(&emu, &policy_arn).await;
        let token = seed(&emu, &policy_arn, &id, &started_with).await;

        let before = wall_clock_seconds();
        let updated = update_annotations(&emu, &policy_arn, &id, &submitted, &token).await;
        let after = wall_clock_seconds();

        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must answer 200, got {} {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.text("policyArn"),
            policy_arn,
            "case {case:?}: the update must report the policy it was addressed with, got {:?}",
            updated.get("policyArn")
        );
        assert_eq!(
            updated.text("buildWorkflowId"),
            id,
            "case {case:?}: the update must report the workflow it was addressed with, got {:?}",
            updated.get("buildWorkflowId")
        );
        let written_hash = updated.text("annotationSetHash");
        assert!(
            is_policy_hash(&written_hash),
            "case {case:?}: annotationSetHash must be 128 digits of [0-9a-z], got \
             {written_hash:?}"
        );
        let written_at = updated.instant("updatedAt");
        assert!(
            written_at >= before - 1.0 && written_at <= after + 1.0,
            "case {case:?}: updatedAt must be the instant of the write, between {before} and \
             {after}, got {written_at}"
        );

        // The set the workflow carries afterwards is the list the request submitted, member
        // for member and in the order it sent them — never a merge with what was there.
        let read = get_annotations(&emu, &policy_arn, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read after the update must answer 200, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.get("annotations"),
            Value::Array(submitted.clone()),
            "case {case:?}: the read must report exactly the submitted set, got {:?}",
            read.get("annotations")
        );
        assert_eq!(
            read.text("annotationSetHash"),
            written_hash,
            "case {case:?}: the read must report the hash the update answered, got {:?}",
            read.get("annotationSetHash")
        );
        assert_eq!(
            read.instant("updatedAt"),
            written_at,
            "case {case:?}: the read must report the instant the update answered, got {:?}",
            read.get("updatedAt")
        );

        // The hash follows the CONTENT: a row that submitted the corrections the set it
        // replaced already held reports the hash that set was already reported with, and one
        // that submitted other corrections reports another hash.
        let unchanged_content = same_set(&submitted, &started_with);
        assert_eq!(
            written_hash == token,
            unchanged_content,
            "case {case:?}: the hash must change exactly when the set's content does, got \
             {written_hash:?} after {token:?}"
        );
    }
}

#[tokio::test]
async fn a_write_against_a_hash_the_set_does_not_hold_is_refused() {
    let emu = emulator();
    let assorted = assorted_annotations();

    // The policy whose set every row is held against, plus a second policy whose own set is
    // what one row's token is the hash of.
    let policy_arn = policy(&emu, "concurrent policy").await;
    let id = start(&emu, &policy_arn).await;
    let other_arn = policy(&emu, "other hashed policy").await;
    let other_id = start(&emu, &other_arn).await;
    seed(&emu, &other_arn, &other_id, &rule_annotations(3)).await;

    // The token that was current BEFORE a write, which that write makes stale.
    let stale = seed(&emu, &policy_arn, &id, &assorted[4..5]).await;
    let settled = assorted[..2].to_vec();
    let accepted = update_annotations(&emu, &policy_arn, &id, &settled, &stale).await;
    assert_eq!(
        accepted.status, 200,
        "the first update must answer 200, got {} {:?}",
        accepted.status, accepted.body
    );
    let settled_hash = accepted.text("annotationSetHash");
    let settled_at = accepted.instant("updatedAt");
    let other_hash = current_hash(&emu, &other_arn, &other_id).await;

    let rows: Vec<(&str, String)> = vec![
        ("the hash that was current before the first write", stale),
        ("the hash of another workflow's set", other_hash),
        ("a hash nothing ever minted", unminted_hash()),
    ];

    for (case, token) in rows {
        let refused =
            update_annotations(&emu, &policy_arn, &id, &rule_annotations(4), &token).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the update must answer 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ConflictException"),
            "case {case:?}: the update must be refused ConflictException, got {:?}",
            refused.error
        );
        assert_eq!(
            refused.text("message"),
            STALE_HASH_MESSAGE,
            "case {case:?}: the refusal must carry this service's wording, got {:?}",
            refused.get("message")
        );

        // A refused write persists NOTHING: the set, its hash and its instant are the ones
        // the accepted write left behind.
        let read = get_annotations(&emu, &policy_arn, &id).await;
        assert_eq!(
            read.get("annotations"),
            Value::Array(settled.clone()),
            "case {case:?}: the refused write must leave the stored set alone, got {:?}",
            read.get("annotations")
        );
        assert_eq!(
            read.text("annotationSetHash"),
            settled_hash,
            "case {case:?}: the refused write must leave the hash alone, got {:?}",
            read.get("annotationSetHash")
        );
        assert_eq!(
            read.instant("updatedAt"),
            settled_at,
            "case {case:?}: the refused write must leave the instant alone, got {:?}",
            read.get("updatedAt")
        );
    }

    // The token the accepted write answered is still the one that goes through, so the rows
    // above were refused for their token and not because the operation refuses everything.
    let accepted_again =
        update_annotations(&emu, &policy_arn, &id, &rule_annotations(4), &settled_hash).await;
    assert_eq!(
        accepted_again.status, 200,
        "the current token must still be accepted, got {} {:?}",
        accepted_again.status, accepted_again.body
    );
}

/// One row of [`the_stale_hash_refusal_is_one_fixed_sentence`]: the pair the refused write
/// addressed, the hash that pair's set is actually under, the stale token the write quoted
/// and the set it tried to put on the workflow.
struct StaleRow<'a> {
    case: &'a str,
    policy_arn: &'a str,
    build_workflow_id: &'a str,
    current: &'a str,
    token: String,
    submitted: Vec<Value>,
}

#[tokio::test]
async fn the_stale_hash_refusal_is_one_fixed_sentence() {
    let emu = emulator();
    let assorted = assorted_annotations();

    // The pair most rows are held against, plus a SECOND pair under its own policy carrying
    // its own set, so the sentence is read off two resources rather than one.
    let policy_arn = policy(&emu, "fixed sentence policy").await;
    let id = start(&emu, &policy_arn).await;
    let settled_hash = seed(&emu, &policy_arn, &id, &assorted[..2]).await;
    let other_arn = policy(&emu, "fixed sentence other policy").await;
    let other_id = start(&emu, &other_arn).await;
    let other_hash = seed(&emu, &other_arn, &other_id, &rule_annotations(5)).await;

    // A workflow no write has reached holds the EMPTY set, so the hash a read of it reports
    // is a real digest of a set other than either pair's.
    let fresh_arn = policy(&emu, "fixed sentence fresh policy").await;
    let fresh_id = start(&emu, &fresh_arn).await;
    let empty_set_hash = current_hash(&emu, &fresh_arn, &fresh_id).await;

    // Rows spanning the token's form (a digest of another set, a hash nothing minted, the
    // top of the member's range, the stored hash off by one digit), the size of the set the
    // refused write submitted (0, 1, 2, 3 and the modelled maximum of 10) and which pair the
    // write addressed.
    let rows = vec![
        StaleRow {
            case: "a hash nothing ever minted, clearing the set",
            policy_arn: &policy_arn,
            build_workflow_id: &id,
            current: &settled_hash,
            token: unminted_hash(),
            submitted: Vec::new(),
        },
        StaleRow {
            case: "the highest hash the member's pattern admits",
            policy_arn: &policy_arn,
            build_workflow_id: &id,
            current: &settled_hash,
            token: highest_admitted_hash(),
            submitted: rule_annotations(1),
        },
        StaleRow {
            case: "the stored hash with one digit changed",
            policy_arn: &policy_arn,
            build_workflow_id: &id,
            current: &settled_hash,
            token: hash_off_by_one_digit(&settled_hash),
            submitted: rule_annotations(10),
        },
        StaleRow {
            case: "the digest of the empty set another workflow still holds",
            policy_arn: &policy_arn,
            build_workflow_id: &id,
            current: &settled_hash,
            token: empty_set_hash.clone(),
            submitted: assorted[..3].to_vec(),
        },
        StaleRow {
            case: "another policy's workflow hash on this one",
            policy_arn: &policy_arn,
            build_workflow_id: &id,
            current: &settled_hash,
            token: other_hash.clone(),
            submitted: rule_annotations(4),
        },
        StaleRow {
            case: "this policy's workflow hash on another one",
            policy_arn: &other_arn,
            build_workflow_id: &other_id,
            current: &other_hash,
            token: settled_hash.clone(),
            submitted: rule_annotations(2),
        },
    ];

    for StaleRow {
        case,
        policy_arn: arn,
        build_workflow_id: workflow_id,
        current,
        token,
        submitted,
    } in rows
    {
        let refused = update_annotations(&emu, arn, workflow_id, &submitted, &token).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the stale-hash refusal must answer 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ConflictException"),
            "case {case:?}: the stale-hash refusal must be ConflictException, got {:?}",
            refused.error
        );
        let message = refused.text("message");
        assert_eq!(
            message, STALE_HASH_MESSAGE,
            "case {case:?}: the stale-hash refusal must carry this service's one sentence, got \
             {message:?}"
        );

        // The sentence is FIXED TEXT: nothing of the request or of the stored resource is
        // interpolated into it, so it reads the same whichever pair was addressed and
        // whichever admitted hash was quoted.
        for (what, value) in [
            ("the submitted hash", token.as_str()),
            ("the stored hash", current),
            ("the policy ARN", arn),
            ("the build workflow id", workflow_id),
        ] {
            assert!(
                !message.contains(value),
                "case {case:?}: the refusal must not interpolate {what} ({value:?}), got \
                 {message:?}"
            );
        }
    }

    // Each refused write persisted NOTHING: both pairs still hold the set, and report the
    // hash, their own accepted write left behind.
    for (case, arn, workflow_id, expected_hash, expected_set) in [
        (
            "the pair most rows addressed",
            &policy_arn,
            &id,
            &settled_hash,
            assorted[..2].to_vec(),
        ),
        (
            "the second pair",
            &other_arn,
            &other_id,
            &other_hash,
            rule_annotations(5),
        ),
    ] {
        let read = get_annotations(&emu, arn, workflow_id).await;
        assert_eq!(
            read.get("annotations"),
            Value::Array(expected_set),
            "case {case:?}: the refused writes must leave the stored set alone, got {:?}",
            read.get("annotations")
        );
        assert_eq!(
            read.text("annotationSetHash"),
            *expected_hash,
            "case {case:?}: the refused writes must leave the hash alone, got {:?}",
            read.get("annotationSetHash")
        );
    }

    // The current token still goes through, so every row above was refused for its token and
    // not because the operation refuses everything.
    let accepted = update_annotations(&emu, &policy_arn, &id, &rule_annotations(1), &settled_hash)
        .await;
    assert_eq!(
        accepted.status, 200,
        "the current token must still be accepted, got {} {:?}",
        accepted.status, accepted.body
    );
}

#[tokio::test]
async fn the_hash_an_update_answers_is_the_next_updates_token() {
    let assorted = assorted_annotations();
    // A walk of sets, each written against the hash the previous write answered.
    let walk: Vec<(&str, Vec<Value>)> = vec![
        ("one annotation", assorted[4..5].to_vec()),
        ("the empty set", Vec::new()),
        ("seven annotations", assorted[..7].to_vec()),
        ("ten annotations", rule_annotations(10)),
        ("the same ten annotations again", rule_annotations(10)),
    ];

    let emu = emulator();
    let policy_arn = policy(&emu, "chained policy").await;
    let id = start(&emu, &policy_arn).await;
    let mut token = seed(&emu, &policy_arn, &id, &rule_annotations(1)).await;

    for (case, annotations) in walk {
        let updated = update_annotations(&emu, &policy_arn, &id, &annotations, &token).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: an update against the hash the previous one answered must answer \
             200, got {} {:?}",
            updated.status, updated.body
        );
        let hash = updated.text("annotationSetHash");
        assert!(
            is_policy_hash(&hash),
            "case {case:?}: annotationSetHash must be 128 digits of [0-9a-z], got {hash:?}"
        );
        let read = get_annotations(&emu, &policy_arn, &id).await;
        assert_eq!(
            read.get("annotations"),
            Value::Array(annotations),
            "case {case:?}: the read must report the set this step wrote, got {:?}",
            read.get("annotations")
        );
        token = hash;
    }
}

#[tokio::test]
async fn an_update_is_addressed_by_its_policy_and_its_workflow() {
    let emu = emulator();
    let assorted = assorted_annotations();
    let policy_arn = policy(&emu, "addressed update policy").await;
    let id = start(&emu, &policy_arn).await;
    let other_arn = policy(&emu, "other update policy").await;
    let other_id = start(&emu, &other_arn).await;

    let token = seed(&emu, &policy_arn, &id, &assorted[4..5]).await;
    let other_token = seed(&emu, &other_arn, &other_id, &rule_annotations(2)).await;

    // Every row is a pair naming no stored annotation set, with the sentence the half that
    // is missing is reported in. Each carries the token the ADDRESSED policy's set is under,
    // so the refusal is for the resource and not for the hash.
    let rows: Vec<(&str, String, String, &str)> = vec![
        (
            "an ARN naming no policy of this account",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/zzzzzzzzzzzz"),
            id.clone(),
            POLICY_NOT_FOUND_MESSAGE,
        ),
        (
            "a version of a policy that has cut none",
            format!("{policy_arn}:1"),
            id.clone(),
            POLICY_NOT_FOUND_MESSAGE,
        ),
        (
            "an id nothing started",
            policy_arn.clone(),
            UNMINTED_WORKFLOW_ID.to_string(),
            WORKFLOW_NOT_FOUND_MESSAGE,
        ),
        (
            "one policy's workflow id under another policy",
            other_arn.clone(),
            id.clone(),
            WORKFLOW_NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, arn, workflow_id, expected) in rows {
        let refused =
            update_annotations(&emu, &arn, &workflow_id, &rule_annotations(1), &token).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: the update must answer 404, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: the update must be refused ResourceNotFoundException, got {:?}",
            refused.error
        );
        assert_eq!(
            refused.text("message"),
            expected,
            "case {case:?}: the refusal must carry this service's wording, got {:?}",
            refused.get("message")
        );
    }

    // A write to one pair is a write to THAT pair: the other policy's workflow still carries
    // the set its own write put on it, under the token it was already under.
    let written = update_annotations(&emu, &policy_arn, &id, &rule_annotations(3), &token).await;
    assert_eq!(
        written.status, 200,
        "the stored pair must still answer 200, got {} {:?}",
        written.status, written.body
    );
    let other_read = get_annotations(&emu, &other_arn, &other_id).await;
    assert_eq!(
        other_read.get("annotations"),
        Value::Array(rule_annotations(2)),
        "another policy's workflow must keep the set its own write put on it, got {:?}",
        other_read.get("annotations")
    );
    assert_eq!(
        other_read.text("annotationSetHash"),
        other_token,
        "another policy's workflow must keep the hash it was already under, got {:?}",
        other_read.get("annotationSetHash")
    );
}
