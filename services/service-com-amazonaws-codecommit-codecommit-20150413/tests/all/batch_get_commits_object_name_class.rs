// SPDX-License-Identifier: CC0-1.0

//! Which CLASS `BatchGetCommits` reports a listed commit id in, over the wire.
//!
//! The rule under test: being 40 hexadecimal characters is not by itself what makes
//! a value a git object id — git reserves the all-zero name for the ABSENCE of an
//! object, so no repository can hold a commit under it and no caller can have read
//! it off one. A served batch therefore reports an id that CANNOT name a git object
//! (a shortened id, a name of the wrong width, a name outside the hexadecimal
//! alphabet, a reference name, the all-zero name) as the not-a-valid-Git-object-ID
//! class — `errorCode` `InvalidCommitIdException` with the batch's own per-entry
//! sentence for that cause — and reserves the not-found class
//! (`CommitIdDoesNotExistException`) for ids that COULD name an object and that the
//! named repository simply holds no commit for. The whole call stays successful
//! (HTTP 200) either way, and nothing here is a write.
//!
//! The tables span what the rule generalises over rather than one recorded request:
//! how a value fails to name an object (width, alphabet, the reserved name), ids
//! that differ from the reserved name in one character at either end, the position
//! of such an id in the list, a repeated one, and the held ids it is listed beside.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{base64, emulator, ok, string_at};

/// The name git reserves for "no object": 40 zeroes, which is what tooling passes
/// for an unset reference or an empty diff base.
const NULL_OBJECT_ID: &str = "0000000000000000000000000000000000000000";

/// The per-entry code for an id that cannot name a git object.
const INVALID_COMMIT_ID: &str = "InvalidCommitIdException";

/// The per-entry code for an id that could name one and that this repository holds
/// no commit for.
const COMMIT_ID_DOES_NOT_EXIST: &str = "CommitIdDoesNotExistException";

/// The served batch's per-entry `errorMessage` for an id that cannot name a git
/// object: the operation completed, the cause, the id the entry asked for, and the
/// remediation. Spelled out here rather than read from the crate, so a change to the
/// crate's own template cannot change what this suite expects.
fn invalid_commit_id_entry(commit_id: &str) -> String {
    format!(
        "The operation completed, but an error occurred. A specified commit ID is not a valid \
         Git object ID. The specified ID was: {commit_id}. Make sure that your request includes \
         only valid commit IDs, and then try again."
    )
}

/// The served batch's per-entry `errorMessage` for an id the repository holds no
/// commit for, spelled out for the same reason.
fn commit_id_does_not_exist_entry(commit_id: &str) -> String {
    format!(
        "The operation completed, but an error occurred. The specified commit ID does not \
         exist, and so no information could be returned about it. The specified ID was: \
         {commit_id}. Review the ID and make sure that it exists, and then try again."
    )
}

/// Write one commit through `PutFile`, on top of `parent` when there is one, and
/// answer its commit id.
async fn commit(
    router: &MultiServiceRouter,
    repository: &str,
    branch: &str,
    path: &str,
    content: &[u8],
    parent: Option<&str>,
) -> String {
    let mut body = json!({
        "repositoryName": repository,
        "branchName": branch,
        "filePath": path,
        "fileContent": base64(content),
        "commitMessage": format!("write {path} of {repository}"),
    });
    if let Some(parent) = parent {
        body["parentCommitId"] = json!(parent);
    }
    string_at(&ok(router, "PutFile", &body).await, "/commitId")
}

/// The list at `member`, with a member the answer did not carry read as empty.
fn list_at(payload: &Value, member: &str) -> Vec<Value> {
    payload
        .get(member)
        .map(|value| {
            value
                .as_array()
                .unwrap_or_else(|| panic!("expected {member} to be a list in {payload}"))
                .clone()
        })
        .unwrap_or_default()
}

/// The `(commitId, errorCode, errorMessage)` of every entry of `errors`, in the
/// order the answer listed them.
fn reported_errors(payload: &Value) -> Vec<(String, String, String)> {
    list_at(payload, "errors")
        .iter()
        .map(|entry| {
            (
                string_at(entry, "/commitId"),
                string_at(entry, "/errorCode"),
                string_at(entry, "/errorMessage"),
            )
        })
        .collect()
}

/// Every way a listed id can fail, each read for its own entry: the class is decided
/// by whether the id could name an object at all, not by its hexadecimal shape.
#[tokio::test]
async fn an_id_that_cannot_name_an_object_is_the_invalid_class() {
    let router = emulator();
    let repository = "batch.object-name-class";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let tip = commit(&router, repository, "main", "README.md", b"# demo\n", None).await;

    // Rows: (case, the listed id, the class it belongs to). The invalid rows differ
    // in HOW the value fails to name an object — too narrow, too wide, outside the
    // hexadecimal alphabet, a reference name, and the reserved all-zero name — and
    // the not-found rows are ids that COULD name an object, including the two that
    // differ from the reserved name in a single character.
    let rows: Vec<(&str, String, &str)> = vec![
        ("the reserved all-zero name", NULL_OBJECT_ID.to_string(), INVALID_COMMIT_ID),
        ("the reserved name one character short", "0".repeat(39), INVALID_COMMIT_ID),
        ("the reserved name one character too wide", "0".repeat(41), INVALID_COMMIT_ID),
        ("a shortened SHA id of a held commit", tip[..7].to_string(), INVALID_COMMIT_ID),
        ("a name outside the hexadecimal alphabet", "z".repeat(40), INVALID_COMMIT_ID),
        ("a reference name where an object id belongs", "main".to_string(), INVALID_COMMIT_ID),
        ("no character at all", String::new(), INVALID_COMMIT_ID),
        (
            "zeroes but for the last character",
            format!("{}1", "0".repeat(39)),
            COMMIT_ID_DOES_NOT_EXIST,
        ),
        (
            "zeroes but for the first character",
            format!("1{}", "0".repeat(39)),
            COMMIT_ID_DOES_NOT_EXIST,
        ),
        (
            "an absent name of mixed digits",
            "0123456789abcdef0123456789abcdef01234567".to_string(),
            COMMIT_ID_DOES_NOT_EXIST,
        ),
        (
            "an absent name in upper case",
            "FEDCBA9876543210FEDCBA9876543210FEDCBA98".to_string(),
            COMMIT_ID_DOES_NOT_EXIST,
        ),
    ];

    for (case, commit_id, expected_code) in &rows {
        assert_ne!(
            commit_id, &tip,
            "case {case:?}: the row must not name the commit the repository holds"
        );
        let payload = ok(
            &router,
            "BatchGetCommits",
            &json!({ "repositoryName": repository, "commitIds": [commit_id] }),
        )
        .await;
        assert!(
            list_at(&payload, "commits").is_empty(),
            "case {case:?}: expected no commit to be reported, got {payload}"
        );
        let expected_message = if *expected_code == INVALID_COMMIT_ID {
            invalid_commit_id_entry(commit_id)
        } else {
            commit_id_does_not_exist_entry(commit_id)
        };
        assert_eq!(
            reported_errors(&payload),
            vec![(
                commit_id.clone(),
                (*expected_code).to_string(),
                expected_message.clone()
            )],
            "case {case:?}: expected one {expected_code} entry carrying {expected_message:?}, \
             got {payload}"
        );
    }

    // Nothing any of those reads did changed what the repository holds.
    let held = ok(
        &router,
        "GetCommit",
        &json!({ "repositoryName": repository, "commitId": tip }),
    )
    .await;
    assert_eq!(
        string_at(&held, "/commit/commitId"),
        tip,
        "the held commit must still read back, got {held}"
    );
}

/// A batch that lists the reserved name beside ids the repository DOES hold serves
/// the held ones and reports the reserved one, wherever in the list it sits and
/// however often it is listed.
#[tokio::test]
async fn a_batch_serves_held_ids_beside_the_reserved_name() {
    let router = emulator();
    let repository = "batch.object-name-mixed";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let first = commit(&router, repository, "main", "README.md", b"# demo\n", None).await;
    let second = commit(
        &router,
        repository,
        "main",
        "second.txt",
        b"second\n",
        Some(&first),
    )
    .await;

    // What the single-commit read answers for each held id, which is what the batch
    // must report for it.
    let mut expected_commits: Vec<(String, Value)> = Vec::new();
    for id in [&first, &second] {
        let read = ok(
            &router,
            "GetCommit",
            &json!({ "repositoryName": repository, "commitId": id }),
        )
        .await;
        let commit = read
            .get("commit")
            .unwrap_or_else(|| panic!("expected a commit in {read}"))
            .clone();
        expected_commits.push((id.clone(), commit));
    }

    // Rows: (case, the ids listed, the held ids expected in request order, how many
    // entries `errors` must carry for the reserved name).
    let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
        (
            "the reserved name last",
            vec![first.clone(), NULL_OBJECT_ID.to_string()],
            vec![first.clone()],
        ),
        (
            "the reserved name first",
            vec![NULL_OBJECT_ID.to_string(), second.clone()],
            vec![second.clone()],
        ),
        (
            "the reserved name between two held ids",
            vec![second.clone(), NULL_OBJECT_ID.to_string(), first.clone()],
            vec![second.clone(), first.clone()],
        ),
        (
            "the reserved name listed twice",
            vec![
                NULL_OBJECT_ID.to_string(),
                first.clone(),
                NULL_OBJECT_ID.to_string(),
            ],
            vec![first.clone()],
        ),
        (
            "the reserved name alone",
            vec![NULL_OBJECT_ID.to_string()],
            Vec::new(),
        ),
    ];

    for (case, requested, held) in &rows {
        let input = json!({ "repositoryName": repository, "commitIds": requested });
        let payload = ok(&router, "BatchGetCommits", &input).await;

        let reported: Vec<String> = list_at(&payload, "commits")
            .iter()
            .map(|entry| string_at(entry, "/commitId"))
            .collect();
        assert_eq!(
            &reported, held,
            "case {case:?}: expected the held ids {held:?} in request order, got {payload}"
        );
        for entry in list_at(&payload, "commits") {
            let id = string_at(&entry, "/commitId");
            let expected = expected_commits
                .iter()
                .find(|(held_id, _)| held_id == &id)
                .map(|(_, commit)| commit.clone())
                .unwrap_or_else(|| panic!("case {case:?}: {id} is not a held commit"));
            assert_eq!(
                entry, expected,
                "case {case:?}: the batch commit of {id} must equal GetCommit's, got {entry:?}"
            );
        }

        // A repeated id names one commit, so the reserved name is reported once
        // however often it was listed.
        assert_eq!(
            reported_errors(&payload),
            vec![(
                NULL_OBJECT_ID.to_string(),
                INVALID_COMMIT_ID.to_string(),
                invalid_commit_id_entry(NULL_OBJECT_ID)
            )],
            "case {case:?}: expected one {INVALID_COMMIT_ID} entry for the reserved name, got \
             {payload}"
        );

        // The read changed nothing a later caller sees.
        let again = ok(&router, "BatchGetCommits", &input).await;
        assert_eq!(
            again, payload,
            "case {case:?}: a repeated batch read must answer the same payload"
        );
    }

    // The history is where the writes left it: the branch still points at the second
    // commit, and both commits still read back unchanged.
    let branch = ok(
        &router,
        "GetBranch",
        &json!({ "repositoryName": repository, "branchName": "main" }),
    )
    .await;
    assert_eq!(
        string_at(&branch, "/branch/commitId"),
        second,
        "the batch reads must not move the branch tip, got {branch}"
    );
    for (id, before) in &expected_commits {
        let read = ok(
            &router,
            "GetCommit",
            &json!({ "repositoryName": repository, "commitId": id }),
        )
        .await;
        assert_eq!(
            read.get("commit"),
            Some(before),
            "the batch reads must not change the stored commit {id}"
        );
    }
}
