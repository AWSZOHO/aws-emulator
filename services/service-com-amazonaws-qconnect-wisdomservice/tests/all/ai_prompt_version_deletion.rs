// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DeleteAIPromptVersion` and what a read of a released version
//! answers afterwards.
//!
//! Every assertion goes over the wire, through the same [`Emulator`] harness the rest of
//! this crate's suites drive the production router with: only the HTTP status, the
//! `x-amzn-errortype` header and the JSON body are inspected, so a response that is not
//! computed from persisted state cannot pass.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one recorded request:
//! a label that addresses a REVISION of a versioned resource resolves only while the store
//! still holds that revision — so once the version a qualifier names has been released, the
//! read of it is the modelled not-found rather than a success carrying the snapshot, while
//! every revision the store still holds (the working copy, and the versions no delete
//! touched) keeps reading exactly as before.
//!
//! The rows differ along what the rule generalises over: how many versions the prompt had
//! published, which of them is released (the first, a middle one, the last, all of them),
//! in which order, and whether the label the delete addressed the prompt by carried a
//! qualifier at all.
//!
//! Beside the round trip it pins the refusals: an assistant this account does not hold, a
//! prompt that assistant does not hold, a version number nothing ever published, and a
//! second delete of a version a first delete already released — none of which may change
//! what the store holds.

use serde_json::{json, Value};

use super::ai_guardrail::{assistant_id, QUALIFIER_LATEST, VISIBILITY_PUBLISHED};
use super::ai_prompt::{create_prompt, get_prompt, required, API_FORMATS, PROMPT_TYPES};
use super::ai_prompt_versions::{list_versions, publish};
use super::resource_tags::{label, Emulator, Reply, ABSENT_UUID};

/// The modelled error shapes this surface refuses with, as the wire reports them
/// (`smithy_query(query="operation",operation="DeleteAIPromptVersion")`:
/// `ResourceNotFoundException` is `@httpError(404)`).
const CODE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The status a delete that released a version answers with
/// (`smithy_query(query="operation",operation="DeleteAIPromptVersion")`: HTTP 204, no
/// output members).
const DELETED_STATUS: u16 = 204;

/// The sentences this endpoint refuses this surface with. Written out here rather than
/// imported from the implementation, so the assertions pin the answer a client sees.
const MESSAGE_ASSISTANT_NOT_FOUND: &str = "Assistant does not exist.";
const MESSAGE_AI_PROMPT_NOT_FOUND: &str = "AI Prompt does not exist.";
const MESSAGE_AI_PROMPT_VERSION_NOT_FOUND: &str = "AI Prompt version does not exist.";

/// A version number no prompt of these tests ever publishes.
const VERSION_NEVER_PUBLISHED: i64 = 97;

/// `DeleteAIPromptVersion` on one version of one prompt, as the model's URI binds it
/// (`DELETE /assistants/{assistantId}/aiprompts/{aiPromptId}/versions/{versionNumber}`).
async fn delete_version(
    emulator: &Emulator,
    assistant: &str,
    prompt: &str,
    version_number: i64,
) -> Reply {
    emulator
        .send(
            "DELETE",
            &format!(
                "/assistants/{}/aiprompts/{}/versions/{version_number}",
                label(assistant),
                label(prompt)
            ),
            None,
        )
        .await
}

/// A prompt of `assistant` that has published `versions` versions, answering with its id.
async fn prompt_with_versions(
    emulator: &Emulator,
    assistant: &str,
    case: &str,
    name: &str,
    versions: i64,
) -> String {
    let reply = create_prompt(
        emulator,
        assistant,
        required(name, PROMPT_TYPES[0], API_FORMATS[0], VISIBILITY_PUBLISHED),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the prompt these rows version must be created, got HTTP {} with body {}",
        reply.status, reply.body
    );
    let prompt = reply.string("/aiPrompt/aiPromptId");
    for expected in 1..=versions {
        let published = publish(emulator, assistant, &prompt, json!({})).await;
        assert_eq!(
            published.status, 200,
            "case {case:?}: version {expected} must be published, got HTTP {} with body {}",
            published.status, published.body
        );
        assert_eq!(
            published.field("/versionNumber").and_then(Value::as_i64),
            Some(expected),
            "case {case:?}: expected versionNumber {expected}, body {}",
            published.body
        );
    }
    prompt
}

/// A refusal: the status this class carries, the modelled error shape and the sentence this
/// endpoint words that class with.
fn assert_refused(case: &str, reply: &Reply, status: u16, code: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        reply.status, reply.body
    );
    assert!(
        reply.error_type.contains(code),
        "case {case:?}: expected the modelled {code}, got x-amzn-errortype {:?} with body {}",
        reply.error_type,
        reply.body
    );
    assert_eq!(
        reply.string("/message"),
        message,
        "case {case:?}: expected the sentence this endpoint words that refusal with, body {}",
        reply.body
    );
}

/// The `versionNumber`s one listing reports, in the order it reported them.
fn listed_numbers(case: &str, reply: &Reply) -> Vec<i64> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the listing must be served, got HTTP {} with body {}",
        reply.status, reply.body
    );
    reply
        .field("/aiPromptVersionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must report aiPromptVersionSummaries, body {}",
                reply.body
            )
        })
        .iter()
        .filter_map(|summary| summary.get("versionNumber").and_then(Value::as_i64))
        .collect()
}

/// A read of one revision of a prompt: the label, and what the read answered.
async fn read_revision(emulator: &Emulator, assistant: &str, prompt: &str, qualifier: &str) -> Reply {
    get_prompt(emulator, assistant, &format!("{prompt}:{qualifier}")).await
}

#[tokio::test]
async fn a_released_version_is_no_longer_a_revision_any_read_resolves() {
    let emulator = Emulator::new();
    let assistant = assistant_id(&emulator, "ai prompt version delete").await;

    // The rows differ in how many versions the prompt published and which of them the
    // delete releases: the only one, the first of several, one in the middle, and the last.
    let rows: [(&str, i64, &[i64]); 4] = [
        ("the only version", 1, &[1]),
        ("the first of three", 3, &[1]),
        ("one in the middle of three", 3, &[2]),
        ("the last of three, then the first", 3, &[3, 1]),
    ];

    for (index, (case, published, released)) in rows.into_iter().enumerate() {
        let prompt = prompt_with_versions(
            &emulator,
            &assistant,
            case,
            &format!("delete-row-{index}"),
            published,
        )
        .await;

        // Every published version reads before the delete, so the row proves the read
        // CHANGED rather than that it never worked.
        for version in 1..=published {
            let read = read_revision(&emulator, &assistant, &prompt, &version.to_string()).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: version {version} must read before any delete, got HTTP {} with \
                 body {}",
                read.status, read.body
            );
        }

        for version in released {
            let deleted = delete_version(&emulator, &assistant, &prompt, *version).await;
            assert_eq!(
                deleted.status, DELETED_STATUS,
                "case {case:?}: releasing version {version} must answer HTTP {DELETED_STATUS}, got \
                 HTTP {} with body {}",
                deleted.status, deleted.body
            );

            // The read of the label that addressed it is the modelled not-found, with the
            // sentence this endpoint words a missing AI prompt with.
            let read = read_revision(&emulator, &assistant, &prompt, &version.to_string()).await;
            assert_refused(
                &format!("{case}: read of released version {version}"),
                &read,
                NOT_FOUND_STATUS,
                CODE_NOT_FOUND,
                MESSAGE_AI_PROMPT_NOT_FOUND,
            );

            // A second delete of the same version released nothing, so it is refused as
            // the missing VERSION rather than answering 204 for work nothing did.
            let again = delete_version(&emulator, &assistant, &prompt, *version).await;
            assert_refused(
                &format!("{case}: second delete of version {version}"),
                &again,
                NOT_FOUND_STATUS,
                CODE_NOT_FOUND,
                MESSAGE_AI_PROMPT_VERSION_NOT_FOUND,
            );
        }

        // Every version no delete touched still reads, and so does the working copy: a
        // release reaches ONE revision.
        let remaining: Vec<i64> = (1..=published)
            .filter(|version| !released.contains(version))
            .collect();
        for version in &remaining {
            let read = read_revision(&emulator, &assistant, &prompt, &version.to_string()).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: version {version} was not released, so it must still read, got \
                 HTTP {} with body {}",
                read.status, read.body
            );
            assert_eq!(
                read.field("/versionNumber").and_then(Value::as_i64),
                Some(*version),
                "case {case:?}: the read of version {version} must report it, body {}",
                read.body
            );
        }
        for working_copy in ["", QUALIFIER_LATEST] {
            let label = if working_copy.is_empty() {
                prompt.clone()
            } else {
                format!("{prompt}:{working_copy}")
            };
            let read = get_prompt(&emulator, &assistant, &label).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the working copy is no version, so {label:?} must still read, got \
                 HTTP {} with body {}",
                read.status, read.body
            );
        }

        // The listing reports exactly the versions still held, in ascending order.
        let listed = list_versions(&emulator, &assistant, &prompt, "").await;
        assert_eq!(
            listed_numbers(case, &listed),
            remaining,
            "case {case:?}: the listing must report the versions still held, body {}",
            listed.body
        );

        // A later publish follows the highest number ever handed out, so a released number
        // never names a second snapshot.
        let next = publish(&emulator, &assistant, &prompt, json!({})).await;
        assert_eq!(
            next.field("/versionNumber").and_then(Value::as_i64),
            Some(published + 1),
            "case {case:?}: the next publish must follow the highest number ever published, body {}",
            next.body
        );
    }
}

#[tokio::test]
async fn a_delete_that_names_no_version_this_account_holds_is_refused() {
    let emulator = Emulator::new();
    let assistant = assistant_id(&emulator, "ai prompt version delete refusals").await;
    let other_assistant = assistant_id(&emulator, "ai prompt version delete elsewhere").await;
    let prompt = prompt_with_versions(&emulator, &assistant, "refusals", "delete-refusals", 1).await;

    // An assistant this account does not hold: not found whatever version the route names.
    let reply = delete_version(&emulator, ABSENT_UUID, &prompt, 1).await;
    assert_refused(
        "an assistant this account does not hold",
        &reply,
        NOT_FOUND_STATUS,
        CODE_NOT_FOUND,
        MESSAGE_ASSISTANT_NOT_FOUND,
    );

    // A prompt that assistant does not hold, and a prompt of ANOTHER assistant.
    for (case, assistant_label, prompt_label) in [
        ("a prompt this assistant does not hold", &assistant, &ABSENT_UUID.to_string()),
        ("a prompt of another assistant", &other_assistant, &prompt),
    ] {
        let reply = delete_version(&emulator, assistant_label, prompt_label, 1).await;
        assert_refused(
            case,
            &reply,
            NOT_FOUND_STATUS,
            CODE_NOT_FOUND,
            MESSAGE_AI_PROMPT_NOT_FOUND,
        );
    }

    // A version number nothing ever published.
    let reply = delete_version(&emulator, &assistant, &prompt, VERSION_NEVER_PUBLISHED).await;
    assert_refused(
        "a version number nothing published",
        &reply,
        NOT_FOUND_STATUS,
        CODE_NOT_FOUND,
        MESSAGE_AI_PROMPT_VERSION_NOT_FOUND,
    );

    // None of those refusals released anything: the version the prompt holds still reads.
    let read = read_revision(&emulator, &assistant, &prompt, "1").await;
    assert_eq!(
        read.status, 200,
        "case \"refused deletes change nothing\": version 1 must still read, got HTTP {} with \
         body {}",
        read.status, read.body
    );

    // The label the delete addresses the prompt by may carry a version qualifier: the
    // version released is the one `versionNumber` names.
    let qualified = delete_version(&emulator, &assistant, &format!("{prompt}:1"), 1).await;
    assert_eq!(
        qualified.status, DELETED_STATUS,
        "case \"a qualified label\": the delete must answer HTTP {DELETED_STATUS}, got HTTP {} \
         with body {}",
        qualified.status, qualified.body
    );
    let read = read_revision(&emulator, &assistant, &prompt, "1").await;
    assert_refused(
        "a qualified label released the version versionNumber named",
        &read,
        NOT_FOUND_STATUS,
        CODE_NOT_FOUND,
        MESSAGE_AI_PROMPT_NOT_FOUND,
    );
}
