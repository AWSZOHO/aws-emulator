// SPDX-License-Identifier: CC0-1.0

//! Reading a caller-supplied ARN comes BEFORE the account's state is consulted, on every
//! READ and LIST this service serves that is addressed by a member documented as an ARN —
//! end to end over the awsQuery wire.
//!
//! RULE: a value supplied for such a member is read as an ARN first, and a value IAM's ARN
//! parser cannot read — one that is not an ARN frame at all, or one whose identifier is past
//! a length IAM publishes for the parts of the resource the ARN addresses — names no resource
//! that could ever exist. It is refused HTTP 400 with the awsQuery code `ValidationError` and
//! the fixed sentence `Invalid ARN:  Could not be parsed!` (the ARN the parser managed to read
//! rendered between the template's two spaces, which for such a value is nothing), rather than
//! carried into the lookup and reported as a resource the account does not hold (HTTP 404
//! `NoSuchEntity`) or dropped so the call answers a result page (HTTP 200). Three consequences
//! the rows below read back:
//!
//! 1. the answer is the same whichever member carries the value and whichever read or list was
//!    called — the managed-policy readers, the role-template read and the delegation-request
//!    listing alike — because it is the ARN that cannot be read, not the operation that cannot
//!    be served;
//! 2. the sentence quotes nothing of the value, so a client telling malformed input from a
//!    missing resource sees one sentence rather than one that grows with the value;
//! 3. the refusal precedes every resolution, so a refused read reports nothing and a refused
//!    LIST reports no page at all — while the same members still serve the resources they do
//!    address.
//!
//! The rows differ along what the rule generalises over: which member carries the value, which
//! operation was called, HOW the value fails to read (no frame, a frame short of a field, a
//! name past its published length, a path past its published length, a publisher past its
//! published length), how far past that length it goes, and the value's own length, up to the
//! published maximum of the member that carries it. Every row stays INSIDE its member's own
//! published length, so what refuses it is this reading rather than the model-level constraint
//! walk, whose clause names the member and the bound and is a different answer
//! (`tests/all/over_long_arn_refusal_wording.rs` pins that one).
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// AWS's sentence for a value it cannot read as an ARN, written out here rather than read from
/// the implementation's constant: what this suite pins is the SENTENCE AWS answers, so a
/// reworded constant has to fail here rather than agree with itself. The two spaces after the
/// colon belong to the template — the slot it states the ARN it read in, rendered empty.
const ARN_NOT_PARSEABLE: &str = "Invalid ARN:  Could not be parsed!";

/// The awsQuery code the query protocol names a refused value with: a client branches on the
/// code, so the sentence is not the only thing a row pins.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The code a managed policy the account does not hold is reported under, which is the answer
/// the rows below must NOT get — the one the defect this suite guards against gave them.
const MISSING_ENTITY_CODE: &str = "NoSuchEntity";

/// The published maximum of `arnType`, the type every ARN member below but the
/// delegation-request filter is carried through: "len 20..2048"
/// (`smithy_query(query="operation", operation="GetPolicy")`).
const MAX_ARN_CHARACTERS: usize = 2048;

/// The published minimum of the same type, which no row may sit under.
const MIN_ARN_CHARACTERS: usize = 20;

/// The published maximum of `ownerIdType`, the type `ListDelegationRequests$OwnerId` is carried
/// through: "len 20..2048, pattern ^[a-zA-Z0-9:/+=,.@_-]+$"
/// (`smithy_query(query="operation", operation="ListDelegationRequests")`). The same bounds as
/// `arnType`'s, stated separately because it is a different member's type.
const MAX_OWNER_ID_CHARACTERS: usize = 2048;

/// The published maximum of a managed policy's friendly NAME: "`PolicyName` (policyNameType,
/// len 1..128)" (`smithy_query(query="shape", shape="policyNameType")`), the name the last
/// segment of a policy's ARN spells.
const MAX_POLICY_NAME_CHARACTERS: usize = 128;

/// The published maximum of a managed policy's PATH, counted with the `/` that opens and closes
/// it: "`policyPathType`, len 1..512" (`smithy_query(query="shape", shape="policyPathType")`).
const MAX_POLICY_PATH_CHARACTERS: usize = 512;

/// The published maximum of a role template's own NAME: "`TemplateName` (roleTemplateNameType,
/// len 1..128)" (`smithy_query(query="shape", shape="RoleTemplateVersion")`), the name the last
/// part of a role template's ARN spells.
const MAX_ROLE_TEMPLATE_NAME_CHARACTERS: usize = 128;

/// The published maximum of the identifier of the service that PUBLISHES a role template:
/// "`ManagedByValue` (managedByValueType, len 1..128)" (`smithy_query(query="shape",
/// shape="RoleTemplateVersion")`), which the part of the ARN before the template's name spells.
const MAX_MANAGED_BY_VALUE_CHARACTERS: usize = 128;

/// A managed policy document with a single statement — the form `CreatePolicy` documents.
const POLICY_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// A version id inside `policyVersionIdType`'s pattern (`^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$`), so
/// a row carrying one is refused for its ARN rather than for the version.
const A_VERSION_ID: &str = "v1";

/// A role template every account can read, the positive control for the template reader.
///
/// SOURCE: `state::PUBLISHED_ROLE_TEMPLATES`, as `PublishedRoleTemplate::arn` spells an entry.
const PUBLISHED_TEMPLATE_ARN: &str =
    "arn:aws:iam::aws:role-template/iam.amazonaws.com/PowerUserRoleTemplate:1";

/// That template's own name, which its read reports.
const PUBLISHED_TEMPLATE_NAME: &str = "PowerUserRoleTemplate";

/// One row: what it is about, the operation to call, the member carrying the unreadable value,
/// the value itself, the other members the request has to carry so the row reaches the reading
/// under test, and the published maximum of the member's own type.
struct Row {
    case: String,
    action: &'static str,
    member: &'static str,
    value: String,
    others: Vec<(&'static str, &'static str)>,
    member_maximum: usize,
}

/// Every READ and LIST this service serves that is addressed by a `PolicyArn`, with the other
/// members its request has to carry.
fn policy_readers() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    vec![
        ("GetPolicy", Vec::new()),
        ("GetPolicyVersion", vec![("VersionId", A_VERSION_ID)]),
        ("ListPolicyVersions", Vec::new()),
        ("ListEntitiesForPolicy", Vec::new()),
        ("ListPolicyTags", Vec::new()),
    ]
}

/// The values a `PolicyArn` carries that IAM's ARN parser cannot read, each as a
/// `(case, value)` row.
///
/// They differ in HOW the value fails to read (no ARN frame at all, a frame one field short, an
/// identifier past a published length), WHICH part of the identifier is over-long (the friendly
/// name, the name under a path, the path itself), and how far past the published length it
/// goes.
fn unreadable_policy_arns() -> Vec<(String, String)> {
    let account = account_id();
    // A policy ARN of this account whose friendly name is `characters` long, filed under `path`.
    let name_of = |path: &str, characters: usize| {
        format!(
            "arn:aws:iam::{account}:policy{path}{}",
            "n".repeat(characters)
        )
    };
    // A policy ARN whose PATH is `characters` long, counted with the `/` that opens and closes
    // it, carrying the shortest friendly name the model admits.
    let path_of = |characters: usize| {
        format!(
            "arn:aws:iam::{account}:policy/{}/n",
            "p".repeat(characters - 2)
        )
    };
    vec![
        (
            "a friendly name one past the published maximum".to_string(),
            name_of("/", MAX_POLICY_NAME_CHARACTERS + 1),
        ),
        (
            "a friendly name far past the published maximum".to_string(),
            name_of("/", MAX_POLICY_NAME_CHARACTERS * 4),
        ),
        (
            "a friendly name one past the published maximum, under a path".to_string(),
            name_of("/team/west/", MAX_POLICY_NAME_CHARACTERS + 1),
        ),
        (
            "a path one past the published maximum".to_string(),
            path_of(MAX_POLICY_PATH_CHARACTERS + 1),
        ),
        (
            "a value carrying no ARN frame at all".to_string(),
            "a-policy-named-with-no-frame".to_string(),
        ),
        (
            "an ARN frame one field short".to_string(),
            format!("arn:aws:iam::{account}"),
        ),
    ]
}

/// The values a role template's `TemplateArn` carries that IAM's ARN parser cannot read.
///
/// They differ along the same axes: no frame, a frame one field short, and an identity past the
/// published length of one of the two parts it is made of — the template's own name and the
/// identifier of the service that publishes it — each under the `aws` publisher, so what the row
/// isolates is the reading of the identity rather than the namespace.
fn unreadable_template_arns() -> Vec<(String, String)> {
    vec![
        (
            "a template name one past the published maximum".to_string(),
            format!(
                "arn:aws:iam::aws:role-template/iam.amazonaws.com/{}:1",
                "n".repeat(MAX_ROLE_TEMPLATE_NAME_CHARACTERS + 1)
            ),
        ),
        (
            "a template name far past the published maximum".to_string(),
            format!(
                "arn:aws:iam::aws:role-template/iam.amazonaws.com/{}:1",
                "n".repeat(MAX_ROLE_TEMPLATE_NAME_CHARACTERS * 4)
            ),
        ),
        (
            "a publishing service one past the published maximum".to_string(),
            format!(
                "arn:aws:iam::aws:role-template/{}/{PUBLISHED_TEMPLATE_NAME}:1",
                "p".repeat(MAX_MANAGED_BY_VALUE_CHARACTERS + 1)
            ),
        ),
        (
            "a value carrying no ARN frame at all".to_string(),
            "a-role-template-with-no-frame".to_string(),
        ),
        (
            "an ARN frame one field short".to_string(),
            "arn:aws:iam::rolesandtemplates".to_string(),
        ),
    ]
}

/// The values the delegation-request listing's `OwnerId` carries that IAM's ARN parser cannot
/// read — an owner is named by ARN (`DelegationRequest$OwnerId`, "ARN of the owner of this
/// delegation request"), and `ownerIdType` bounds only the length and the alphabet.
///
/// Every row stays inside that alphabet, and they differ in how the value misses the frame and
/// in their LENGTH, at the member's published maximum as well as just above its minimum.
fn unreadable_owner_ids() -> Vec<(String, String)> {
    vec![
        (
            "an owner handle of no ARN form at all".to_string(),
            "owner-of-this-request-00".to_string(),
        ),
        (
            "an owner handle of no ARN form at the published maximum length".to_string(),
            "o".repeat(MAX_OWNER_ID_CHARACTERS),
        ),
        (
            "an ARN frame one field short, at the published maximum length".to_string(),
            format!(
                "arn:aws:iam::{}",
                "u".repeat(MAX_OWNER_ID_CHARACTERS - "arn:aws:iam::".chars().count())
            ),
        ),
    ]
}

/// Every row this suite drives: the unreadable values of each member, crossed with the reads and
/// lists that member addresses.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for (action, others) in policy_readers() {
        for (case, value) in unreadable_policy_arns() {
            rows.push(Row {
                case: format!("{case} ({action})"),
                action,
                member: "PolicyArn",
                value,
                others: others.clone(),
                member_maximum: MAX_ARN_CHARACTERS,
            });
        }
    }
    for (case, value) in unreadable_template_arns() {
        rows.push(Row {
            case: format!("{case} (GetRoleTemplateVersion)"),
            action: "GetRoleTemplateVersion",
            member: "TemplateArn",
            value,
            others: Vec::new(),
            member_maximum: MAX_ARN_CHARACTERS,
        });
    }
    for (case, value) in unreadable_owner_ids() {
        rows.push(Row {
            case: format!("{case} (ListDelegationRequests)"),
            action: "ListDelegationRequests",
            member: "OwnerId",
            value,
            others: Vec::new(),
            member_maximum: MAX_OWNER_ID_CHARACTERS,
        });
    }
    rows
}

/// The call `row` describes, answered with the HTTP status and the XML body.
async fn send(router: &MultiServiceRouter, row: &Row) -> (u16, String) {
    let length = row.value.chars().count();
    assert!(
        (MIN_ARN_CHARACTERS..=row.member_maximum).contains(&length),
        "case {:?}: a row must stay inside its member's own published length \
         ({MIN_ARN_CHARACTERS}..={}), got {length}",
        row.case,
        row.member_maximum
    );
    let mut params: Vec<(&str, &str)> = vec![(row.member, row.value.as_str())];
    params.extend_from_slice(&row.others);
    call(router, row.action, &params).await
}

/// RULE (consequences 1 and 2): a value no ARN parser can read is refused as an unparseable ARN
/// by every read and list addressed by a member documented as an ARN, with the one sentence,
/// quoting nothing of the value — never reported as a resource the account does not hold and
/// never answered with a result page.
#[tokio::test]
async fn an_unreadable_arn_is_refused_rather_than_resolved() {
    let router = router();

    for row in rows() {
        let (status, body) = send(&router, &row).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {body}",
            row.case
        );
        let code = error_code(&body);
        assert_eq!(
            code, VALUE_REFUSAL_CODE,
            "case {:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {code:?}: {body}",
            row.case
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, ARN_NOT_PARSEABLE,
            "case {:?}: expected {ARN_NOT_PARSEABLE:?}, got {message:?}",
            row.case
        );
        assert!(
            !body.contains(row.value.as_str()),
            "case {:?}: the refusal must quote nothing of the value, got {body}",
            row.case
        );
        assert!(
            !body.contains(MISSING_ENTITY_CODE),
            "case {:?}: an unreadable ARN names no missing resource, got {body}",
            row.case
        );
    }
}

/// RULE (consequence 3): the refusal precedes every resolution, so a refused read reports
/// nothing and a refused listing reports no page — while the same members still serve the
/// resources they DO address, and a readable ARN naming a policy the account does not hold is
/// still the lookup's own 404.
#[tokio::test]
async fn the_refusal_precedes_the_lookup_and_the_same_members_still_serve() {
    let router = router();

    // A policy the account holds, read back through the same member every refused row carried.
    let (status, body) = call(
        &router,
        "CreatePolicy",
        &[
            ("PolicyName", "ReadFixture"),
            ("PolicyDocument", POLICY_DOCUMENT),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreatePolicy must succeed, got {status}: {body}");
    let held = element(&body, "Arn");

    for row in rows() {
        let (status, body) = send(&router, &row).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {body}",
            row.case
        );
        // A refused read reports no resource, and a refused listing reports no page: neither
        // the resources the member addresses nor a truncation flag.
        for reported in ["Arn", "PolicyName", "DelegationRequestId", "TemplateName"] {
            assert!(
                elements(&body, reported).is_empty(),
                "case {:?}: a refused call reports no {reported}, got {body}",
                row.case
            );
        }
        assert!(
            elements(&body, "isTruncated").is_empty(),
            "case {:?}: a refused listing answers no page, got {body}",
            row.case
        );
    }

    // The policy the account holds still reads back through the same member.
    let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", held.as_str())]).await;
    assert_eq!(
        status, 200,
        "the held policy must still read back, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "PolicyName"),
        "ReadFixture",
        "the read must report the policy the create carried, got {body}"
    );

    // A READABLE policy ARN the account does not hold is the lookup's own refusal, which is
    // what an unreadable value must never be answered with.
    let absent = format!("arn:aws:iam::{}:policy/NotHeldHere", account_id());
    let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", absent.as_str())]).await;
    assert_eq!(
        status, 404,
        "a readable ARN must reach the lookup, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        MISSING_ENTITY_CODE,
        "expected the lookup's own refusal, got {:?}: {body}",
        error_code(&body)
    );

    // The role template the publisher does hold still reads back.
    let (status, body) = call(
        &router,
        "GetRoleTemplateVersion",
        &[("TemplateArn", PUBLISHED_TEMPLATE_ARN)],
    )
    .await;
    assert_eq!(
        status, 200,
        "the published template must still read back, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "TemplateName"),
        PUBLISHED_TEMPLATE_NAME,
        "the read must report {PUBLISHED_TEMPLATE_NAME:?}, got {body}"
    );

    // And the listing still answers a page when no filter is supplied at all.
    let (status, body) = call(&router, "ListDelegationRequests", &[]).await;
    assert_eq!(
        status, 200,
        "the unfiltered listing must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "isTruncated"),
        "false",
        "a page of nothing is not truncated, got {body}"
    );

    // Nothing the refused calls carried reached the store: the account holds exactly the one
    // policy the create made.
    let (status, body) = call(&router, "ListPolicies", &[("Scope", "Local")]).await;
    assert_eq!(status, 200, "ListPolicies must succeed, got {status}: {body}");
    assert_eq!(
        elements(&body, "PolicyName"),
        vec!["ReadFixture".to_string()],
        "a refused call must write nothing, got {body}"
    );
}
