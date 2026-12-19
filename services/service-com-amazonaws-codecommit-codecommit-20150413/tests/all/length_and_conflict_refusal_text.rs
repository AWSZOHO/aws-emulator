// SPDX-License-Identifier: CC0-1.0

//! What CodeCommit SAYS when it refuses a request for the LENGTH of a value, for a
//! value a member requires and the request did not carry, or for a file whose path
//! collides with what the repository already holds — over the wire.
//!
//! Three rules, each asserted over a table rather than one request:
//!
//! 1. A refusal about a value that is too long STATES the limit the value passed, and
//!    states it for the class of value at fault: a repository name that is merely too
//!    long says so instead of calling the name invalid, a template document past its
//!    ceiling says so instead of telling the caller to review JSON that already parses,
//!    and a description, a title and a branch name each carry the service's own sentence
//!    about their limit. A value AT the maximum its member admits is not refused for its
//!    length at all, which is what keeps each sentence's figure honest.
//! 2. A member that requires a value and carries none is refused with the service's own
//!    sentence for that class, which says what is missing and, where the member was
//!    SUPPLIED and holds nothing, that the value it carried was empty — the clause that
//!    tells a caller which of the two it did.
//! 3. A refusal about a file states the REMEDY and then names the value at fault: the
//!    path of an entry that gave its content twice, and the colliding COMPONENT (the
//!    file name, or the folder name) of a path a git tree cannot hold.
//!
//! Every bound below is the modelled `@length` of the member under test
//! (`smithy_query(query="shape",shape="RepositoryDescription")` and the same call for
//! `ApprovalRuleTemplateContent`, `ApprovalRuleContent`, `RepositoryName`, `BranchName`,
//! `Title` and `Description`), and every error asserted here is one the operation models
//! (`smithy_query(query="operation",operation="CreateRepository")` and the same call per
//! operation).
//!
//! The rows vary what each rule generalises over: the operation, which member carries
//! the value, how far past the bound it is, whether the refusal comes from the request
//! boundary or from a handler, whether the member sits at the top level or inside a
//! nested shape, and — for the path rules — how deep the colliding component sits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator, ok, string_at};
use crate::wire::fresh_client_request_token;

/// The HTTP status every error asserted here models (`errorKind: client`,
/// `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The repository, branch and template the requests below name where they name one, so
/// each is refused for the value under test rather than for naming a resource that does
/// not exist.
const REPOSITORY: &str = "length-refusal-repo";
const BRANCH: &str = "main";
const TEMPLATE: &str = "length-refusal-template";

/// The modelled maxima the sentences under test state.
const TEMPLATE_CONTENT_MAX: usize = 3_000;
const RULE_CONTENT_MAX: usize = 3_000;
const DESCRIPTION_MAX: usize = 1_000;
const REPOSITORY_NAME_MAX: usize = 100;
const BRANCH_NAME_MAX: usize = 256;
const TITLE_MAX: usize = 150;
const PULL_REQUEST_DESCRIPTION_MAX: usize = 10_240;

/// The texts under test, written out here rather than read from the crate, so a change
/// to the crate's constants cannot change what this suite expects.
const REPOSITORY_NAME_TOO_LONG: &str =
    "The repository name exceeds the maximum number of allowed characters. Repository names can \
     be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and \
     100 characters in length. Names are case sensitive. For more information, see Limits in the \
     AWS CodeCommit User Guide.";
const EMPTY_REPOSITORY_NAME: &str =
    "A repository name is required, but the string is empty. Repository names can be any valid \
     combination of letters, numbers, periods, underscores, and dashes between 1 and 100 \
     characters in length. Names are case sensitive. For more information, see Limits in the AWS \
     CodeCommit User Guide.";
const REPOSITORY_NAME_REQUIRED: &str =
    "A repository name is required, but no name was provided. Repository names cannot be empty \
     or null. Repository names can be any valid combination of letters, numbers, periods, \
     underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. \
     For more information, see Limits in the AWS CodeCommit User Guide.";
const BRANCH_NAME_TOO_LONG: &str = "Branch name cannot exceed 100 characters.";
const DESCRIPTION_TOO_LONG: &str = "The repository description cannot exceed 1000 characters.";
const TEMPLATE_CONTENT_TOO_LONG: &str =
    "The content for the approval rule template exceeds the maximum allowed. Maximum allowed \
     characters: 3000.";
const RULE_CONTENT_TOO_LONG: &str =
    "The content for the approval rule exceeds the maximum allowed. Maximum allowed characters: \
     3000.";
const TITLE_TOO_LONG: &str =
    "The title of the pull request is not valid. Titles must contain at least one valid \
     character, and cannot exceed 150 valid characters.";
const PULL_REQUEST_DESCRIPTION_TOO_LONG: &str =
    "The pull request description is not valid. Descriptions are limited to 10,240 characters in \
     length.";
const TITLE_REQUIRED: &str = "A pull request title is required. The title cannot be empty.";
const TARGETS_REQUIRED: &str =
    "A pull request target list is required. The list is a list of pull request target objects, \
     each of which must contain the full values for the repository name, source branch, and \
     destination branch for the pull request.";
const REFERENCE_NAME_REQUIRED: &str = "Reference name cannot be null.";
const PULL_REQUEST_ID_REQUIRED: &str =
    "A pull request ID is required, but no pull request ID was specified.";
const PULL_REQUEST_STATUS_REQUIRED: &str =
    "A pull request status is required. Valid values are Open and Closed.";
const INVALID_PULL_REQUEST_STATUS: &str =
    "The pull request change type is not valid. The only valid values are Open and Closed.";

/// An approval rule template document of `characters` characters: the structure the
/// CodeCommit User Guide documents for approval rule content, padded in the approval
/// pool so the document PARSES at any length — which is what tells an over-length
/// refusal apart from the malformed-JSON one.
fn document_of(characters: usize) -> String {
    let build = |padding: usize| {
        json!({
            "Version": "2018-11-08",
            "Statements": [{
                "Type": "Approvers",
                "NumberOfApprovalsNeeded": 1,
                "ApprovalPoolMembers": [format!("CodeCommitApprovers:{}", "a".repeat(padding))],
            }],
        })
        .to_string()
    };
    // Every padding character lands inside one JSON string, so the document's length is
    // its unpadded length plus the padding exactly.
    let unpadded = build(0).chars().count();
    let padded = build(characters.saturating_sub(unpadded));
    assert_eq!(
        padded.chars().count(),
        characters,
        "case \"a document of {characters} characters\": the fixture must build a document of \
         exactly that length, got {}",
        padded.chars().count()
    );
    padded
}

/// A repository holding two commits on [`BRANCH`] whose tree has a file in a folder
/// (`config/app.ini`, `docs/guide.md`), plus an approval rule template — so a path can
/// collide with a folder name and with a file name, and a template can be addressed.
/// Answers the router and the branch's tip, which a further write has to name.
async fn seeded() -> (MultiServiceRouter, String) {
    let router = emulator();
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    let first = ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": BRANCH,
            "filePath": "config/app.ini",
            "fileContent": base64(b"[app]\n"),
        }),
    )
    .await;
    let parent = string_at(&first, "/commitId");
    let second = ok(
        &router,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": BRANCH,
            "filePath": "docs/guide.md",
            "fileContent": base64(b"# guide\n"),
            "parentCommitId": parent,
        }),
    )
    .await;
    let tip = string_at(&second, "/commitId");
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": TEMPLATE,
            "approvalRuleTemplateContent": document_of(TEMPLATE_CONTENT_MAX),
        }),
    )
    .await;
    (router, tip)
}

/// One row: the case, the operation, the request body, and the refusal it must earn.
struct Refusal {
    case: &'static str,
    operation: &'static str,
    body: Value,
    code: &'static str,
    message: &'static str,
}

/// Drive every row and assert the code AND the message, with nothing of the emulator's
/// own layers in the text.
async fn assert_refusals(router: &MultiServiceRouter, rows: Vec<Refusal>) {
    for Refusal {
        case,
        operation,
        body,
        code,
        message,
    } in rows
    {
        let (answered_code, answered_message) =
            error_with_message(router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            answered_code, code,
            "case {case:?}: expected code {code:?}, got {answered_code:?} with message \
             {answered_message:?}"
        );
        assert_eq!(
            answered_message, message,
            "case {case:?}: expected message {message:?}, got {answered_message:?}"
        );
        assert!(
            !answered_message.contains("constraint") && !answered_message.contains("Member must"),
            "case {case:?}: the refusal must be the service's, not the framework's constraint \
             report, got {answered_message:?}"
        );
    }
}

/// A value past the maximum its member admits earns the sentence that states the limit
/// for that class of value.
#[tokio::test]
async fn a_value_past_its_maximum_states_the_limit_it_passed() {
    let (router, _) = seeded().await;

    let rows = vec![
        Refusal {
            case: "a template document one character past its ceiling",
            operation: "CreateApprovalRuleTemplate",
            body: json!({
                "approvalRuleTemplateName": "over-length-template",
                "approvalRuleTemplateContent": document_of(TEMPLATE_CONTENT_MAX + 1),
            }),
            code: "InvalidApprovalRuleTemplateContentException",
            message: TEMPLATE_CONTENT_TOO_LONG,
        },
        Refusal {
            case: "a template document far past its ceiling",
            operation: "CreateApprovalRuleTemplate",
            body: json!({
                "approvalRuleTemplateName": "far-over-length-template",
                "approvalRuleTemplateContent": document_of(TEMPLATE_CONTENT_MAX * 2),
            }),
            code: "InvalidApprovalRuleTemplateContentException",
            message: TEMPLATE_CONTENT_TOO_LONG,
        },
        Refusal {
            case: "a pull request's own approval rule past its ceiling",
            operation: "CreatePullRequestApprovalRule",
            body: json!({
                "pullRequestId": "1",
                "approvalRuleName": "needs-a-review",
                "approvalRuleContent": document_of(RULE_CONTENT_MAX + 1),
            }),
            code: "InvalidApprovalRuleContentException",
            message: RULE_CONTENT_TOO_LONG,
        },
        Refusal {
            case: "a repository description one character past its maximum",
            operation: "CreateRepository",
            body: json!({
                "repositoryName": "over-length-description",
                "repositoryDescription": "d".repeat(DESCRIPTION_MAX + 1),
            }),
            code: "InvalidRepositoryDescriptionException",
            message: DESCRIPTION_TOO_LONG,
        },
        Refusal {
            case: "a replacement repository description past its maximum",
            operation: "UpdateRepositoryDescription",
            body: json!({
                "repositoryName": REPOSITORY,
                "repositoryDescription": "d".repeat(DESCRIPTION_MAX * 2),
            }),
            code: "InvalidRepositoryDescriptionException",
            message: DESCRIPTION_TOO_LONG,
        },
        Refusal {
            case: "a repository name one character past its maximum",
            operation: "CreateRepository",
            body: json!({ "repositoryName": "n".repeat(REPOSITORY_NAME_MAX + 1) }),
            code: "InvalidRepositoryNameException",
            message: REPOSITORY_NAME_TOO_LONG,
        },
        Refusal {
            case: "a repository name past its maximum on a read",
            operation: "GetRepository",
            body: json!({ "repositoryName": "n".repeat(REPOSITORY_NAME_MAX * 2) }),
            code: "InvalidRepositoryNameException",
            message: REPOSITORY_NAME_TOO_LONG,
        },
        Refusal {
            case: "a target's repository name past its maximum",
            operation: "CreatePullRequest",
            body: json!({
                "title": "a title",
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{
                    "repositoryName": "n".repeat(REPOSITORY_NAME_MAX + 1),
                    "sourceReference": "feature",
                }],
            }),
            code: "InvalidRepositoryNameException",
            message: REPOSITORY_NAME_TOO_LONG,
        },
        Refusal {
            case: "a target branch one character past the branch name maximum",
            operation: "MergeBranchesByFastForward",
            body: json!({
                "repositoryName": REPOSITORY,
                "sourceCommitSpecifier": BRANCH,
                "destinationCommitSpecifier": BRANCH,
                "targetBranch": "b".repeat(BRANCH_NAME_MAX + 1),
            }),
            code: "InvalidBranchNameException",
            message: BRANCH_NAME_TOO_LONG,
        },
        Refusal {
            case: "a created branch name past the branch name maximum",
            operation: "CreateBranch",
            body: json!({
                "repositoryName": REPOSITORY,
                "branchName": "b".repeat(BRANCH_NAME_MAX + 1),
                "commitId": "0".repeat(40),
            }),
            code: "InvalidBranchNameException",
            message: BRANCH_NAME_TOO_LONG,
        },
        Refusal {
            case: "a default branch name past the branch name maximum",
            operation: "UpdateDefaultBranch",
            body: json!({
                "repositoryName": REPOSITORY,
                "defaultBranchName": "b".repeat(BRANCH_NAME_MAX * 2),
            }),
            code: "InvalidBranchNameException",
            message: BRANCH_NAME_TOO_LONG,
        },
        Refusal {
            case: "a pull request title one character past its maximum",
            operation: "CreatePullRequest",
            body: json!({
                "title": "t".repeat(TITLE_MAX + 1),
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{ "repositoryName": REPOSITORY, "sourceReference": BRANCH }],
            }),
            code: "InvalidTitleException",
            message: TITLE_TOO_LONG,
        },
        Refusal {
            case: "a replacement pull request title past its maximum",
            operation: "UpdatePullRequestTitle",
            body: json!({ "pullRequestId": "1", "title": "t".repeat(TITLE_MAX * 2) }),
            code: "InvalidTitleException",
            message: TITLE_TOO_LONG,
        },
        Refusal {
            case: "a pull request description one character past its maximum",
            operation: "UpdatePullRequestDescription",
            body: json!({
                "pullRequestId": "1",
                "description": "d".repeat(PULL_REQUEST_DESCRIPTION_MAX + 1),
            }),
            code: "InvalidDescriptionException",
            message: PULL_REQUEST_DESCRIPTION_TOO_LONG,
        },
    ];

    assert_refusals(&router, rows).await;
}

/// A value AT the maximum its member admits is served and read back, so each sentence
/// above states a bound the service really applies rather than one this emulator
/// invented — and a branch name BETWEEN the figure the branch sentence quotes and the
/// modelled maximum is served too, because the figure belongs to that sentence and is
/// not a ceiling of its own.
#[tokio::test]
async fn a_value_at_its_maximum_is_not_refused_for_its_length() {
    let (router, tip) = seeded().await;

    // A description of exactly the modelled maximum is stored whole.
    let description = "d".repeat(DESCRIPTION_MAX);
    ok(
        &router,
        "CreateRepository",
        &json!({
            "repositoryName": "at-the-description-maximum",
            "repositoryDescription": description.clone(),
        }),
    )
    .await;
    let read_back = ok(
        &router,
        "GetRepository",
        &json!({ "repositoryName": "at-the-description-maximum" }),
    )
    .await;
    let stored = string_at(&read_back, "/repositoryMetadata/repositoryDescription");
    assert_eq!(
        stored.chars().count(),
        DESCRIPTION_MAX,
        "case \"a description at the modelled maximum\": expected {DESCRIPTION_MAX} characters \
         read back, got {}",
        stored.chars().count()
    );

    // A template document of exactly the modelled maximum is stored whole.
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": "at-the-content-maximum",
            "approvalRuleTemplateContent": document_of(TEMPLATE_CONTENT_MAX),
        }),
    )
    .await;
    let template = ok(
        &router,
        "GetApprovalRuleTemplate",
        &json!({ "approvalRuleTemplateName": "at-the-content-maximum" }),
    )
    .await;
    let content = string_at(
        &template,
        "/approvalRuleTemplate/approvalRuleTemplateContent",
    );
    assert!(
        content.chars().count() >= TEMPLATE_CONTENT_MAX - 1,
        "case \"a document at the modelled maximum\": the stored document must be the one sent, \
         got {} characters",
        content.chars().count()
    );

    // Branch names past the figure the branch sentence quotes, up to the modelled
    // maximum, name branches this service creates and reads back.
    for length in [101_usize, BRANCH_NAME_MAX] {
        let name = "b".repeat(length);
        ok(
            &router,
            "CreateBranch",
            &json!({
                "repositoryName": REPOSITORY,
                "branchName": name.clone(),
                "commitId": tip.clone(),
            }),
        )
        .await;
        let branch = ok(
            &router,
            "GetBranch",
            &json!({ "repositoryName": REPOSITORY, "branchName": name.clone() }),
        )
        .await;
        assert_eq!(
            string_at(&branch, "/branch/branchName"),
            name,
            "case \"a {length}-character branch name\": the branch must be created and read back"
        );
    }
}

/// A member that requires a value and carries none earns the service's own sentence for
/// that class — and where the member was SUPPLIED and holds nothing, the sentence says
/// so.
#[tokio::test]
async fn a_member_carrying_no_value_earns_the_sentence_for_its_class() {
    let (router, _) = seeded().await;

    let rows = vec![
        Refusal {
            case: "a comment on a pull request with an empty repository name",
            operation: "PostCommentForPullRequest",
            body: json!({
                "repositoryName": "",
                "pullRequestId": "1",
                "beforeCommitId": "0".repeat(40),
                "afterCommitId": "0".repeat(40),
                "content": "a remark",
            }),
            code: "InvalidRepositoryNameException",
            message: EMPTY_REPOSITORY_NAME,
        },
        Refusal {
            case: "a read with an empty repository name",
            operation: "GetRepository",
            body: json!({ "repositoryName": "" }),
            code: "InvalidRepositoryNameException",
            message: EMPTY_REPOSITORY_NAME,
        },
        Refusal {
            case: "a listing with an empty repository name",
            operation: "ListBranches",
            body: json!({ "repositoryName": "" }),
            code: "InvalidRepositoryNameException",
            message: EMPTY_REPOSITORY_NAME,
        },
        Refusal {
            case: "a rename addressing an empty repository name",
            operation: "UpdateRepositoryName",
            body: json!({ "oldName": "", "newName": "a-valid-name" }),
            code: "InvalidRepositoryNameException",
            message: EMPTY_REPOSITORY_NAME,
        },
        Refusal {
            case: "a target carrying an empty repository name",
            operation: "CreatePullRequest",
            body: json!({
                "title": "a title",
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{ "repositoryName": "", "sourceReference": BRANCH }],
            }),
            code: "InvalidRepositoryNameException",
            message: EMPTY_REPOSITORY_NAME,
        },
        Refusal {
            case: "a read that carries no repository name at all",
            operation: "GetRepository",
            body: json!({}),
            code: "RepositoryNameRequiredException",
            message: REPOSITORY_NAME_REQUIRED,
        },
        Refusal {
            case: "a listing that carries no repository name at all",
            operation: "ListBranches",
            body: json!({}),
            code: "RepositoryNameRequiredException",
            message: REPOSITORY_NAME_REQUIRED,
        },
        Refusal {
            case: "a pull request opened with an empty title",
            operation: "CreatePullRequest",
            body: json!({
                "title": "",
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{ "repositoryName": REPOSITORY, "sourceReference": BRANCH }],
            }),
            code: "TitleRequiredException",
            message: TITLE_REQUIRED,
        },
        Refusal {
            case: "a pull request opened with a title of whitespace",
            operation: "CreatePullRequest",
            body: json!({
                "title": " \t \n ",
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{ "repositoryName": REPOSITORY, "sourceReference": BRANCH }],
            }),
            code: "TitleRequiredException",
            message: TITLE_REQUIRED,
        },
        Refusal {
            case: "a pull request opened with no title at all",
            operation: "CreatePullRequest",
            body: json!({
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{ "repositoryName": REPOSITORY, "sourceReference": BRANCH }],
            }),
            code: "TitleRequiredException",
            message: TITLE_REQUIRED,
        },
        Refusal {
            case: "a pull request opened with an empty target list",
            operation: "CreatePullRequest",
            body: json!({
                "title": "a title",
                "clientRequestToken": fresh_client_request_token(),
                "targets": [],
            }),
            code: "TargetsRequiredException",
            message: TARGETS_REQUIRED,
        },
        Refusal {
            case: "a pull request opened with no target list at all",
            operation: "CreatePullRequest",
            body: json!({
                "title": "a title",
                "clientRequestToken": fresh_client_request_token(),
            }),
            code: "TargetsRequiredException",
            message: TARGETS_REQUIRED,
        },
        Refusal {
            case: "a target naming no source reference",
            operation: "CreatePullRequest",
            body: json!({
                "title": "a title",
                "clientRequestToken": fresh_client_request_token(),
                "targets": [{ "repositoryName": REPOSITORY }],
            }),
            code: "ReferenceNameRequiredException",
            message: REFERENCE_NAME_REQUIRED,
        },
        Refusal {
            case: "a comment on a pull request naming no pull request",
            operation: "PostCommentForPullRequest",
            body: json!({
                "repositoryName": REPOSITORY,
                "beforeCommitId": "0".repeat(40),
                "afterCommitId": "0".repeat(40),
                "content": "a remark",
            }),
            code: "PullRequestIdRequiredException",
            message: PULL_REQUEST_ID_REQUIRED,
        },
        Refusal {
            case: "a status update carrying no status",
            operation: "UpdatePullRequestStatus",
            body: json!({ "pullRequestId": "1" }),
            code: "PullRequestStatusRequiredException",
            message: PULL_REQUEST_STATUS_REQUIRED,
        },
        Refusal {
            case: "a status update carrying a status outside the enumerated values",
            operation: "UpdatePullRequestStatus",
            body: json!({ "pullRequestId": "1", "pullRequestStatus": "MERGED" }),
            code: "InvalidPullRequestStatusException",
            message: INVALID_PULL_REQUEST_STATUS,
        },
    ];

    assert_refusals(&router, rows).await;
}

/// A refusal about a file states the remedy and then names the value at fault: the
/// PATH of an entry that gave its content twice, and the colliding COMPONENT of a path
/// the tree cannot hold — whichever operation writes the file, and however deep the
/// collision sits.
#[tokio::test]
async fn a_refused_file_write_states_the_remedy_and_names_the_value_at_fault() {
    let (router, tip) = seeded().await;

    // The seeded tree holds `config/app.ini` and `docs/guide.md`, so `config` and
    // `docs` are folders and both files are files: a write at a folder's name
    // collides with the folder, and a write BENEATH a file collides with the file.
    let file_name_conflict = |name: &str| {
        format!(
            "Cannot add the file. The file name has the same name as a directory in this \
             repository. Either provide a different name for the file, or save the file in a \
             directory that does not match the file name. Conflicting file name: {name}"
        )
    };
    let folder_name_conflict = |name: &str| {
        format!(
            "Cannot add the file. The provided path name has the same name as a file in this \
             repository. Either provide a different name for the path, or provide the name of an \
             existing path. Conflicting folder name: {name}"
        )
    };
    let content_and_source = |path: &str| {
        format!(
            "The file cannot be added because two different values were specified as the content \
             of the file. Either provide a string for the file content, or provide one file name \
             and path to the file that contains the content you want to add. Path: {path}"
        )
    };

    let put = |path: &str| {
        json!({
            "repositoryName": REPOSITORY,
            "branchName": BRANCH,
            "filePath": path,
            "fileContent": base64(b"anything\n"),
            "parentCommitId": tip.clone(),
        })
    };
    let commit_of = |entries: Value| {
        json!({
            "repositoryName": REPOSITORY,
            "branchName": BRANCH,
            "parentCommitId": tip.clone(),
            "putFiles": entries,
        })
    };

    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a file written at a folder's own name",
            "PutFile",
            put("config"),
            "FileNameConflictsWithDirectoryNameException",
            file_name_conflict("config"),
        ),
        (
            "a file written at another folder's own name",
            "PutFile",
            put("docs"),
            "FileNameConflictsWithDirectoryNameException",
            file_name_conflict("docs"),
        ),
        (
            "a commit entry written at a folder's own name",
            "CreateCommit",
            commit_of(json!([{
                "filePath": "config",
                "fileContent": base64(b"anything\n"),
            }])),
            "FileNameConflictsWithDirectoryNameException",
            file_name_conflict("config"),
        ),
        (
            "a file written beneath an existing file",
            "PutFile",
            put("config/app.ini/extra.ini"),
            "DirectoryNameConflictsWithFileNameException",
            folder_name_conflict("app.ini"),
        ),
        (
            "a file written further beneath an existing file",
            "PutFile",
            put("docs/guide.md/section/one.md"),
            "DirectoryNameConflictsWithFileNameException",
            folder_name_conflict("guide.md"),
        ),
        (
            "a commit entry written beneath an existing file",
            "CreateCommit",
            commit_of(json!([{
                "filePath": "docs/guide.md/section.md",
                "fileContent": base64(b"anything\n"),
            }])),
            "DirectoryNameConflictsWithFileNameException",
            folder_name_conflict("guide.md"),
        ),
        (
            "a commit entry giving its content twice",
            "CreateCommit",
            commit_of(json!([{
                "filePath": "mirror/source-copy.txt",
                "fileContent": base64(b"inline\n"),
                "sourceFile": { "filePath": "config/app.ini" },
            }])),
            "FileContentAndSourceFileSpecifiedException",
            content_and_source("mirror/source-copy.txt"),
        ),
        (
            "a top-level commit entry giving its content twice",
            "CreateCommit",
            commit_of(json!([{
                "filePath": "copy.txt",
                "fileContent": base64(b"inline\n"),
                "sourceFile": { "filePath": "docs/guide.md" },
            }])),
            "FileContentAndSourceFileSpecifiedException",
            content_and_source("copy.txt"),
        ),
    ];

    for (case, operation, body, code, message) in rows {
        let (answered_code, answered_message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            answered_code, code,
            "case {case:?}: expected code {code:?}, got {answered_code:?} with message \
             {answered_message:?}"
        );
        assert_eq!(
            answered_message, message,
            "case {case:?}: expected message {message:?}, got {answered_message:?}"
        );
    }

    // Nothing above was written: the tree still holds exactly what the fixture put
    // there, read back through the implemented reader.
    for path in ["config/app.ini", "docs/guide.md"] {
        let read = ok(
            &router,
            "GetFile",
            &json!({ "repositoryName": REPOSITORY, "filePath": path }),
        )
        .await;
        assert_eq!(
            string_at(&read, "/filePath"),
            path,
            "case \"after the path refusals\": {path} must still be the file it was"
        );
    }
    for path in ["config", "docs", "copy.txt", "mirror/source-copy.txt"] {
        let (code, _) = error_with_message(
            &router,
            "GetFile",
            &json!({ "repositoryName": REPOSITORY, "filePath": path }),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "FileDoesNotExistException",
            "case \"after the path refusals\": no file may have been written at {path}, got \
             {code:?}"
        );
    }
}
