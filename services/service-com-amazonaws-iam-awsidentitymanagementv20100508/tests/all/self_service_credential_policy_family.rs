// SPDX-License-Identifier: CC0-1.0

//! The self-service credential policies AWS publishes at the ACCOUNT ROOT, driven end to end
//! over the awsQuery wire.
//!
//! RULE: an `arn:aws:iam::aws:policy/<name>` ARN naming a policy AWS publishes at the account
//! root resolves to that policy — `GetPolicy` answers it at the path and under the friendly
//! name its ARN spells, and `AttachRolePolicy` attaches it so the identity's own listing
//! reports it — whether or not this project carries the policy's TEXT; only a root-path name
//! AWS publishes nothing under is the missing entity `NoSuchEntityException` names.
//!
//! Why it matters: self-service credential management is set up by attaching these policies to
//! the users (or to the role a template provisions) that manage their own credentials, so a
//! published root-path ARN answered as nonexistent stops that setup at its first grant and the
//! whole attach path is unusable for those ARNs.
//!
//! The rows are the family AWS publishes at the root for an IAM principal managing its own
//! credentials — its console password, its service-specific credentials and its SSH public
//! keys — and they differ along what the rule generalises over: the credential kind the grant
//! is about, the length and punctuation of the friendly name, whether the catalog carries the
//! policy's document, and the identity kind the attach addresses. SOURCE for every name: the
//! AWS Managed Policy Reference ("AWS managed policies", IAM User Guide), which publishes each
//! at the account root; the catalog (`state::AWS_MANAGED_POLICIES`) is asserted to agree.
//!
//! The awsQuery harness (router, call, element) is the one `tests/all/user_lifecycle.rs` owns.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, element, elements, error_code, router};

/// A trust policy with a single statement — a role has to exist for an attach to be about the
/// policy.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The friendly names AWS publishes at the account root for a principal managing its own
/// credentials: the console password, the service-specific credentials and the SSH public keys.
const SELF_SERVICE_POLICY_NAMES: &[&str] = &[
    "IAMSelfManageServiceSpecificCredentials",
    "IAMUserChangePassword",
    "IAMUserSSHKeys",
];

/// Root-path names AWS publishes NOTHING under, each a near miss of a row above — a singular
/// spelling, a name with the family's prefix dropped, and one carrying a suffix.
const UNPUBLISHED_POLICY_NAMES: &[&str] = &[
    "IAMSelfManageServiceSpecificCredential",
    "SelfManageServiceSpecificCredentials",
    "IAMUserSSHKeys2",
];

/// The ARN AWS publishes `policy_name` at the account root under.
fn root_arn(policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy/{policy_name}")
}

/// IAM's sentence for an attach addressed by an ARN it resolves no policy under, written out
/// here rather than read from the crate because the text is what a client branches on.
fn not_attachable(policy_arn: &str) -> String {
    format!("Policy {policy_arn} does not exist or is not attachable.")
}

/// Create a role, so every answer below is about the policy and never about the identity.
async fn given_role(router: &MultiServiceRouter, role_name: &str) {
    let (status, body) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: the fixture CreateRole must succeed, got {status}: {body}"
    );
}

/// The policy ARNs `ListAttachedRolePolicies` reports for `role_name`, sorted.
async fn attached_to_role(router: &MultiServiceRouter, role_name: &str) -> Vec<String> {
    let (status, body) = call(router, "ListAttachedRolePolicies", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: ListAttachedRolePolicies must answer 200, got {status}: {body}"
    );
    let mut reported = elements(&body, "PolicyArn");
    reported.sort();
    reported
}

/// RULE, the served half: every self-service policy AWS publishes at the account root reads
/// back through `GetPolicy` at that path and under that name, and attaches to a role, with the
/// attachment reported by the role's own listing.
#[tokio::test]
async fn every_published_self_service_policy_reads_back_and_attaches_to_a_role() {
    let router = router();
    given_role(&router, "self-service-reader").await;

    let mut expected: Vec<String> = Vec::new();
    for policy_name in SELF_SERVICE_POLICY_NAMES {
        let case = *policy_name;
        let arn = root_arn(policy_name);

        // The catalog is authoritative about WHERE AWS publishes the policy: the entry the ARN
        // resolves to must be the one filed at the account root under this name.
        let entry = state::aws_managed_policy(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish {arn:?}"));
        assert_eq!(
            entry.path, "/",
            "case {case:?}: expected the policy at the account root, got {:?}",
            entry.path
        );
        assert_eq!(
            entry.policy_name, *policy_name,
            "case {case:?}: expected the friendly name {policy_name:?}, got {:?}",
            entry.policy_name
        );

        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published policy must be readable, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Arn"),
            arn,
            "case {case:?}: the read must report the policy asked for, got {body}"
        );
        assert_eq!(
            element(&body, "PolicyName"),
            *policy_name,
            "case {case:?}: expected PolicyName {policy_name:?}, got {:?}",
            element(&body, "PolicyName")
        );
        assert_eq!(
            element(&body, "Path"),
            "/",
            "case {case:?}: expected the account root path, got {:?}",
            element(&body, "Path")
        );
        assert_eq!(
            element(&body, "DefaultVersionId"),
            entry.default_version_id,
            "case {case:?}: expected DefaultVersionId {:?}, got {:?}",
            entry.default_version_id,
            element(&body, "DefaultVersionId")
        );

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[
                ("RoleName", "self-service-reader"),
                ("PolicyArn", arn.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the ARN AWS publishes the policy at must attach, got {status}: {body}"
        );

        expected.push(arn.clone());
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            attached_to_role(&router, "self-service-reader").await,
            want,
            "case {case:?}: the role must carry every ARN attached so far, once each"
        );

        // The attach resolved to a policy, which is what the policy's own read now says.
        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the policy must still be readable, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "AttachmentCount"),
            "1",
            "case {case:?}: expected the one attachment just made, got {:?}",
            element(&body, "AttachmentCount")
        );
    }

    assert_eq!(
        expected.len(),
        SELF_SERVICE_POLICY_NAMES.len(),
        "every row of the family must be exercised"
    );
}

/// RULE, through the other identity entry points: what resolves the ARN is the namespace it
/// names rather than the kind of identity it is put on, so each policy of the family attaches
/// to a user and to a group as it does to a role.
#[tokio::test]
async fn every_published_self_service_policy_attaches_to_a_user_and_a_group() {
    let router = router();
    for (action, member, name) in [
        ("CreateUser", "UserName", "self-service-user"),
        ("CreateGroup", "GroupName", "self-service-group"),
    ] {
        let (status, body) = call(&router, action, &[(member, name)]).await;
        assert_eq!(
            status, 200,
            "the fixture {action} must succeed, got {status}: {body}"
        );
    }

    let mut expected: Vec<String> = Vec::new();
    for policy_name in SELF_SERVICE_POLICY_NAMES {
        let case = *policy_name;
        let arn = root_arn(policy_name);
        expected.push(arn.clone());

        let (status, body) = call(
            &router,
            "AttachUserPolicy",
            &[
                ("UserName", "self-service-user"),
                ("PolicyArn", arn.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published ARN must attach to a user, got {status}: {body}"
        );

        let (status, body) = call(
            &router,
            "AttachGroupPolicy",
            &[
                ("GroupName", "self-service-group"),
                ("PolicyArn", arn.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published ARN must attach to a group, got {status}: {body}"
        );
    }
    expected.sort();

    for (action, member, name) in [
        ("ListAttachedUserPolicies", "UserName", "self-service-user"),
        (
            "ListAttachedGroupPolicies",
            "GroupName",
            "self-service-group",
        ),
    ] {
        let (status, body) = call(&router, action, &[(member, name)]).await;
        assert_eq!(
            status, 200,
            "case {action:?}: the attachment listing must answer 200, got {status}: {body}"
        );
        let mut reported = elements(&body, "PolicyArn");
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {action:?}: the identity must carry every published policy of the family"
        );
    }
}

/// RULE, the refused half: a root-path name AWS publishes nothing under resolves to no policy,
/// so a read of it is the missing entity and an attach of it attaches nothing — which is what
/// keeps the served half from being read as "any name in AWS's namespace resolves".
#[tokio::test]
async fn a_root_path_name_aws_publishes_nothing_under_is_refused() {
    let router = router();
    given_role(&router, "self-service-refusals").await;

    for policy_name in UNPUBLISHED_POLICY_NAMES {
        let case = *policy_name;
        let arn = root_arn(policy_name);
        assert!(
            state::aws_managed_policy(&arn).is_none(),
            "case {case:?}: the row must resolve to no catalog entry, got {arn:?}"
        );

        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a name AWS publishes nothing under names no policy, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[
                ("RoleName", "self-service-refusals"),
                ("PolicyArn", arn.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: there is nothing to attach, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            not_attachable(&arn),
            "case {case:?}: expected {:?}, got {:?}",
            not_attachable(&arn),
            element(&body, "Message")
        );
    }

    assert!(
        attached_to_role(&router, "self-service-refusals")
            .await
            .is_empty(),
        "every attach was refused, so the role must carry nothing"
    );
}
