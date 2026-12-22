// SPDX-License-Identifier: CC0-1.0

//! Which of `InvalidRepositoryNameException`'s sentences a MUTATING request earns for
//! the `repositoryName` it carried, over the wire.
//!
//! The rule under test: `RepositoryName` is `@length 1..100, pattern ^[\w\.-]+$`
//! (`smithy_query(query="operation",operation="CreateBranch")` reports both on the
//! member, and every operation below models `InvalidRepositoryNameException` with
//! `errorKind client`, `httpError 400`), and the one code the service refuses a name
//! with carries THREE texts whose leading sentence is the only thing telling them
//! apart — it is what lets a caller choose between truncating the name and stripping
//! characters from it:
//!
//! * a name every character of which the pattern admits, and which is longer than the
//!   modelled maximum, earns the sentence that names the LENGTH violation;
//! * a name outside the pattern earns the sentence that calls the name invalid;
//! * a name that is carried and holds no character at all earns the sentence that says
//!   the string was empty;
//! * a name AT the maximum is not refused for its length on any write path, which is
//!   what keeps the figure the sentences state honest: a repository so named is
//!   created, branched, committed to, commented on, associated with an approval rule
//!   template and finally deleted.
//!
//! The sibling suites pin the same classes for the operations that only READ a name
//! (`repository_name_length_refusal_classes.rs`) and for the ones that take it as
//! their only addressing member, inside a pull request target or inside a resource ARN
//! (`repository_name_and_system_tag_message_text.rs`). This suite is the WRITE face:
//! every operation here changes stored state when it is served, and each reaches the
//! name refusal by its own path — alongside a branch name and a commit id, a file path
//! and a parent commit, an approval rule template name, or a comment's content and the
//! commit it is filed against.
//!
//! The rows span what the rule generalises over: the operation, how far past the bound
//! the name is, which of the character classes the message names it combines, and the
//! way a name leaves the pattern.

use serde_json::{json, Value};

use crate::approval_rule_templates::document;
use crate::harness::{code_of, error_with_message};
use crate::repository_lifecycle::{base64, call, emulator, ok, string_at};
// The two name fixtures are the ones the read-path suite builds its rows from, so both
// faces of the service are driven with the same names rather than two spellings of them.
use crate::repository_name_length_refusal_classes::{filler, mixed_name_of};
use crate::wire::fresh_client_request_token;

/// The HTTP status `InvalidRepositoryNameException` models (`errorKind: client`,
/// `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// `RepositoryName`'s modelled maximum length.
const NAME_MAX_LENGTH: usize = 100;

/// The three texts under test, written out here rather than read from the crate, so a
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
/// repository name is not refused for the commit id it carried instead.
const WELL_FORMED_OBJECT_ID: &str = "0123456789abcdef0123456789abcdef01234567";

/// The approval rule template the two association operations name.
const TEMPLATE_NAME: &str = "release-approvals";

/// The branch a write addresses, and the one it creates.
const DEFAULT_BRANCH: &str = "main";
const CREATED_BRANCH: &str = "release";

/// The file the write paths add and remove.
const FILE_PATH: &str = "README.md";

/// A comment's content, which `PostCommentForComparedCommit` requires.
const COMMENT: &str = "a comment on the compared commit";

/// The seven MUTATING operations that address a repository by a `repositoryName`
/// member, each carrying every other member the model requires
/// (`smithy_query(query="operation",operation="CreateBranch,DeleteBranch,DeleteFile,DeleteRepository,AssociateApprovalRuleTemplateWithRepository,DisassociateApprovalRuleTemplateFromRepository,PostCommentForComparedCommit")`),
/// so the refusal under test is the one about the name.
fn write_requests_naming(name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "CreateBranch",
            json!({
                "repositoryName": name,
                "branchName": CREATED_BRANCH,
                "commitId": WELL_FORMED_OBJECT_ID,
            }),
        ),
        (
            "DeleteBranch",
            json!({ "repositoryName": name, "branchName": CREATED_BRANCH }),
        ),
        (
            "DeleteFile",
            json!({
                "repositoryName": name,
                "branchName": DEFAULT_BRANCH,
                "filePath": FILE_PATH,
                "parentCommitId": WELL_FORMED_OBJECT_ID,
            }),
        ),
        ("DeleteRepository", json!({ "repositoryName": name })),
        (
            "AssociateApprovalRuleTemplateWithRepository",
            json!({
                "approvalRuleTemplateName": TEMPLATE_NAME,
                "repositoryName": name,
            }),
        ),
        (
            "DisassociateApprovalRuleTemplateFromRepository",
            json!({
                "approvalRuleTemplateName": TEMPLATE_NAME,
                "repositoryName": name,
            }),
        ),
        (
            "PostCommentForComparedCommit",
            json!({
                "repositoryName": name,
                "afterCommitId": WELL_FORMED_OBJECT_ID,
                "content": COMMENT,
                "clientRequestToken": fresh_client_request_token(),
            }),
        ),
    ]
}

/// Drive every write with `name` and assert the code and the exact text, with nothing
/// of the request in it.
async fn assert_every_write_says(label: &str, name: &str, expected: &str) {
    let router = emulator();
    for (operation, body) in write_requests_naming(name) {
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
/// operation that writes through a `repositoryName`.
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
        assert_every_write_says(label, &name, REPOSITORY_NAME_TOO_LONG).await;
    }
}

/// A name whose characters the pattern does not admit keeps the other sentence — the
/// one that calls the name invalid — so the two classes stay apart on the write paths
/// too, and a caller can tell stripping characters from truncating.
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
        (
            "a name at the maximum but for one character the pattern refuses",
            format!("{}!", filler(NAME_MAX_LENGTH - 1)),
        ),
    ];

    for (label, name) in rows {
        assert_every_write_says(label, &name, INVALID_REPOSITORY_NAME).await;
    }
}

/// A name the request DID carry and that holds no character is the member's other
/// length bound (`@length min 1`), and earns the third sentence — the one saying the
/// string was empty — rather than either sentence above, on the same operations.
#[tokio::test]
async fn a_name_that_holds_no_character_says_the_string_was_empty() {
    assert_every_write_says("a name carried as the empty string", "", EMPTY_REPOSITORY_NAME).await;
}

/// The figure the sentences state is the one the service applies: a name AT the
/// modelled maximum is not refused for its length by any write — the repository it
/// names is created, written to, branched, commented on, associated with an approval
/// rule template, has its file deleted and is finally deleted itself, each step read
/// back through the service's own reader.
#[tokio::test]
async fn a_name_at_the_modelled_maximum_is_served_by_every_write() {
    for (label, name) in [
        (
            "the maximum, in one repeated character",
            filler(NAME_MAX_LENGTH),
        ),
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
        let router = emulator();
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
                "branchName": DEFAULT_BRANCH,
                "filePath": FILE_PATH,
                "fileContent": base64(b"# at the bound\n"),
            }),
        )
        .await;
        let head = string_at(&written, "/commitId");

        // CreateBranch, read back through GetBranch.
        ok(
            &router,
            "CreateBranch",
            &json!({
                "repositoryName": name,
                "branchName": CREATED_BRANCH,
                "commitId": head,
            }),
        )
        .await;
        let branch = ok(
            &router,
            "GetBranch",
            &json!({ "repositoryName": name, "branchName": CREATED_BRANCH }),
        )
        .await;
        assert_eq!(
            string_at(&branch, "/branch/commitId"),
            head,
            "case {label:?}: the created branch must point at the commit it was created \
             from, got {branch}"
        );

        // DeleteBranch, which reports the reference it removed.
        let deleted = ok(
            &router,
            "DeleteBranch",
            &json!({ "repositoryName": name, "branchName": CREATED_BRANCH }),
        )
        .await;
        assert_eq!(
            string_at(&deleted, "/deletedBranch/branchName"),
            CREATED_BRANCH,
            "case {label:?}: the delete must report the branch it removed, got {deleted}"
        );

        // PostCommentForComparedCommit, read back through the comparison it was filed
        // under.
        let posted = ok(
            &router,
            "PostCommentForComparedCommit",
            &json!({
                "repositoryName": name,
                "afterCommitId": head,
                "content": COMMENT,
                "clientRequestToken": fresh_client_request_token(),
            }),
        )
        .await;
        assert_eq!(
            string_at(&posted, "/repositoryName"),
            name,
            "case {label:?}: the posted comment must name the repository it was filed \
             under, got {posted}"
        );
        let comments = ok(
            &router,
            "GetCommentsForComparedCommit",
            &json!({ "repositoryName": name, "afterCommitId": head }),
        )
        .await;
        assert!(
            comments.to_string().contains(COMMENT),
            "case {label:?}: the comment must be read back from the comparison, got {comments}"
        );

        // The two association writes, read back through the repository's listing.
        ok(
            &router,
            "CreateApprovalRuleTemplate",
            &json!({
                "approvalRuleTemplateName": TEMPLATE_NAME,
                "approvalRuleTemplateContent": document(2),
            }),
        )
        .await;
        ok(
            &router,
            "AssociateApprovalRuleTemplateWithRepository",
            &json!({ "approvalRuleTemplateName": TEMPLATE_NAME, "repositoryName": name }),
        )
        .await;
        let associated = ok(
            &router,
            "ListAssociatedApprovalRuleTemplatesForRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        assert_eq!(
            associated
                .get("approvalRuleTemplateNames")
                .and_then(Value::as_array)
                .map(|names| names.iter().filter_map(Value::as_str).collect::<Vec<_>>()),
            Some(vec![TEMPLATE_NAME]),
            "case {label:?}: the association must be stored against the repository, \
             got {associated}"
        );
        ok(
            &router,
            "DisassociateApprovalRuleTemplateFromRepository",
            &json!({ "approvalRuleTemplateName": TEMPLATE_NAME, "repositoryName": name }),
        )
        .await;
        let released = ok(
            &router,
            "ListAssociatedApprovalRuleTemplatesForRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        assert_eq!(
            released
                .get("approvalRuleTemplateNames")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default(),
            0,
            "case {label:?}: the release must leave the repository with no association, \
             got {released}"
        );

        // DeleteFile, which reports the path it removed from the branch's tree.
        let removed = ok(
            &router,
            "DeleteFile",
            &json!({
                "repositoryName": name,
                "branchName": DEFAULT_BRANCH,
                "filePath": FILE_PATH,
                "parentCommitId": head,
            }),
        )
        .await;
        assert_eq!(
            string_at(&removed, "/filePath"),
            FILE_PATH,
            "case {label:?}: the deletion must report the path it removed, got {removed}"
        );

        // And DeleteRepository, after which the repository is gone.
        let dropped = ok(
            &router,
            "DeleteRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        assert!(
            dropped
                .get("repositoryId")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty()),
            "case {label:?}: the delete must report the repository it removed, got {dropped}"
        );
        let (status, gone) = call(
            &router,
            "GetRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {label:?}: a deleted repository must no longer be served, got {gone}"
        );
        assert_eq!(
            code_of(&gone),
            "RepositoryDoesNotExistException",
            "case {label:?}: a deleted repository must be gone, got {gone}"
        );
    }
}

/// And a name at the maximum earns no name refusal from any of the seven writes even
/// when nothing is stored for it: each is refused for what it could not find instead,
/// never for the name it was asked to write through.
#[tokio::test]
async fn a_name_at_the_modelled_maximum_is_never_refused_as_a_name() {
    for (label, name) in [
        (
            "the maximum, in one repeated character",
            filler(NAME_MAX_LENGTH),
        ),
        (
            "the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH),
        ),
    ] {
        let router = emulator();
        for (operation, body) in write_requests_naming(&name) {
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
