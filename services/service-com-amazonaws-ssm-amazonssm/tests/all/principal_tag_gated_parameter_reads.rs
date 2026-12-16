// SPDX-License-Identifier: CC0-1.0

//! What the TAGS of the calling principal do to a Parameter Store read, end to end over the
//! wire this service speaks (`awsJson1_1`), with the role, its documents and the tagged
//! session held by the IAM and STS services mounted on the SAME engine — so the tags under
//! test are the ones `sts:AssumeRole` recorded and `iam:TagRole` stored, and the documents are
//! the ones `iam:PutRolePolicy` wrote.
//!
//! THE RULE UNDER TEST: this service decides a call in the condition context the CALLING
//! CREDENTIAL publishes, and the tags of the principal it speaks for are part of it:
//! `aws:PrincipalTag/<key>` holds "the tag attached to the principal making the request" (AWS
//! General Reference, *Global condition context keys*), which for an assumed-role session is
//! the `Tags` its `sts:AssumeRole` passed beside the tags the ROLE itself carries, the
//! session's value winning where both name one tag key. Where the account holds that tag set
//! in full, a clause over a tag key the principal does NOT carry is decided as absent — `Null`
//! asserting absence holds, a positive comparison does not — rather than left undecided. So a
//! grant gated on such a clause serves the read exactly when the principal's own tags satisfy
//! it, and otherwise the read is refused with this service's `AccessDeniedException` naming
//! the principal, the action, the resource and the rule that withheld the grant — and
//! discloses nothing of the parameter it was refused.
//!
//! The rows span what the rule generalises over: which comparison the clause names (equality,
//! a wildcard, a negated comparison, the existence operator), whether the principal carries
//! the key at all or carries another value for it, and whether the value comes from the
//! SESSION or from the ROLE.
//!
//! `document_read_and_parameter_write_authorization.rs` is the same gate's other dimension —
//! WHICH documents are in force and what their action and resource elements say — and this
//! suite adds the context those documents' conditions are decided in. The emulator, the
//! principal and the refusal wording are this crate's own harnesses
//! ([`crate::just_in_time_node_access`], [`crate::identity_refusal`]).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::identity_refusal::{not_authorized, ssm_action, Decided};
use crate::just_in_time_node_access::{call_as, emulator, query, xml_element, Principal};
use crate::parameter_store::{call, error_code, error_message, ACCOUNT, REGION};

/// The tag key the rows gate a grant on, and the value that satisfies it: the pair a client
/// passes as `Tags` when it assumes a role whose grants are written over its own tags.
const DEPARTMENT_KEY: &str = "Department";

/// See [`DEPARTMENT_KEY`].
const DEPARTMENT_VALUE: &str = "Engineering";

/// The parameter the rows read, and the value only a permitted caller sees.
const PARAMETER: &str = "/tagged/department-gated";
const PARAMETER_VALUE: &str = "only-for-a-tagged-session";

/// The error this service refuses an unauthorized call with ("The requester doesn't have
/// permissions to perform the requested operation") and the HTTP status it carries.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The operation the rows drive, and the action it is performed under.
const READ: &str = "GetParameter";

/// The ARN of the parameter the rows read: a hierarchical name keeps its whole path after the
/// `parameter` prefix (`Parameter$ARN`).
fn parameter_arn() -> String {
    format!("arn:aws:ssm:{REGION}:{ACCOUNT}:parameter{PARAMETER}")
}

/// Store the parameter the rows read, with the account's own credential — the caller the
/// decision cannot bound, so the seeding says nothing about the rows.
async fn seed_the_parameter(router: &MultiServiceRouter) {
    let (status, body) = call(
        router,
        "PutParameter",
        &json!({"Name": PARAMETER, "Value": PARAMETER_VALUE, "Type": "String"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "seeding {PARAMETER:?}: expected PutParameter to succeed, got {status} {body}"
    );
}

/// A one-statement grant of this service's reads, over every resource, under the condition
/// clause `condition` (an operator-keyed JSON object).
fn gated_grant(condition: &Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "ssm:*",
            "Resource": "*",
            "Condition": condition,
        }],
    })
    .to_string()
}

/// A condition clause comparing the principal's tag [`DEPARTMENT_KEY`] to `value` under
/// `operator`.
fn tag_clause(operator: &str, value: &str) -> Value {
    json!({operator: {format!("aws:PrincipalTag/{DEPARTMENT_KEY}"): value}})
}

/// Create the role `role_name` carrying `document` as its inline policy and `role_tags` as its
/// own tags, then assume it passing `session_tags` — the principal whose own tags decide the
/// read.
///
/// The trust policy admits `sts:TagSession` beside `sts:AssumeRole`, because "an administrator
/// must grant you the permissions necessary to pass session tags" (`AssumeRole`).
async fn tagged_session_of(
    router: &MultiServiceRouter,
    role_name: &str,
    document: &str,
    role_tags: &[(&str, &str)],
    session_tags: &[(&str, &str)],
) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": ["sts:AssumeRole", "sts:TagSession"],
        }],
    })
    .to_string();
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    if !role_tags.is_empty() {
        let tagged = tag_members(role_tags);
        let mut params: Vec<(&str, String)> = vec![("RoleName", role_name.to_string())];
        params.extend(tagged.iter().map(|(name, value)| (name.as_str(), value.clone())));
        query(router, "iam", "2010-05-08", "TagRole", &params).await;
    }
    let passed = tag_members(session_tags);
    let mut params: Vec<(&str, String)> = vec![
        ("RoleArn", format!("arn:aws:iam::{account}:role/{role_name}")),
        ("RoleSessionName", "tagged-probe".to_string()),
    ];
    params.extend(passed.iter().map(|(name, value)| (name.as_str(), value.clone())));
    let assumed = query(router, "sts", "2011-06-15", "AssumeRole", &params).await;
    Principal {
        access_key_id: xml_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
        arn: xml_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
    }
}

/// `tags` as the `Tags.member.<n>.Key` / `.Value` pairs an awsQuery request carries them in.
fn tag_members(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut members: Vec<(String, String)> = Vec::with_capacity(tags.len() * 2);
    for (position, (key, value)) in tags.iter().enumerate() {
        let at = position + 1;
        members.push((format!("Tags.member.{at}.Key"), (*key).to_string()));
        members.push((format!("Tags.member.{at}.Value"), (*value).to_string()));
    }
    members
}

/// One row: the clause the role's grant is gated on, the tags the role carries, the tags the
/// session carries, and what the rule says the read answers.
struct Row {
    case: &'static str,
    role: &'static str,
    condition: Value,
    role_tags: Vec<(&'static str, &'static str)>,
    session_tags: Vec<(&'static str, &'static str)>,
    expect: Decided,
}

/// RULE: a grant gated on `aws:PrincipalTag/<key>` is decided from the tags the calling
/// principal carries — the session's and the role's own, the session's winning where both name
/// one key — so the read is served exactly when those tags satisfy the clause, and otherwise
/// refused with `AccessDeniedException` and nothing of the parameter disclosed.
#[tokio::test]
async fn a_grant_gated_on_a_principal_tag_is_decided_from_the_principals_tags() {
    let rows = vec![
        Row {
            case: "the session carries the tag the grant requires",
            role: "ssm-tag-matched-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Decided::Served,
        },
        Row {
            case: "the session carries another value for it",
            role: "ssm-tag-mismatched-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, "Finance")],
            expect: Decided::NoGrant,
        },
        Row {
            case: "the principal carries no tag at all",
            role: "ssm-tag-absent-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: Vec::new(),
            session_tags: Vec::new(),
            expect: Decided::NoGrant,
        },
        Row {
            case: "the clause compares the tag under a wildcard",
            role: "ssm-tag-wildcard-role",
            condition: tag_clause("StringLike", "Eng*"),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Decided::Served,
        },
        Row {
            case: "a negated comparison, which the absent tag satisfies",
            role: "ssm-tag-negated-role",
            condition: tag_clause("StringNotEquals", "Finance"),
            role_tags: Vec::new(),
            session_tags: Vec::new(),
            expect: Decided::Served,
        },
        Row {
            case: "the grant holds only while the tag is absent, and it is",
            role: "ssm-tag-null-absent-role",
            condition: tag_clause("Null", "true"),
            role_tags: Vec::new(),
            session_tags: Vec::new(),
            expect: Decided::Served,
        },
        Row {
            case: "that same grant with the tag present",
            role: "ssm-tag-null-present-role",
            condition: tag_clause("Null", "true"),
            role_tags: Vec::new(),
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Decided::NoGrant,
        },
        Row {
            case: "the ROLE carries the tag and the session passes none",
            role: "ssm-role-tagged-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            session_tags: Vec::new(),
            expect: Decided::Served,
        },
        Row {
            case: "the session overrides the role's value",
            role: "ssm-session-overrides-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: vec![(DEPARTMENT_KEY, "Finance")],
            session_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Decided::Served,
        },
        Row {
            case: "the session overrides it the other way",
            role: "ssm-session-withdraws-role",
            condition: tag_clause("StringEquals", DEPARTMENT_VALUE),
            role_tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            session_tags: vec![(DEPARTMENT_KEY, "Finance")],
            expect: Decided::NoGrant,
        },
    ];

    let router = emulator();
    seed_the_parameter(&router).await;

    for row in &rows {
        let principal = tagged_session_of(
            &router,
            row.role,
            &gated_grant(&row.condition),
            &row.role_tags,
            &row.session_tags,
        )
        .await;
        let (status, body) = call_as(
            &router,
            &principal.access_key_id,
            REGION,
            READ,
            &json!({"Name": PARAMETER}),
        )
        .await;
        match row.expect {
            Decided::Served => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the read to be served, got {status} {body}",
                    row.case
                );
                assert_eq!(
                    body["Parameter"]["Value"].as_str(),
                    Some(PARAMETER_VALUE),
                    "case {:?}: expected the stored value, got {body}",
                    row.case
                );
            }
            refused => {
                assert_eq!(
                    status, ACCESS_DENIED_STATUS,
                    "case {:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {status} {body}",
                    row.case
                );
                assert_eq!(
                    error_code(&body),
                    ACCESS_DENIED,
                    "case {:?}: expected {ACCESS_DENIED}, got {body}",
                    row.case
                );
                assert_eq!(
                    error_message(&body),
                    not_authorized(
                        &principal.arn,
                        &ssm_action(READ),
                        &parameter_arn(),
                        refused
                    ),
                    "case {:?}: expected IAM's refusal wording, got {body}",
                    row.case
                );
                assert!(
                    !error_message(&body).contains(PARAMETER_VALUE),
                    "case {:?}: a refused read discloses no value, got {body}",
                    row.case
                );
            }
        }
    }
}
