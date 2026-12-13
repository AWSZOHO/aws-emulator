// SPDX-License-Identifier: CC0-1.0

//! What CodeCommit SAYS, and which error it names, when a request carries no usable
//! approval rule template name or content — over the wire.
//!
//! Three rules, each asserted over a table rather than one request:
//!
//! 1. A request that does not carry an approval rule template name at all is
//!    `ApprovalRuleTemplateNameRequiredException` with the one FIXED sentence the
//!    service answers that code with, whichever operation was called and whichever
//!    member carried the name. A name that IS carried and holds no character is a
//!    different refusal: the member was supplied and what it carried is not a name, so
//!    it is `InvalidApprovalRuleTemplateNameException` with that class's own fixed
//!    sentence for a value that is empty or null.
//! 2. A template name that IS carried and is LONGER than the published maximum is the
//!    same not-valid class, worded with the sentence that states the rule the value
//!    broke: the number of characters a name may not exceed, which is the modelled
//!    maximum, and then where the service's limits are published.
//! 3. A request that carries no content for a template — the member left out, carried
//!    empty, or carrying nothing but whitespace — is
//!    `ApprovalRuleTemplateContentRequiredException` with the one fixed sentence that
//!    class is worded with, from the request boundary (which refuses the member's
//!    `@length min 1` and its absence) and from the handler that reaches
//!    whitespace-only content past it alike.
//!
//! Every member under test is `@required` and carries `ApprovalRuleTemplateName`
//! (`@length` 1..100) or `ApprovalRuleTemplateContent` (`@length` 1..3000), and every
//! operation below models both name errors and, where it takes content, the content
//! error (`smithy_query(query="operation",operation="CreateApprovalRuleTemplate")` and
//! the same call for each other operation named here).
//!
//! The rows vary what the rules generalise over: the operation (reads, writes, the
//! association control plane and both batch forms), WHICH member carries the name
//! (`approvalRuleTemplateName`, and the two names a rename addresses the template and
//! its new name by), how the value comes to carry no name or no content (left out,
//! carried empty, carried as whitespace), and what else the request carries.
//!
//! `UpdateApprovalRuleTemplateContent`'s `newRuleContent` is covered here only for the
//! whitespace form, which the handler refuses: the request boundary names its error
//! per MEMBER NAME, and `UpdatePullRequestApprovalRuleContent` spells its own content
//! member the same way while modelling the approval RULE's error classes, so an absent
//! or empty `newRuleContent` is left to the framework's own wording.

use serde_json::{json, Value};

use crate::harness::error_with_message;
use crate::repository_lifecycle::{emulator, ok};

/// The HTTP status every error asserted here models (`errorKind: client`,
/// `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The texts under test, asserted as literals rather than read from the crate,
/// so a change to the crate's constants cannot change what this suite expects.
const NAME_REQUIRED: &str =
    "An approval rule template name is required, but no approval rule template name was provided.";
const EMPTY_NAME: &str =
    "A name for an approval rule is required, but the value for the name was either empty or null.";
const CONTENT_REQUIRED: &str =
    "Content for an approval rule template is required, but no content was provided.";

/// The repository and template the requests below name where they name one, so each is
/// refused for the name or the content under test rather than for naming a resource
/// that does not exist.
const REPOSITORY: &str = "refusal-text-repo";
const TEMPLATE: &str = "refusal-text-template";

/// A valid approval rule template document, as compact JSON text: the structure the
/// CodeCommit User Guide documents for approval rule template content.
fn document() -> String {
    json!({
        "Version": "2018-11-08",
        "Statements": [{
            "Type": "Approvers",
            "NumberOfApprovalsNeeded": 1,
            "ApprovalPoolMembers": ["CodeCommitApprovers:*"],
        }],
    })
    .to_string()
}

/// A repository and an approval rule template the refusals below can name.
async fn seeded() -> smithy_server_runtime::MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    ok(
        &router,
        "CreateApprovalRuleTemplate",
        &json!({
            "approvalRuleTemplateName": TEMPLATE,
            "approvalRuleTemplateContent": document(),
        }),
    )
    .await;
    router
}

/// Every operation that takes an approval rule template name, with the member that
/// carries it and the rest of a request that is otherwise valid.
fn name_carrying_requests() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "GetApprovalRuleTemplate",
            "approvalRuleTemplateName",
            json!({}),
        ),
        (
            "DeleteApprovalRuleTemplate",
            "approvalRuleTemplateName",
            json!({}),
        ),
        (
            "ListRepositoriesForApprovalRuleTemplate",
            "approvalRuleTemplateName",
            json!({}),
        ),
        (
            "AssociateApprovalRuleTemplateWithRepository",
            "approvalRuleTemplateName",
            json!({ "repositoryName": REPOSITORY }),
        ),
        (
            "DisassociateApprovalRuleTemplateFromRepository",
            "approvalRuleTemplateName",
            json!({ "repositoryName": REPOSITORY }),
        ),
        (
            "BatchAssociateApprovalRuleTemplateWithRepositories",
            "approvalRuleTemplateName",
            json!({ "repositoryNames": [REPOSITORY] }),
        ),
        (
            "BatchDisassociateApprovalRuleTemplateFromRepositories",
            "approvalRuleTemplateName",
            json!({ "repositoryNames": [REPOSITORY] }),
        ),
        (
            "UpdateApprovalRuleTemplateDescription",
            "approvalRuleTemplateName",
            json!({ "approvalRuleTemplateDescription": "anything" }),
        ),
        (
            "UpdateApprovalRuleTemplateContent",
            "approvalRuleTemplateName",
            json!({ "newRuleContent": document() }),
        ),
        (
            "CreateApprovalRuleTemplate",
            "approvalRuleTemplateName",
            json!({ "approvalRuleTemplateContent": document() }),
        ),
        (
            "UpdateApprovalRuleTemplateName",
            "oldApprovalRuleTemplateName",
            json!({ "newApprovalRuleTemplateName": "renamed-template" }),
        ),
        (
            "UpdateApprovalRuleTemplateName",
            "newApprovalRuleTemplateName",
            json!({ "oldApprovalRuleTemplateName": TEMPLATE }),
        ),
    ]
}

/// A request that carries no template name AT ALL earns the required error, with the
/// one sentence that class is worded with.
#[tokio::test]
async fn a_request_carrying_no_template_name_names_the_required_error() {
    let router = seeded().await;

    for (operation, member, body) in name_carrying_requests() {
        let case = format!("{operation} without {member}");
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "ApprovalRuleTemplateNameRequiredException",
            "case {case:?}: expected code ApprovalRuleTemplateNameRequiredException, got {code:?}"
        );
        assert_eq!(
            message, NAME_REQUIRED,
            "case {case:?}: expected message {NAME_REQUIRED:?}, got {message:?}"
        );
    }
}

/// A template name that IS carried and holds no character earns the not-valid error
/// instead, with that class's own sentence for a value that is empty or null.
#[tokio::test]
async fn a_template_name_carried_empty_names_the_not_valid_error() {
    let router = seeded().await;

    for (operation, member, body) in name_carrying_requests() {
        let case = format!("{operation} with an empty {member}");
        let mut body = body;
        body[member] = json!("");
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "InvalidApprovalRuleTemplateNameException",
            "case {case:?}: expected code InvalidApprovalRuleTemplateNameException, got {code:?}"
        );
        assert_eq!(
            message, EMPTY_NAME,
            "case {case:?}: expected message {EMPTY_NAME:?}, got {message:?}"
        );
    }
}

/// A template name LONGER than the published maximum earns the not-valid error with
/// the sentence that states the bound it broke, and a name AT the maximum is not
/// refused for its length at all.
#[tokio::test]
async fn a_template_name_past_the_published_maximum_states_the_bound() {
    let router = seeded().await;

    // `ApprovalRuleTemplateName` is `@length` 1..100
    // (`smithy_query(query="shape",shape="ApprovalRuleTemplateName")`), so the
    // sentence states 100 as the number of characters a name may not exceed.
    const MAX_NAME_CHARACTERS: usize = 100;
    let expected = format!(
        "A name for an approval rule template is required, but the value is not valid. Approval \
         rule template names cannot exceed the following number of characters: \
         {MAX_NAME_CHARACTERS}. For more information, see Limits in the AWS CodeCommit User Guide."
    );

    for (operation, member, body) in name_carrying_requests() {
        let case = format!("{operation} with a {member} one character past the maximum");
        let mut body = body;
        body[member] = json!("n".repeat(MAX_NAME_CHARACTERS + 1));
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "InvalidApprovalRuleTemplateNameException",
            "case {case:?}: expected code InvalidApprovalRuleTemplateNameException, got {code:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }

    // A name AT the maximum is a usable name: it names no stored template, which is a
    // different refusal, so the bound above is the published one and not an
    // off-by-one.
    let (code, _) = error_with_message(
        &router,
        "GetApprovalRuleTemplate",
        &json!({ "approvalRuleTemplateName": "n".repeat(MAX_NAME_CHARACTERS) }),
        CLIENT_ERROR_STATUS,
    )
    .await;
    assert_eq!(
        code, "ApprovalRuleTemplateDoesNotExistException",
        "case \"a name at the published maximum\": expected \
         ApprovalRuleTemplateDoesNotExistException, got {code:?}"
    );
}

/// A request that carries no content for a template earns the content-required error
/// with one sentence, whichever form the absence takes and whether the boundary or the
/// handler refuses it.
#[tokio::test]
async fn a_request_carrying_no_template_content_names_one_sentence() {
    let router = seeded().await;

    // Rows: the member left out, carried empty (both refused at the request
    // boundary), and carried as whitespace of several kinds, which the modelled
    // minimum length of 1 lets through to the handler.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "CreateApprovalRuleTemplate without approvalRuleTemplateContent",
            "CreateApprovalRuleTemplate",
            json!({ "approvalRuleTemplateName": "no-content-at-all" }),
        ),
        (
            "CreateApprovalRuleTemplate with empty approvalRuleTemplateContent",
            "CreateApprovalRuleTemplate",
            json!({
                "approvalRuleTemplateName": "empty-content",
                "approvalRuleTemplateContent": "",
            }),
        ),
        (
            "CreateApprovalRuleTemplate with content of one space",
            "CreateApprovalRuleTemplate",
            json!({
                "approvalRuleTemplateName": "space-content",
                "approvalRuleTemplateContent": " ",
            }),
        ),
        (
            "CreateApprovalRuleTemplate with content of mixed whitespace",
            "CreateApprovalRuleTemplate",
            json!({
                "approvalRuleTemplateName": "whitespace-content",
                "approvalRuleTemplateContent": " \t\r\n",
            }),
        ),
        (
            "UpdateApprovalRuleTemplateContent with newRuleContent of one space",
            "UpdateApprovalRuleTemplateContent",
            json!({ "approvalRuleTemplateName": TEMPLATE, "newRuleContent": " " }),
        ),
        (
            "UpdateApprovalRuleTemplateContent with newRuleContent of mixed whitespace",
            "UpdateApprovalRuleTemplateContent",
            json!({ "approvalRuleTemplateName": TEMPLATE, "newRuleContent": "\n\t " }),
        ),
    ];

    // What the seeded template holds before any of the refusals below, read back
    // through the implemented reader rather than written out here.
    let before = stored_content(&router).await;

    for (case, operation, body) in rows {
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "ApprovalRuleTemplateContentRequiredException",
            "case {case:?}: expected code ApprovalRuleTemplateContentRequiredException, got \
             {code:?}"
        );
        assert_eq!(
            message, CONTENT_REQUIRED,
            "case {case:?}: expected message {CONTENT_REQUIRED:?}, got {message:?}"
        );
    }

    // The template the refused updates named still carries the content it was created
    // with: a refusal wrote nothing.
    let after = stored_content(&router).await;
    assert_eq!(
        after, before,
        "case \"after the content refusals\": the stored content must be unchanged, got {after:?}"
    );
}

/// The content `GetApprovalRuleTemplate` reports for the seeded template — the
/// implemented reader a write is checked through.
async fn stored_content(router: &smithy_server_runtime::MultiServiceRouter) -> String {
    let stored = ok(
        router,
        "GetApprovalRuleTemplate",
        &json!({ "approvalRuleTemplateName": TEMPLATE }),
    )
    .await;
    crate::repository_lifecycle::string_at(&stored, "/approvalRuleTemplate/approvalRuleTemplateContent")
}
