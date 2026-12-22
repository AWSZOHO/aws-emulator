// SPDX-License-Identifier: CC0-1.0

//! Which of `InvalidRepositoryNameException`'s two sentences a request earns for the
//! name it carried, over the wire — for the operations whose refusals are decided
//! BEFORE the request reaches a handler.
//!
//! The rule under test: `RepositoryName` is `@length 1..100, pattern ^[\w\.-]+$`
//! (`smithy_query(query="shape",shape="RepositoryName")`, quoted in each
//! `src/ops/<op>.rs` "## Input" header), and the one code the service refuses a name
//! with carries TWO texts — the leading sentence is the only thing that tells them
//! apart, and it is what lets a caller choose between truncating the name and
//! stripping characters from it:
//!
//! * a name every character of which the pattern admits, and which is longer than the
//!   modelled maximum, earns the sentence that names the LENGTH violation;
//! * a name outside the pattern earns the sentence that calls the name invalid;
//! * a name that is carried and holds no character at all earns the third sentence,
//!   the one that says the string was empty;
//! * a name AT the maximum is not refused for its length at all, which is what keeps
//!   the figure the sentences state honest.
//!
//! The rows span what the rule generalises over: the OPERATION (every one below takes
//! another `@required` member whose absence this service answers before dispatch, so
//! each reaches the request boundary by its own path — a blob id for the two blob
//! reads, a commit specifier for the merge reads and merge writes), how far past the
//! bound the name is, which of the character classes the message names it combines, and
//! the WAY a name leaves the pattern. The sibling suite
//! `repository_name_and_system_tag_message_text.rs` pins the same two classes across
//! the operations that take a name as their only addressing member, inside a pull
//! request target and inside a resource ARN.

use serde_json::{json, Value};

use crate::harness::{code_of, error_with_message};
use crate::repository_lifecycle::{base64, call, emulator, ok, string_at};

/// The HTTP status `InvalidRepositoryNameException` models (`errorKind: client`,
/// `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// `RepositoryName`'s modelled length bounds.
const NAME_MAX_LENGTH: usize = 100;

/// The two texts under test, written out here rather than read from the crate, so a
/// change to the crate's constants cannot change what this suite expects.
const REPOSITORY_NAME_TOO_LONG: &str =
    "The repository name exceeds the maximum number of allowed characters. Repository names can \
     be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and \
     100 characters in length. Names are case sensitive. For more information, see Limits in the \
     AWS CodeCommit User Guide.";
const INVALID_REPOSITORY_NAME: &str =
    "The repository name is not valid. Repository names can be any valid combination of letters, \
     numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are \
     case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.";
const EMPTY_REPOSITORY_NAME: &str =
    "A repository name is required, but the string is empty. Repository names can be any valid \
     combination of letters, numbers, periods, underscores, and dashes between 1 and 100 \
     characters in length. Names are case sensitive. For more information, see Limits in the AWS \
     CodeCommit User Guide.";

/// A well-formed git object name: 40 hexadecimal characters, so a row about the
/// repository name is not refused for the blob id it carried instead.
const WELL_FORMED_OBJECT_ID: &str = "0123456789abcdef0123456789abcdef01234567";

/// One of `MergeOptionTypeEnum`'s values
/// (`smithy_query(query="shape",shape="MergeOptionTypeEnum")`), for the operations
/// that require a merge option.
const MERGE_OPTION: &str = "THREE_WAY_MERGE";

/// A name of `length` characters taken only from the set the pattern admits, padded
/// with letters after a prefix that combines every class the message names — letters
/// in both cases, numbers, a period, an underscore and a dash.
///
/// `pub(crate)` so the sibling suite that drives the WRITE paths
/// (`write_path_repository_name_refusal_classes.rs`) builds its rows from this same
/// definition rather than a second spelling of it.
pub(crate) fn mixed_name_of(length: usize) -> String {
    let prefix = "Repo.Name_9-v2";
    let mut name = String::from(prefix);
    name.extend(std::iter::repeat_n('a', length.saturating_sub(prefix.chars().count())));
    name.truncate(length);
    name
}

/// A name of `length` 'a's: the plainest value the pattern admits at any length.
///
/// `pub(crate)` for the same reason as [`mixed_name_of`].
pub(crate) fn filler(length: usize) -> String {
    "a".repeat(length)
}

/// Every operation below takes a `repositoryName` and at least one other `@required`
/// member this service answers the ABSENCE of before dispatch, so each reaches the
/// request boundary by its own path; each body carries every member the model requires
/// (`smithy_query(query="operation",operation="GetBlob,GetBlobDifferences,GetMergeOptions,GetMergeConflicts,GetDifferences,GetMergeCommit,DescribeMergeConflicts,BatchDescribeMergeConflicts,CreateUnreferencedMergeCommit,MergeBranchesByThreeWay")`),
/// so the refusal under test is the one about the name.
fn requests_naming(name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "GetBlob",
            json!({ "repositoryName": name, "blobId": WELL_FORMED_OBJECT_ID }),
        ),
        (
            "GetBlobDifferences",
            json!({ "repositoryName": name, "afterBlobId": WELL_FORMED_OBJECT_ID }),
        ),
        (
            "GetMergeOptions",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
            }),
        ),
        (
            "GetMergeConflicts",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
                "mergeOption": MERGE_OPTION,
            }),
        ),
        (
            "GetMergeCommit",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
            }),
        ),
        (
            "GetDifferences",
            json!({ "repositoryName": name, "afterCommitSpecifier": "main" }),
        ),
        (
            "DescribeMergeConflicts",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
                "mergeOption": MERGE_OPTION,
                "filePath": "README.md",
            }),
        ),
        (
            "BatchDescribeMergeConflicts",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
                "mergeOption": MERGE_OPTION,
            }),
        ),
        (
            "CreateUnreferencedMergeCommit",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
                "mergeOption": MERGE_OPTION,
            }),
        ),
        (
            "MergeBranchesByThreeWay",
            json!({
                "repositoryName": name,
                "sourceCommitSpecifier": "feature",
                "destinationCommitSpecifier": "main",
            }),
        ),
    ]
}

/// Drive every operation with `name` and assert the code and the exact text, with
/// nothing of the request in it.
async fn assert_every_operation_says(label: &str, name: &str, expected: &str) {
    let router = emulator();
    for (operation, body) in requests_naming(name) {
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "InvalidRepositoryNameException",
            "case ({operation}, {label}): expected code InvalidRepositoryNameException, \
             got {code:?} saying {message:?}"
        );
        assert_eq!(
            message, expected,
            "case ({operation}, {label}): expected message {expected:?}, got {message:?}"
        );
        // The rejected value is the caller's; the text is the service's, so no part of
        // the request appears in it. (A name carrying no character is in every string,
        // so there is nothing to look for there.)
        assert!(
            name.is_empty() || !message.contains(name),
            "case ({operation}, {label}): the message must carry no value from the request, \
             got {message:?}"
        );
    }
}

/// A name every character of which the pattern admits, and which is longer than the
/// modelled maximum, earns the sentence that names the LENGTH violation — on every
/// operation whose other refusals are decided before dispatch.
///
/// The rows differ in how far past the bound the name is and in which of the character
/// classes the message names it combines, because neither changes the class of refusal.
#[tokio::test]
async fn a_name_past_the_modelled_maximum_states_the_length_rule() {
    let rows: Vec<(&str, String)> = vec![
        (
            "one character past the maximum",
            filler(NAME_MAX_LENGTH + 1),
        ),
        (
            "one character past the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH + 1),
        ),
        ("far past the maximum", filler(NAME_MAX_LENGTH * 3)),
        (
            "far past the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH * 7),
        ),
    ];

    for (label, name) in rows {
        assert_every_operation_says(label, &name, REPOSITORY_NAME_TOO_LONG).await;
    }
}

/// A name whose characters the pattern does not admit keeps the other sentence — the
/// one that calls the name invalid — so the two classes stay apart and a caller can
/// tell stripping characters from truncating.
///
/// The rows differ in the character that puts the name outside the pattern and in where
/// in the name it sits, none of which changes the class of refusal.
#[tokio::test]
async fn a_name_outside_the_character_set_keeps_the_character_set_sentence() {
    let rows: Vec<(&str, String)> = vec![
        ("a name holding a space", "not a name".to_string()),
        ("a name holding a slash", "team/repo".to_string()),
        ("a name holding a colon", "team:repo".to_string()),
        ("a name ending in an asterisk", "repo*".to_string()),
        ("a name opening with a quote", "\"repo".to_string()),
    ];

    for (label, name) in rows {
        assert_every_operation_says(label, &name, INVALID_REPOSITORY_NAME).await;
    }
}

/// A name the request DID carry and that holds no character is the member's other
/// length bound (`@length min 1`), and earns the third sentence — the one saying the
/// string was empty — rather than either sentence above, on the same operations.
#[tokio::test]
async fn a_name_that_holds_no_character_says_the_string_was_empty() {
    assert_every_operation_says("a name carried as the empty string", "", EMPTY_REPOSITORY_NAME)
        .await;
}

/// The figure the sentences state is the one the service applies: a name AT the
/// modelled maximum is not refused for its length on any of these operations — the
/// repository it names is created, written to and read back through `GetBlob` — and no
/// request that carries it earns the name refusal at all.
#[tokio::test]
async fn a_name_at_the_modelled_maximum_is_not_refused_for_its_length() {
    let router = emulator();

    for (label, name) in [
        ("the maximum, in one repeated character", filler(NAME_MAX_LENGTH)),
        (
            "the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH),
        ),
    ] {
        assert_eq!(
            name.chars().count(),
            NAME_MAX_LENGTH,
            "case {label:?}: the fixture must build a name of exactly {NAME_MAX_LENGTH} \
             characters, got {}",
            name.chars().count()
        );
        ok(
            &router,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        let written = ok(
            &router,
            "PutFile",
            &json!({
                "repositoryName": name,
                "branchName": "main",
                "filePath": "README.md",
                "fileContent": base64(b"# at the bound\n"),
            }),
        )
        .await;
        let blob_id = string_at(&written, "/blobId");
        let read = ok(
            &router,
            "GetBlob",
            &json!({ "repositoryName": name, "blobId": blob_id }),
        )
        .await;
        assert_eq!(
            read.get("content").and_then(Value::as_str),
            Some(base64(b"# at the bound\n").as_str()),
            "case {label:?}: a name at the modelled maximum must be served, got {read}"
        );

        // And no operation refuses such a name for the name: each either serves the
        // request or refuses it for something else it asked for (commits and blobs the
        // repository does not hold).
        for (operation, body) in requests_naming(&name) {
            let (status, answered) = call(&router, operation, &body).await;
            if status == CLIENT_ERROR_STATUS {
                assert_ne!(
                    code_of(&answered),
                    "InvalidRepositoryNameException",
                    "case ({operation}, {label}): a name at the modelled maximum must not be \
                     refused as a name, got {answered}"
                );
            }
        }
    }
}
