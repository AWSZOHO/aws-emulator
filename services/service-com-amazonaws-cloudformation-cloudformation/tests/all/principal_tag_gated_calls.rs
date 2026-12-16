// SPDX-License-Identifier: CC0-1.0

//! What the TAGS of the calling principal do to a CloudFormation call, end to end over the
//! wire this service speaks (`awsQuery`), with the role, its documents and the tagged session
//! held by the IAM and STS services mounted on the SAME engine — so the tags under test are
//! the ones `sts:AssumeRole` recorded and `iam:TagRole` stored, and the documents are the ones
//! `iam:PutRolePolicy` wrote.
//!
//! THE RULE UNDER TEST: this service decides a call in the condition context the CALLING
//! CREDENTIAL publishes, and the tags of the principal it speaks for are part of it:
//! `aws:PrincipalTag/<key>` holds "the tag attached to the principal making the request" (AWS
//! General Reference, *Global condition context keys*), which for an assumed-role session is
//! the `Tags` its `sts:AssumeRole` passed beside the tags the ROLE itself carries, the
//! session's value winning where both name one tag key. Where the account holds that tag set
//! in full, a clause over a tag key the principal does NOT carry is decided as absent — `Null`
//! asserting absence holds, a positive comparison does not — rather than left undecided. So a
//! grant gated on such a clause serves the call exactly when the principal's own tags satisfy
//! it, and otherwise the call is refused with HTTP 403 `AccessDenied` naming the principal,
//! the action and the rule that withheld the grant.
//!
//! The rows span what the rule generalises over: which comparison the clause names (equality,
//! a wildcard, the existence operator), whether the principal carries the key at all or
//! carries another value for it, whether the value comes from the SESSION or from the ROLE,
//! and which operation of this service the decision is taken about.
//!
//! `caller_permissions_decide_the_deployment.rs` is the same gate's other dimension — WHICH
//! documents are in force on the caller — and this suite adds the context those documents'
//! conditions are decided in.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_as, member, refusal, REGION};
use crate::stack_lifecycle::{form_encode, iam, ACCOUNT_ID};

/// The tag key the rows gate a grant on, and the value that satisfies it: the pair a client
/// passes as `Tags` when it assumes a role whose grants are written over its own tags.
const DEPARTMENT_KEY: &str = "Department";

/// See [`DEPARTMENT_KEY`].
const DEPARTMENT_VALUE: &str = "Engineering";

/// The error code AWS classifies an unauthorized call under, and the HTTP status it carries.
const ACCESS_DENIED: &str = "AccessDenied";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The reads the rows drive: two operations of this service, each its own `cloudformation:`
/// action, so the context a decision is taken in is shown to be a fact about the credential
/// rather than about one operation.
const READS: [&str; 2] = ["DescribeStacks", "ListStacks"];

/// An emulator carrying this service beside IAM and STS on ONE shared engine, so the policies
/// a row stores and the session it mints are the ones this service's gate reads.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One awsQuery call to STS over the same router, built the way [`iam`] builds an IAM one.
async fn sts(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2011-06-15");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sts.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed STS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// The text of the first `<tag>` element of a query response, or a panic naming the case.
fn element(case: &str, body: &str, tag: &str) -> String {
    crate::harness::xml_text(body, tag)
        .unwrap_or_else(|| panic!("case {case:?}: no <{tag}> in {body}"))
}

/// A trust policy admitting the account's own principals to assume the role AND to tag the
/// session they mint: "an administrator must grant you the permissions necessary to pass
/// session tags" (`AssumeRole`), so a role whose grants are gated on session tags has to trust
/// `sts:TagSession` beside `sts:AssumeRole`.
fn tagging_trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root")},
            "Action": ["sts:AssumeRole", "sts:TagSession"],
        }],
    })
    .to_string()
}

/// A one-statement grant of every action of this service, over every resource, under the
/// condition clause `condition` (an operator-keyed JSON object).
fn gated_grant(condition: serde_json::Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "cloudformation:*",
            "Resource": "*",
            "Condition": condition,
        }],
    })
    .to_string()
}

/// A condition clause comparing the principal's tag `DEPARTMENT_KEY` to `value` under
/// `operator`.
fn tag_clause(operator: &str, value: &str) -> serde_json::Value {
    json!({operator: {format!("aws:PrincipalTag/{DEPARTMENT_KEY}"): value}})
}

/// Create the role `role_name` carrying `document` as its one inline policy and `role_tags` as
/// its own tags, then assume it passing `session_tags`. Answers the session's access key id and
/// the ARN `sts:GetCallerIdentity` reports for it, which a refusal must name.
async fn tagged_session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    document: &str,
    role_tags: &[(&str, &str)],
    session_tags: &[(&str, &str)],
) -> (String, String) {
    let trust = tagging_trust_policy();
    let (status, created) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", &trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be created, got {status} {created}"
    );
    let (status, put) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", "what-the-role-may-do"),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role's policy must be stored, got {status} {put}"
    );
    if !role_tags.is_empty() {
        let mut params: Vec<(String, String)> =
            vec![("RoleName".to_string(), role_name.to_string())];
        for (position, (key, value)) in role_tags.iter().enumerate() {
            let member = position + 1;
            params.push((format!("Tags.member.{member}.Key"), (*key).to_string()));
            params.push((format!("Tags.member.{member}.Value"), (*value).to_string()));
        }
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let (status, tagged) = iam(router, "TagRole", &borrowed).await;
        assert_eq!(
            status, 200,
            "case {case:?}: TagRole must store {role_tags:?}, got {status} {tagged}"
        );
    }
    let role_arn = format!("arn:aws:iam::{ACCOUNT_ID}:role/{role_name}");
    let session_name = format!("{role_name}-session");
    let mut params: Vec<(String, String)> = vec![
        ("RoleArn".to_string(), role_arn),
        ("RoleSessionName".to_string(), session_name),
    ];
    for (position, (key, value)) in session_tags.iter().enumerate() {
        let member = position + 1;
        params.push((format!("Tags.member.{member}.Key"), (*key).to_string()));
        params.push((format!("Tags.member.{member}.Value"), (*value).to_string()));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let (status, assumed) = sts(router, "AssumeRole", &borrowed).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be assumable with its session tags, got {status} {assumed}"
    );
    (
        element(case, &assumed, "AccessKeyId"),
        element(case, &assumed, "Arn"),
    )
}

/// What a row expects of each read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// HTTP 200: the principal's tags satisfy the clause the grant is gated on.
    Served,
    /// HTTP 403 `AccessDenied`: they do not, so no document in force allows the call.
    NoGrant,
}

/// Drive `read` signed by `akid` and assert what `expected` requires of it — and, when it is
/// refused, that the refusal carries this service's code and names the principal, the action
/// and the rule that withheld the grant.
async fn assert_read(
    router: &MultiServiceRouter,
    case: &str,
    akid: &str,
    principal: &str,
    read: &str,
    expected: Expect,
) {
    let members: Vec<(String, String)> = match read {
        "DescribeStacks" => Vec::new(),
        _ => vec![member("StackStatusFilter.member.1", "CREATE_COMPLETE")],
    };
    let (status, body) = call_as(router, akid, read, &members).await;
    match expected {
        Expect::Served => assert_eq!(
            status, 200,
            "case {case:?} / {read}: expected the call to be served, got {status} {body}"
        ),
        Expect::NoGrant => {
            assert_eq!(
                status, ACCESS_DENIED_STATUS,
                "case {case:?} / {read}: expected HTTP {ACCESS_DENIED_STATUS}, got {status} {body}"
            );
            let (code, message) = refusal(&body);
            assert_eq!(
                code, ACCESS_DENIED,
                "case {case:?} / {read}: expected {ACCESS_DENIED}, got {code:?} {message:?}"
            );
            let action = format!("cloudformation:{read}");
            let reason = ::service_common::iam_authorization::no_identity_policy_allows(&action);
            assert!(
                message.contains(principal) && message.contains(&action) && message.contains(&reason),
                "case {case:?} / {read}: expected a refusal naming {principal}, {action} and \
                 {reason:?}, got {message:?}"
            );
        }
    }
}

/// One row: the clause the role's grant is gated on, the tags the role carries, the tags the
/// session carries, and what the reads then answer.
struct Row {
    case: &'static str,
    role: &'static str,
    condition: serde_json::Value,
    role_tags: Vec<(&'static str, &'static str)>,
    session_tags: Vec<(&'static str, &'static str)>,
    expect: Expect,
}

/// RULE: a grant gated on `aws:PrincipalTag/<key>` is decided from the tags the calling
/// principal carries — the session's and the role's own, the session's winning where both name
/// one key — so the call is served exactly when those tags satisfy the clause, and refused
/// with HTTP 403 `AccessDenied` when they do not.
#[tokio::test]
async fn a_grant_gated_on_a_principal_tag_is_decided_from_the_principals_tags() {
    let rows = vec![
        Row {
            case: "the session carries the tag the grant requires",
            role: "cfn-tag-matched-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::Served,
        },
        Row {
            case: "the session carries another value for it",
            role: "cfn-tag-mismatched-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, "Finance")],
            expect: Expect::NoGrant,
        },
        Row {
            case: "the principal carries no tag at all",
            role: "cfn-tag-absent-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: Vec::new(),
            session_tags: Vec::new(),
            expect: Expect::NoGrant,
        },
        Row {
            case: "the clause compares the tag under a wildcard",
            role: "cfn-tag-wildcard-role",
            condition: tag_clause("StringLike", "Eng*"),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::Served,
        },
        Row {
            case: "the grant holds only while the tag is absent, and it is",
            role: "cfn-tag-null-absent-role",
            condition: tag_clause("Null", "true"),
            role_tags: Vec::new(),
            session_tags: Vec::new(),
            expect: Expect::Served,
        },
        Row {
            case: "that same grant with the tag present",
            role: "cfn-tag-null-present-role",
            condition: tag_clause("Null", "true"),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::NoGrant,
        },
        Row {
            case: "the ROLE carries the tag and the session passes none",
            role: "cfn-role-tagged-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            session_tags: Vec::new(),
            expect: Expect::Served,
        },
        Row {
            case: "the session overrides the role's value",
            role: "cfn-session-overrides-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: vec![(DEPARTMENT_KEY, "Finance")],
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::Served,
        },
        Row {
            case: "the session overrides it the other way",
            role: "cfn-session-withdraws-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            session_tags: vec![(DEPARTMENT_KEY, "Finance")],
            expect: Expect::NoGrant,
        },
    ];

    let router = emulator();
    for row in &rows {
        let (akid, principal) = tagged_session_of(
            &router,
            row.case,
            row.role,
            &gated_grant(row.condition.clone()),
            &row.role_tags,
            &row.session_tags,
        )
        .await;
        for read in READS {
            assert_read(&router, row.case, &akid, &principal, read, row.expect).await;
        }
    }
}
