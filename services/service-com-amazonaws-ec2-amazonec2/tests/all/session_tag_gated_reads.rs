// SPDX-License-Identifier: CC0-1.0

//! What the SESSION TAGS an `sts:AssumeRole` attached to a credential do to the EC2 reads
//! that credential drives — the ABAC half of this service's authorization gate, driven end
//! to end over the wire it speaks (`ec2Query`), with the role, its documents and the tagged
//! session held by the IAM and STS services mounted on the SAME engine, so the tags under
//! test are the ones `sts:AssumeRole` recorded and the documents are the ones
//! `iam:PutRolePolicy` stored.
//!
//! THE RULE UNDER TEST: EC2 decides every request in the condition context its CREDENTIAL
//! publishes as well as the one the request carries, and the tags of the calling principal
//! are part of it: `aws:PrincipalTag/<key>` holds the value the session carries under that
//! tag key ("the tag attached to the principal making the request", AWS General Reference,
//! *Global condition context keys*), which for an assumed-role session is what its
//! `AssumeRole$Tags` passed. For a session this emulator holds, that set is known in FULL,
//! so a clause over a tag key the session does not carry is decided as absent — an
//! `…Not…` comparison and `Null` asserting absence hold, their positive siblings do not —
//! rather than left undecided. A grant gated on such a clause therefore serves the request
//! (HTTP 200) exactly when the session's own tags satisfy it, and otherwise the request is
//! refused with HTTP 403 `UnauthorizedOperation`; a `Deny` gated on one refuses exactly
//! when the tags trip it.
//!
//! The rows span what the rule generalises over: which comparison the clause names
//! (equality, a wildcard, a negated comparison, the existence operator), whether the
//! session carries the key at all, carries another value for it, or carries it beside other
//! tags, which EFFECT the gated statement states, and — in the last test — which kind of
//! credential presented the request. The four reads of
//! [`super::account_wide_read_authorization::READS`] are driven for every row, because the
//! context a decision is taken in is a fact about the credential and not about the
//! operation.
//!
//! The emulator, the refusal wording and the assertion of one read are this crate's one
//! harness ([`super::account_wide_read_authorization`]); only minting a TAGGED session is
//! new here, which is what this suite adds.

use smithy_server_runtime::MultiServiceRouter;

use super::account_wide_read_authorization::{
    ACCOUNT_KEY_ID, Expect, READS, STS_API_VERSION, account, assert_read, call_as, ec2_as,
    element, emulator, iam_call, statement,
};

/// The tag key the rows gate a grant on, and the value that satisfies it: the pair a client
/// passes as `Tags` when it assumes a role whose grants are written over its own tags.
const DEPARTMENT_KEY: &str = "Department";

/// See [`DEPARTMENT_KEY`].
const DEPARTMENT_VALUE: &str = "Engineering";

/// The condition key family a principal's own tags answer, as IAM publishes it — written
/// out here rather than imported so the suite states the spelling a policy author uses.
fn principal_tag_key(tag_key: &str) -> String {
    format!("aws:PrincipalTag/{tag_key}")
}

/// A trust policy admitting the account's own principals to assume the role AND to tag the
/// session they mint: "an administrator must grant you the permissions necessary to pass
/// session tags" (`AssumeRole`), so a role whose grants are gated on session tags has to
/// trust `sts:TagSession` beside `sts:AssumeRole`.
fn tagging_trust_policy() -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{}:root"}},"Action":["sts:AssumeRole","sts:TagSession"]}}]}}"#,
        account()
    )
}

/// A one-statement identity-based document: `effect` on `action` over every resource, under
/// the condition clause `condition` (an operator-keyed JSON object).
fn conditioned(effect: &str, action: &str, condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{action}","Resource":"*","Condition":{condition}}}]}}"#
    )
}

/// A condition clause comparing the principal's tag `tag_key` to `value` under `operator`.
fn tag_clause(operator: &str, tag_key: &str, value: &str) -> String {
    format!(
        r#"{{"{operator}":{{"{}":"{value}"}}}}"#,
        principal_tag_key(tag_key)
    )
}

/// Create the role `role_name`, trusting the account to assume AND tag it, with `inline`
/// documents put on it; then assume it passing `tags` as the session's tags. Answers the
/// session's access key id and the ARN `sts:GetCallerIdentity` reports for it, which a
/// refusal must name.
async fn tagged_session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    inline: &[(&'static str, String)],
    tags: &[(&str, &str)],
) -> (String, String) {
    role_tagged_session_of(router, case, role_name, inline, &[], tags).await
}

/// [`tagged_session_of`] with `role_tags` put on the ROLE itself before the session is
/// minted, so the principal carries tags of its own beside the session's.
async fn role_tagged_session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    inline: &[(&'static str, String)],
    role_tags: &[(&str, &str)],
    tags: &[(&str, &str)],
) -> (String, String) {
    let trust = tagging_trust_policy();
    let (status, created) = iam_call(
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
    for (policy_name, document) in inline {
        let (status, put) = iam_call(
            router,
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", policy_name),
                ("PolicyDocument", document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the inline policy {policy_name:?} must be stored, got {status} {put}"
        );
    }
    if !role_tags.is_empty() {
        tag_entity(router, case, "TagRole", "RoleName", role_name, role_tags).await;
    }
    let role_arn = format!("arn:aws:iam::{}:role/{role_name}", account());
    let session_name = format!("{role_name}-session");
    let mut params: Vec<(String, String)> = vec![
        ("RoleArn".to_string(), role_arn),
        ("RoleSessionName".to_string(), session_name),
    ];
    for (position, (key, value)) in tags.iter().enumerate() {
        let member = position + 1;
        params.push((format!("Tags.member.{member}.Key"), (*key).to_string()));
        params.push((format!("Tags.member.{member}.Value"), (*value).to_string()));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let (status, assumed) = call_as(
        router,
        "sts",
        STS_API_VERSION,
        ACCOUNT_KEY_ID,
        "AssumeRole",
        &borrowed,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be assumable with its session tags, got {status} {assumed}"
    );
    (
        element(case, &assumed, "AccessKeyId"),
        element(case, &assumed, "Arn"),
    )
}

/// One row: the documents in force on the role, the tags the session carries, and what each
/// of the four reads must then answer.
struct Row {
    case: &'static str,
    role: &'static str,
    inline: Vec<(&'static str, String)>,
    /// The `Tags` the `AssumeRole` passes, in that order.
    tags: Vec<(&'static str, &'static str)>,
    expect: Expect,
}

/// Put `tags` on the IAM entity `entity_name` through `call` (`TagRole` or `TagUser`), the
/// calls whose stored tags the principal carries of its own.
async fn tag_entity(
    router: &MultiServiceRouter,
    case: &str,
    call: &str,
    name_member: &str,
    entity_name: &str,
    tags: &[(&str, &str)],
) {
    let mut params: Vec<(String, String)> =
        vec![(name_member.to_string(), entity_name.to_string())];
    for (position, (key, value)) in tags.iter().enumerate() {
        let member = position + 1;
        params.push((format!("Tags.member.{member}.Key"), (*key).to_string()));
        params.push((format!("Tags.member.{member}.Value"), (*value).to_string()));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let (status, tagged) = iam_call(router, call, &borrowed).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {call} must store {tags:?}, got {status} {tagged}"
    );
}

/// RULE: a grant gated on `aws:PrincipalTag/<key>` is decided from the tags the calling
/// session carries — it serves the read when the session's own tags satisfy the clause and
/// withholds the grant when they do not, including when the session carries no value for
/// the key at all, which for a session whose tag set is known is decided as absent rather
/// than left undecided.
#[tokio::test]
async fn a_grant_gated_on_a_session_tag_is_decided_from_the_sessions_tags() {
    let matches_department = tag_clause("StringEquals", DEPARTMENT_KEY, DEPARTMENT_VALUE);
    let rows = vec![
        Row {
            case: "the session carries the tag the grant requires",
            role: "tagged-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned("Allow", "ec2:Describe*", &matches_department),
            )],
            tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::Served,
        },
        Row {
            case: "the session carries another value for that tag",
            role: "other-value-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned("Allow", "ec2:Describe*", &matches_department),
            )],
            tags: vec![(DEPARTMENT_KEY, "Finance")],
            expect: Expect::NoAllow,
        },
        Row {
            case: "the session carries no tag at all",
            role: "untagged-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned("Allow", "ec2:Describe*", &matches_department),
            )],
            tags: Vec::new(),
            expect: Expect::NoAllow,
        },
        Row {
            case: "the session carries that value under another tag key",
            role: "other-key-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned("Allow", "ec2:Describe*", &matches_department),
            )],
            tags: vec![("Team", DEPARTMENT_VALUE)],
            expect: Expect::NoAllow,
        },
        Row {
            case: "the grant compares the tag under a wildcard",
            role: "wildcard-tag-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned(
                    "Allow",
                    "ec2:Describe*",
                    &tag_clause("StringLike", DEPARTMENT_KEY, "Eng*"),
                ),
            )],
            tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::Served,
        },
        Row {
            case: "the session carries the gating tag beside others",
            role: "many-tags-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned("Allow", "ec2:Describe*", &matches_department),
            )],
            tags: vec![
                ("Tenant", "acme"),
                (DEPARTMENT_KEY, DEPARTMENT_VALUE),
                ("Owner", "platform"),
            ],
            expect: Expect::Served,
        },
        Row {
            case: "the grant holds only while the tag is ABSENT, and it is",
            role: "absent-tag-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned(
                    "Allow",
                    "ec2:Describe*",
                    &tag_clause("Null", DEPARTMENT_KEY, "true"),
                ),
            )],
            tags: Vec::new(),
            expect: Expect::Served,
        },
        Row {
            case: "that same grant with the tag present",
            role: "present-tag-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned(
                    "Allow",
                    "ec2:Describe*",
                    &tag_clause("Null", DEPARTMENT_KEY, "true"),
                ),
            )],
            tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::NoAllow,
        },
        Row {
            case: "a negated comparison, which the absent tag satisfies",
            role: "negated-tag-lookup-role",
            inline: vec![(
                "gated-describes",
                conditioned(
                    "Allow",
                    "ec2:Describe*",
                    &tag_clause("StringNotEquals", DEPARTMENT_KEY, "Finance"),
                ),
            )],
            tags: Vec::new(),
            expect: Expect::Served,
        },
        Row {
            case: "a deny gated on the tag the session carries",
            role: "tag-denied-lookup-role",
            inline: vec![
                ("allow-describes", statement("Allow", "ec2:Describe*", "*")),
                (
                    "deny-outside-the-department",
                    conditioned(
                        "Deny",
                        "ec2:Describe*",
                        &tag_clause("StringNotEquals", DEPARTMENT_KEY, DEPARTMENT_VALUE),
                    ),
                ),
            ],
            tags: vec![(DEPARTMENT_KEY, "Finance")],
            expect: Expect::ExplicitDeny,
        },
        Row {
            case: "that same deny, which the session's tag does not trip",
            role: "tag-permitted-lookup-role",
            inline: vec![
                ("allow-describes", statement("Allow", "ec2:Describe*", "*")),
                (
                    "deny-outside-the-department",
                    conditioned(
                        "Deny",
                        "ec2:Describe*",
                        &tag_clause("StringNotEquals", DEPARTMENT_KEY, DEPARTMENT_VALUE),
                    ),
                ),
            ],
            tags: vec![(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            expect: Expect::Served,
        },
    ];

    let router = emulator();
    for row in &rows {
        let (akid, principal) =
            tagged_session_of(&router, row.case, row.role, &row.inline, &row.tags).await;
        for read in READS {
            assert_read(&router, row.case, &akid, &principal, read, row.expect).await;
        }
    }
}

/// RULE: a decision the session's tags unlock is taken BEFORE the handler, so the served
/// read is the service's own answer — the estate the account holds is reported to the tagged
/// session exactly as it is to the credential that seeded it, and nothing of it reaches the
/// session whose tags withhold the grant.
#[tokio::test]
async fn the_read_a_session_tag_unlocks_reports_the_accounts_own_estate() {
    let router = emulator();
    let case = "a VPC the account holds";
    let (status, created) = ec2_as(
        &router,
        ACCOUNT_KEY_ID,
        "CreateVpc",
        &[("CidrBlock", "10.77.0.0/16")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the VPC must be created, got {status} {created}"
    );
    let vpc_id = element(case, &created, "vpcId");

    let gated = vec![(
        "gated-describes",
        conditioned(
            "Allow",
            "ec2:Describe*",
            &tag_clause("StringEquals", DEPARTMENT_KEY, DEPARTMENT_VALUE),
        ),
    )];
    let (permitted, _) = tagged_session_of(
        &router,
        "the tagged session",
        "estate-tagged-role",
        &gated,
        &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
    )
    .await;
    let (status, reported) = ec2_as(&router, &permitted, "DescribeVpcs", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the tagged session's read must be served, got {status} {reported}"
    );
    assert!(
        reported.contains(&vpc_id),
        "case {case:?}: expected {vpc_id} to be reported to the tagged session, got {reported}"
    );

    let (refused_key, _) = tagged_session_of(
        &router,
        "the untagged session",
        "estate-untagged-role",
        &gated,
        &[],
    )
    .await;
    let (status, refused) = ec2_as(&router, &refused_key, "DescribeVpcs", &[]).await;
    assert_eq!(
        status, 403,
        "case {case:?}: the untagged session's read must be refused, got {status} {refused}"
    );
    assert!(
        !refused.contains(&vpc_id),
        "case {case:?}: a refused read discloses no VPC of the account, got {refused}"
    );
}

/// RULE: the tags a decision is taken over are the CALLING principal's, so a credential that
/// belongs to no tagged session and whose identity carries no tags of its own holds no value
/// for the family, and a grant gated on one of its members never holds — while the same
/// role's session, tagged as the clause requires, is served.
#[tokio::test]
async fn an_untagged_credential_never_satisfies_a_tag_gated_grant() {
    let router = emulator();
    let gated = vec![(
        "gated-describes",
        conditioned(
            "Allow",
            "ec2:Describe*",
            &tag_clause("StringEquals", DEPARTMENT_KEY, DEPARTMENT_VALUE),
        ),
    )];

    // An IAM user's long-term access key: it belongs to no session, so nothing tagged it.
    let case = "an IAM user's long-term key";
    let (status, created) = iam_call(&router, "CreateUser", &[("UserName", "tag-gated-user")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user must be created, got {status} {created}"
    );
    let user_arn = element(case, &created, "Arn");
    let (status, put) = iam_call(
        &router,
        "PutUserPolicy",
        &[
            ("UserName", "tag-gated-user"),
            ("PolicyName", gated[0].0),
            ("PolicyDocument", &gated[0].1),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user's policy must be stored, got {status} {put}"
    );
    let (status, minted) = iam_call(
        &router,
        "CreateAccessKey",
        &[("UserName", "tag-gated-user")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the access key must be minted, got {status} {minted}"
    );
    let user_key = element(case, &minted, "AccessKeyId");
    for read in READS {
        assert_read(
            &router,
            case,
            &user_key,
            &user_arn,
            read,
            Expect::NoAllow,
        )
        .await;
    }

    // The same document on a role, read by a session tagged as the clause requires.
    let (akid, principal) = tagged_session_of(
        &router,
        "the same grant on a tagged session",
        "tag-gated-role",
        &gated,
        &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
    )
    .await;
    for read in READS {
        assert_read(
            &router,
            "the same grant on a tagged session",
            &akid,
            &principal,
            read,
            Expect::Served,
        )
        .await;
    }
}

/// One row of the table below: the case, the role the row mints, the tags the ROLE carries,
/// the tags the SESSION carries, and what the four reads then answer.
type PrincipalTagRow<'a> = (
    &'a str,
    &'a str,
    &'a [(&'a str, &'a str)],
    &'a [(&'a str, &'a str)],
    Expect,
);

/// RULE: the principal of an assumed-role session holds the ROLE's own tags as well as the
/// session's, and an IAM user holds its own, so `aws:PrincipalTag/<key>` answers from that
/// whole set — with the SESSION's value in force where both name one tag key, a tag key
/// being read without case ("tag key-value pairs are not case sensitive, but case is
/// preserved", `AssumeRoleRequest$Tags`).
#[tokio::test]
async fn the_principals_own_tags_decide_the_grant_beside_the_sessions() {
    let gated = vec![(
        "gated-describes",
        conditioned(
            "Allow",
            "ec2:Describe*",
            &tag_clause("StringEquals", DEPARTMENT_KEY, DEPARTMENT_VALUE),
        ),
    )];
    // (case, the role's own tags, the session's tags, what the reads answer)
    let rows: &[PrincipalTagRow<'_>] = &[
        (
            "the role carries the tag and the session passes none",
            "role-tagged-role",
            &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            &[],
            Expect::Served,
        ),
        (
            "the role carries another value for it",
            "role-mistagged-role",
            &[(DEPARTMENT_KEY, "Finance")],
            &[],
            Expect::NoAllow,
        ),
        (
            "the session overrides the role's value",
            "session-overrides-role",
            &[(DEPARTMENT_KEY, "Finance")],
            &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            Expect::Served,
        ),
        (
            "the session overrides it the other way",
            "session-withdraws-role",
            &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            &[(DEPARTMENT_KEY, "Finance")],
            Expect::NoAllow,
        ),
        (
            "the session overrides a key the role spelled in another case",
            "session-overrides-case-role",
            &[("department", "Finance")],
            &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            Expect::Served,
        ),
        (
            "the role carries the tag beside others",
            "role-many-tags-role",
            &[("Tenant", "acme"), (DEPARTMENT_KEY, DEPARTMENT_VALUE)],
            &[("Owner", "platform")],
            Expect::Served,
        ),
    ];

    let router = emulator();
    for (case, role, role_tags, session_tags, expect) in rows {
        let (akid, principal) =
            role_tagged_session_of(&router, case, role, &gated, role_tags, session_tags).await;
        for read in READS {
            assert_read(&router, case, &akid, &principal, read, *expect).await;
        }
    }

    // An IAM user's long-term key carries the USER's own tags.
    let case = "an IAM user tagged as the grant requires";
    let (status, created) = iam_call(&router, "CreateUser", &[("UserName", "tagged-user")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user must be created, got {status} {created}"
    );
    let user_arn = element(case, &created, "Arn");
    tag_entity(
        &router,
        case,
        "TagUser",
        "UserName",
        "tagged-user",
        &[(DEPARTMENT_KEY, DEPARTMENT_VALUE)],
    )
    .await;
    let (status, put) = iam_call(
        &router,
        "PutUserPolicy",
        &[
            ("UserName", "tagged-user"),
            ("PolicyName", gated[0].0),
            ("PolicyDocument", &gated[0].1),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user's policy must be stored, got {status} {put}"
    );
    let (status, minted) =
        iam_call(&router, "CreateAccessKey", &[("UserName", "tagged-user")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the access key must be minted, got {status} {minted}"
    );
    let user_key = element(case, &minted, "AccessKeyId");
    for read in READS {
        assert_read(&router, case, &user_key, &user_arn, read, Expect::Served).await;
    }
}
