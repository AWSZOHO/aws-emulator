// SPDX-License-Identifier: CC0-1.0

//! What `GetCommit` SAYS when the full commit object id a read named is not one the
//! named repository holds, over the wire.
//!
//! The rule under test: a single-commit read that names a well-formed git object id
//! (`commitId` is typed `ObjectId`, unconstrained in the model —
//! `smithy_query(query="operation",operation="GetCommit")`) the named repository
//! holds no commit for is refused as `CommitIdDoesNotExistException` (`errorKind:
//! client`, `httpError: 400`) whose message is the fixed text `Could not retrieve `
//! followed by the `commitId` the request supplied, and nothing else — in particular
//! no repository name, so a caller learns no repository from the refusal.
//!
//! The tables vary what the rule generalises over rather than one recorded request:
//! the form of the absent object id (all zeroes, all f's, lower and upper case hex,
//! an id whose prefix is a held commit's, an id a DIFFERENT repository holds), the
//! shape of the repository the read is addressed to (empty, one commit, several
//! commits) and the repository's name (short, dotted, the modeled 100-character
//! maximum of `RepositoryName`, one whose name is a substring of nothing in the
//! message).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator, is_object_id, ok, string_at};

/// The HTTP status the error asserted here models (`errorKind: client`,
/// `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The modeled error code for a commit id the repository holds no commit for.
const COMMIT_ID_DOES_NOT_EXIST: &str = "CommitIdDoesNotExistException";

/// `CommitIdDoesNotExistException`'s whole text: the fixed words `Could not retrieve `
/// and then the id the request named. Spelled out here rather than read from the
/// crate, so a change to the crate's own template cannot change what this suite
/// expects.
fn could_not_retrieve(commit_id: &str) -> String {
    format!("Could not retrieve {commit_id}")
}

/// A repository holding `writes` commits on `branch`, answering the id of each commit
/// written, oldest first. The first write of an empty repository is what creates the
/// branch, so no write here carries a `parentCommitId`.
///
/// The content of every write names the repository, so no two repositories here hold
/// the same commit: a commit id is the object name of the commit, so two
/// byte-identical commits in two repositories ARE one id.
async fn seeded(
    router: &MultiServiceRouter,
    repository: &str,
    branch: &str,
    writes: usize,
) -> Vec<String> {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let mut written: Vec<String> = Vec::new();
    for index in 0..writes {
        let mut body = json!({
            "repositoryName": repository,
            "branchName": branch,
            "filePath": format!("file-{index}.txt"),
            "fileContent": base64(format!("line {index} of {repository}\n").as_bytes()),
            "commitMessage": format!("write {index} of {repository}"),
        });
        // Every write after the one that created the branch names the tip it is
        // built on, as a write to an existing branch must.
        if let Some(tip) = written.last() {
            body["parentCommitId"] = json!(tip);
        }
        let put = ok(router, "PutFile", &body).await;
        written.push(string_at(&put, "/commitId"));
    }
    written
}

/// Every refusal carries the fixed text and the request's own id, whatever the id
/// looks like and whatever the repository holds.
#[tokio::test]
async fn an_unheld_commit_id_is_refused_naming_only_that_id() {
    let router = emulator();
    // Three repositories differing in what they hold and how they are named: an
    // empty one, one with a single commit, and one with three commits under a name
    // of the modeled maximum length (`RepositoryName`'s `length` 1..100).
    let empty = "no-commits";
    let one = "one.commit";
    let many = format!("{}{}", "m".repeat(90), "-many-cc");
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": empty }),
    )
    .await;
    let single = seeded(&router, one, "main", 1).await;
    let history = seeded(&router, &many, "trunk", 3).await;
    assert_eq!(
        many.len(),
        98,
        "the long repository name must stay inside the modeled 100-character maximum, got {}",
        many.len()
    );

    // An id that shares the first 38 characters of a commit the repository DOES hold
    // but names a different object: the lookup is of the whole name, so this is as
    // absent as any other id.
    let near_miss = format!(
        "{}{}",
        &history[0][..38],
        if history[0].ends_with("00") { "11" } else { "00" }
    );
    // An id only ANOTHER repository holds: well-formed, and absent from the
    // repository the read is addressed to.
    let elsewhere = single[0].clone();

    // Rows: (case, repository read, the absent commit id).
    let cases: Vec<(String, &str, String)> = vec![
        ("all zeroes".to_string(), empty, "0".repeat(40)),
        ("all f's".to_string(), one, "f".repeat(40)),
        (
            "lower-case hexadecimal across the alphabet".to_string(),
            one,
            "0123456789abcdef0123456789abcdef01234567".to_string(),
        ),
        (
            "upper-case hexadecimal".to_string(),
            &many,
            "FEDCBA9876543210FEDCBA9876543210FEDCBA98".to_string(),
        ),
        (
            "mixed-case hexadecimal".to_string(),
            &many,
            "AbCdEf0123456789aBcDeF0123456789AbCdEf01".to_string(),
        ),
        (
            "an id sharing a held commit's prefix".to_string(),
            &many,
            near_miss.clone(),
        ),
        (
            "an id another repository holds".to_string(),
            &many,
            elsewhere.clone(),
        ),
        (
            "an id a repository that holds nothing is read for".to_string(),
            empty,
            elsewhere.clone(),
        ),
    ];

    for (case, repository, commit_id) in cases {
        assert!(
            is_object_id(&commit_id),
            "case {case:?}: the row's id must be a full object name, got {commit_id:?}"
        );
        let (code, message) = error_with_message(
            &router,
            "GetCommit",
            &json!({ "repositoryName": repository, "commitId": commit_id }),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, COMMIT_ID_DOES_NOT_EXIST,
            "case {case:?}: expected {COMMIT_ID_DOES_NOT_EXIST}, got {code:?}"
        );
        assert_eq!(
            message,
            could_not_retrieve(&commit_id),
            "case {case:?}: expected {:?}, got {message:?}",
            could_not_retrieve(&commit_id)
        );
        assert!(
            !message.contains(repository),
            "case {case:?}: the refusal must name no repository, got {message:?}"
        );
    }

    // The reads changed nothing: every commit written is still readable.
    for (repository, ids) in [(one, &single), (many.as_str(), &history)] {
        for id in ids {
            let read = ok(
                &router,
                "GetCommit",
                &json!({ "repositoryName": repository, "commitId": id }),
            )
            .await;
            assert_eq!(
                string_at(&read, "/commit/commitId"),
                *id,
                "repository {repository:?}: commit {id:?} must still read back"
            );
        }
    }
}

/// The message is built from the request's commit id ALONE: the same absent id read
/// for two differently named repositories gives the very same text, and neither
/// name appears in it.
#[tokio::test]
async fn the_refusal_text_depends_on_the_commit_id_alone() {
    let router = emulator();
    let first = "left-repo";
    let second = "right.repo-2";
    seeded(&router, first, "main", 1).await;
    seeded(&router, second, "release-1.0", 2).await;

    for commit_id in [
        "a".repeat(40),
        "0".repeat(40),
        "9f8e7d6c5b4a39281706f5e4d3c2b1a099887766".to_string(),
    ] {
        let mut messages = Vec::new();
        for repository in [first, second] {
            let (code, message) = error_with_message(
                &router,
                "GetCommit",
                &json!({ "repositoryName": repository, "commitId": commit_id }),
                CLIENT_ERROR_STATUS,
            )
            .await;
            assert_eq!(
                code, COMMIT_ID_DOES_NOT_EXIST,
                "repository {repository:?}, id {commit_id:?}: expected \
                 {COMMIT_ID_DOES_NOT_EXIST}, got {code:?}"
            );
            messages.push(message);
        }
        assert_eq!(
            messages[0], messages[1],
            "id {commit_id:?}: the refusal must not vary with the repository, got {messages:?}"
        );
        assert_eq!(
            messages[0],
            could_not_retrieve(&commit_id),
            "id {commit_id:?}: expected {:?}, got {:?}",
            could_not_retrieve(&commit_id),
            messages[0]
        );
    }
}
