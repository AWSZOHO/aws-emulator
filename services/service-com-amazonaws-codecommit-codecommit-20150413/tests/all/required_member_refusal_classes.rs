// SPDX-License-Identifier: CC0-1.0

//! Which refusal this service answers a request that did not send a `@required` commit
//! specifier or git object name with, and whether that refusal SAYS anything — read
//! over every such member the model carries rather than over one request.
//!
//! # The rule
//!
//! A `@required` member the request did not send is refused with the code the model
//! names for that CLASS of value and HTTP 400; the class — not the member's name, and
//! not the shape it targets — decides whether the answer carries a `message` member at
//! all. The two classes whose value is found absent while the request is being READ,
//! the object name of a blob (`BlobIdRequiredException`) and a commit specifier
//! (`CommitRequiredException`), carry NO `message` member, because the code already
//! states which value was required — EXCEPT where the operation takes another member
//! of the same class that the model does not require, where the code does not say which
//! of the two the operation cannot run without and the refusal names the member the
//! request left out ([`MEMBERS_THE_REFUSAL_NAMES`]); a class a handler raises carries
//! that error's own fixed sentence.
//!
//! The boundary is what makes the class, rather than the shape, the deciding thing:
//! `GetCommit`'s `commitId` is `@required` and targets the same `ObjectId` shape as
//! `GetBlob`'s `blobId`, yet it is the COMMIT ID class, whose refusal
//! (`CommitIdRequiredException`) does carry its sentence.
//!
//! # The catalog, and where it comes from
//!
//! [`absent_member_cases`] is every member the model marks `@required` and types
//! `CommitName` or `ObjectId` — the two shapes that carry a value one of these classes
//! names — with the refusal each one's absence earns and the request to leave it out
//! of. [`the_catalog_is_every_required_value_member_the_model_carries`] walks the
//! service's own model and asserts that catalog is EXACTLY the set the model holds, so
//! a member the model requires and this service does not answer by its class fails here
//! rather than reaching a caller; the suite then drives every row of it over the wire,
//! so the rows differ along the class, the operation, the member and the shape it
//! targets rather than along one recorded request.
//!
//! The commit-specifier half of the catalog is
//! [`crate::commit_specifier_refusals::resolvers`], the one table of the operations
//! that resolve such a specifier, so the two suites cannot disagree about which those
//! are. A member that IS present and carries a value the operation cannot use is a
//! different refusal, with a message of its own, and belongs to
//! [`crate::blob_id_member_refusals`], [`crate::commit_specifier_refusals`] and
//! [`crate::commit_id_form_refusal_text`].

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::commit_specifier_refusals::resolvers;
use crate::harness::{code_of, with_members};
use crate::repository_lifecycle::{base64, call, emulator, ok, string_at};

/// The HTTP status every error in the catalog models (`errorKind: client`,
/// `httpError: 400` on each of those error shapes).
const CLIENT_ERROR_STATUS: u16 = 400;

/// `CommitIdRequiredException`'s whole text, spelled out here rather than read from
/// the crate so this suite states the requirement rather than echoing the
/// implementation.
const COMMIT_ID_REQUIRED: &str = "A commit ID is required, but no commit ID was specified.";

/// The shapes a value one of these classes names is typed as, short names as the model
/// spells them: a commit specifier (a branch, a tag, `HEAD` or a commit id), and a git
/// object name.
const VALUE_SHAPES: &[&str] = &["CommitName", "ObjectId"];

/// The `@required` members of the two classes answered before dispatch whose refusal
/// NAMES the member the request left out, because the operation takes another member of
/// the same class that the model does not require.
///
/// Written out here rather than read from the crate, so the suite states the
/// requirement; its source is this service's model, and
/// [`the_refusal_names_exactly_the_members_whose_class_has_an_optional_sibling`] checks
/// it against the model itself.
pub(crate) const MEMBERS_THE_REFUSAL_NAMES: &[&str] = &["afterBlobId", "afterCommitSpecifier"];

/// What the refusal for such a member says: the member the request left out, followed
/// by fixed text.
fn named_absent_member(member: &str) -> String {
    format!("{member} is required.")
}

/// The sentence the refusal for an absent `member` of one of the two pre-dispatch
/// classes carries, or `None` where it carries no `message` member at all.
///
/// `pub(crate)` because the wire suites of each class read the rule from HERE
/// ([`crate::blob_id_member_refusals`], [`crate::commit_specifier_refusals`]) rather than
/// restating it, so the model check above governs every suite that asserts it.
pub(crate) fn absent_member_message(member: &str) -> Option<String> {
    MEMBERS_THE_REFUSAL_NAMES
        .contains(&member)
        .then(|| named_absent_member(member))
}

/// One `@required` member of one operation, the refusal its ABSENCE earns, and an
/// otherwise valid request to leave it out of.
struct AbsentMemberCase {
    operation: &'static str,
    member: &'static str,
    /// A request that is valid but for the member this case removes.
    body: Value,
    /// The code the class carries.
    code: &'static str,
    /// The sentence the refusal says, or `None` where it carries no `message` member
    /// at all.
    message: Option<String>,
}

/// Every `@required` member the model types `CommitName` or `ObjectId`, with the
/// refusal its absence earns — checked against the model itself by
/// [`the_catalog_is_every_required_value_member_the_model_carries`].
///
/// `repository` holds one commit on `main` whose tip is `commit_id` and whose
/// `README.md` is the blob `blob_id`, so every request below is valid but for the
/// member its row removes.
fn absent_member_cases(repository: &str, commit_id: &str, blob_id: &str) -> Vec<AbsentMemberCase> {
    // The commit-specifier class: every operation that resolves such a specifier, from
    // the one table of them, each specifier member of each.
    let mut cases: Vec<AbsentMemberCase> = Vec::new();
    for resolver in resolvers(repository) {
        for member in resolver.members.iter().copied() {
            cases.push(AbsentMemberCase {
                operation: resolver.operation,
                member,
                body: resolver.body.clone(),
                code: "CommitRequiredException",
                message: absent_member_message(member),
            });
        }
    }

    // The object-name classes: the two members that name a BLOB, answered by the same
    // rule, and the one that names a COMMIT, answered with its own sentence.
    cases.push(AbsentMemberCase {
        operation: "GetBlob",
        member: "blobId",
        body: json!({ "repositoryName": repository, "blobId": blob_id }),
        code: "BlobIdRequiredException",
        message: absent_member_message("blobId"),
    });
    cases.push(AbsentMemberCase {
        operation: "GetBlobDifferences",
        member: "afterBlobId",
        body: json!({ "repositoryName": repository, "afterBlobId": blob_id }),
        code: "BlobIdRequiredException",
        message: absent_member_message("afterBlobId"),
    });
    cases.push(AbsentMemberCase {
        operation: "GetCommit",
        member: "commitId",
        body: json!({ "repositoryName": repository, "commitId": commit_id }),
        code: "CommitIdRequiredException",
        message: Some(COMMIT_ID_REQUIRED.to_string()),
    });
    cases
}

/// This service's own Smithy model, as shipped in the crate.
fn model() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json"
    );
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("the service's model must be readable at {path}: {error}"));
    serde_json::from_str(&text).expect("the service's model is JSON")
}

/// One input member of one operation, as the MODEL declares it: its name, the short
/// name of the shape it targets, and whether the model requires it.
struct ModelledMember {
    member: String,
    target: String,
    required: bool,
}

/// Every operation of the model with the input members it declares, keyed by the
/// operation's short name.
fn modelled_input_members(model: &Value) -> Vec<(String, Vec<ModelledMember>)> {
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model carries a shape map");
    let short = |id: &str| id.rsplit('#').next().unwrap_or(id).to_string();
    let mut operations = Vec::new();
    for (id, shape) in shapes {
        if shape.get("type").and_then(Value::as_str) != Some("operation") {
            continue;
        }
        let input = shape
            .get("input")
            .and_then(|input| input.get("target"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(members) = shapes
            .get(input)
            .and_then(|input| input.get("members"))
            .and_then(Value::as_object)
        else {
            continue;
        };
        let declared = members
            .iter()
            .map(|(member, definition)| ModelledMember {
                member: member.clone(),
                target: short(
                    definition
                        .get("target")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                ),
                required: definition
                    .get("traits")
                    .and_then(|traits| traits.get("smithy.api#required"))
                    .is_some(),
            })
            .collect();
        operations.push((short(id), declared));
    }
    operations
}

/// Every (operation, member) pair the MODEL marks `@required` and types as one of
/// [`VALUE_SHAPES`] — the absences this service has to answer by a class.
fn modelled_required_value_members(model: &Value) -> BTreeSet<(String, String)> {
    let mut pairs = BTreeSet::new();
    for (operation, members) in modelled_input_members(model) {
        for member in &members {
            if member.required && VALUE_SHAPES.contains(&member.target.as_str()) {
                pairs.insert((operation.clone(), member.member.clone()));
            }
        }
    }
    pairs
}

/// Every (operation, member) pair of [`modelled_required_value_members`] whose
/// operation ALSO declares a member targeting the SAME shape that the model does NOT
/// require — the absences whose code does not by itself say which of the two values the
/// operation cannot run without.
fn required_value_members_with_an_optional_sibling(model: &Value) -> BTreeSet<(String, String)> {
    let mut pairs = BTreeSet::new();
    for (operation, members) in modelled_input_members(model) {
        for member in &members {
            if !member.required || !VALUE_SHAPES.contains(&member.target.as_str()) {
                continue;
            }
            let optional_sibling = members
                .iter()
                .any(|other| other.target == member.target && !other.required);
            if optional_sibling {
                pairs.insert((operation.clone(), member.member.clone()));
            }
        }
    }
    pairs
}

/// A repository with one commit on `main` holding `README.md`, answering that commit's
/// id and the object name of the file's content — so a catalogued request is refused
/// for the member its row removes and for nothing else.
async fn seeded(
    router: &smithy_server_runtime::MultiServiceRouter,
    repository: &str,
) -> (String, String) {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let written = ok(
        router,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"# required value members\n"),
        }),
    )
    .await;
    (
        string_at(&written, "/commitId"),
        string_at(&written, "/blobId"),
    )
}

/// The catalog is every `@required` commit specifier and git object name the model
/// carries: no such member is left without a stated class, and the catalog claims none
/// the model does not require.
#[test]
fn the_catalog_is_every_required_value_member_the_model_carries() {
    let modelled = modelled_required_value_members(&model());
    assert!(
        !modelled.is_empty(),
        "the model must require some member of {VALUE_SHAPES:?}; the walk over it found none"
    );

    let catalogued: BTreeSet<(String, String)> =
        absent_member_cases("a-repository", "a-commit", "a-blob")
            .iter()
            .map(|case| (case.operation.to_string(), case.member.to_string()))
            .collect();

    let unanswered: Vec<_> = modelled.difference(&catalogued).collect();
    assert!(
        unanswered.is_empty(),
        "the model requires these members of {VALUE_SHAPES:?} that the catalog states no refusal \
         class for: {unanswered:?}"
    );
    let invented: Vec<_> = catalogued.difference(&modelled).collect();
    assert!(
        invented.is_empty(),
        "the catalog states a refusal for these members the model does not require with one of \
         {VALUE_SHAPES:?}: {invented:?}"
    );
}

/// The members whose refusal NAMES them are exactly those the model gives an OPTIONAL
/// sibling of the same value class: a `@required` member of one of these classes whose
/// operation also declares a member targeting the same shape without `@required`.
///
/// This is the half of the rule the wire suite's expectations are built from, checked
/// against the model itself, so a member the model gives such a sibling — or takes one
/// away from — fails here rather than reaching a caller with the wrong wording.
#[test]
fn the_refusal_names_exactly_the_members_whose_class_has_an_optional_sibling() {
    let model = model();
    let with_sibling = required_value_members_with_an_optional_sibling(&model);
    assert!(
        !with_sibling.is_empty(),
        "the model must declare some `@required` member of {VALUE_SHAPES:?} beside an optional \
         member of the same shape; the walk over it found none"
    );

    // Only the two classes answered before dispatch are worded by this rule; the commit
    // ID class is raised by a handler and carries its own fixed sentence.
    let classes: BTreeSet<(String, String)> = absent_member_cases("a-repository", "a-commit", "a-blob")
        .iter()
        .filter(|case| case.code != "CommitIdRequiredException")
        .map(|case| (case.operation.to_string(), case.member.to_string()))
        .collect();

    let expected: BTreeSet<String> = with_sibling
        .iter()
        .filter(|pair| classes.contains(*pair))
        .map(|(_, member)| member.clone())
        .collect();
    let stated: BTreeSet<String> = MEMBERS_THE_REFUSAL_NAMES
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    assert_eq!(
        stated, expected,
        "the members the refusal names must be the ones the model gives an optional sibling of \
         the same class: expected {expected:?}, the suite states {stated:?}"
    );
}

/// A `@required` commit specifier or git object name the request did NOT SEND earns
/// its class's refusal — the code, HTTP 400, and what that class says — whichever
/// operation and member carried it.
#[tokio::test]
async fn an_absent_required_value_member_is_refused_by_its_class() {
    let router = emulator();
    let repository = "required-value-members";
    let (commit_id, blob_id) = seeded(&router, repository).await;

    for case in absent_member_cases(repository, &commit_id, &blob_id) {
        let operation = case.operation;
        let member = case.member;
        // The one thing this row changes: the member is not sent at all.
        let mut removal = serde_json::Map::new();
        removal.insert(member.to_string(), Value::Null);
        let body = with_members(case.body.clone(), Value::Object(removal));
        assert!(
            body.get(member).is_none(),
            "case ({operation}, no {member}): the row must leave the member out, got {body}"
        );

        let (status, answered) = call(&router, operation, &body).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case ({operation}, no {member}): expected HTTP {CLIENT_ERROR_STATUS}, got {status} \
             with {answered}"
        );
        assert_eq!(
            code_of(&answered),
            case.code,
            "case ({operation}, no {member}): expected {}, got {answered}",
            case.code
        );
        assert_eq!(
            answered.get("message").and_then(Value::as_str),
            case.message.as_deref(),
            "case ({operation}, no {member}): expected the refusal to say {:?}, got {answered}",
            case.message
        );
    }

    // None of the refusals changed what the repository holds: the commit and the blob
    // the rows named are still readable.
    let read = ok(
        &router,
        "GetBlob",
        &json!({ "repositoryName": repository, "blobId": blob_id }),
    )
    .await;
    assert!(
        read.get("content").is_some(),
        "a refused read must leave the stored object readable, got {read}"
    );
    let commit = ok(
        &router,
        "GetCommit",
        &json!({ "repositoryName": repository, "commitId": commit_id }),
    )
    .await;
    assert_eq!(
        string_at(&commit, "/commit/commitId"),
        commit_id,
        "a refused read must leave the stored commit readable, got {commit}"
    );
}
