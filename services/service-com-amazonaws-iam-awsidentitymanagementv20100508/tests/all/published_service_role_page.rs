// SPDX-License-Identifier: CC0-1.0

//! The `/service-role/` page of AWS's own managed-policy catalog, read through
//! `ListPolicies` and `GetPolicy`.
//!
//! THE RULE UNDER TEST: for an ARN in AWS's own managed-policy namespace
//! (`arn:aws:iam::aws:policy<path><name>`) the `PolicyId`, `DefaultVersionId`, `CreateDate`
//! and `UpdateDate` a reader reports are that ARN's PUBLISHED values — global facts of AWS's
//! catalog, the same for the same ARN in every account — and the members an enumeration of a
//! path prefix projects are the policies AWS publishes under that prefix. So a published
//! value this project has read is carried for the ARN rather than stood in for, a policy AWS
//! publishes under the prefix is enumerable and resolvable rather than reported as missing,
//! and the single read and the enumeration tell one story about each member.
//!
//! The rows are a TABLE differing along what the rule generalises over: which of the four
//! members the row is about, whether the policy has been revised since it was published
//! (so whether its two instants are one instant), how far past `v1` AWS has carried it, and
//! the projection the value is read through (`GetPolicy` and the paged enumeration, which
//! must agree). The membership rows span the four families of policy this page carries whose
//! publication under it this project has read.
//!
//! What the sibling suites own and this one does not repeat: the form of an id and the
//! catalog's internal consistency (`tests/all/aws_managed_policy_catalog.rs`), that the data
//! is one constant per ARN across Regions and instances
//! (`tests/all/published_catalog_constants.rs`), and the other three families' revision data
//! (`tests/all/published_catalog_revision_data.rs`).
//!
//! The awsQuery harness (`router`, `call`, `element`, `elements`, `error_code`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use ::std::collections::{BTreeMap, BTreeSet};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::published_policy_families::walk_policies;
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The path AWS files the service roles of its own services' grants under.
const PAGE: &str = "/service-role/";

/// A trust policy the fixture role needs to exist. It is a resource-based policy, so it puts
/// no service in the role's reach.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The page size every walk below pages at, small enough that the walk really pages.
const PAGE_SIZE: &str = "7";

/// Members of the `/service-role/` page written out literally: `(policy_name, member, value)`.
///
/// SOURCE: the published catalog as the recorded AWS `ListPolicies` answer for this page
/// carries it. The rows span all four members, a policy revised twelve times over and one
/// still at its first version (whose two instants are therefore one instant), and policies
/// published a decade apart.
const PUBLISHED_MEMBERS: &[(&str, &str, &str)] = &[
    ("AWSCodeDeployRole", "DefaultVersionId", "v12"),
    ("AWSCodeDeployRole", "UpdateDate", "2026-09-10T10:17:08Z"),
    ("AWSIoTLogging", "CreateDate", "2015-10-08T15:17:25Z"),
    ("AWSIoTLogging", "UpdateDate", "2015-10-08T15:17:25Z"),
    ("AWSIoTRuleActions", "CreateDate", "2015-10-08T15:14:51Z"),
    ("AWSIoTRuleActions", "PolicyId", "ANPAJEZ6FS7BUZVUHMOKY"),
    (
        "AmazonEC2ContainerServiceRole",
        "UpdateDate",
        "2016-08-11T13:08:01Z",
    ),
    ("AmazonEC2RoleforSSM", "DefaultVersionId", "v8"),
    ("AmazonEC2RoleforSSM", "UpdateDate", "2019-01-24T19:20:51Z"),
    (
        "VMImportExportRoleForAWSConnector",
        "PolicyId",
        "ANPAJFLQOOJ6F5XNX4LAW",
    ),
];

/// Policies AWS publishes under this page that an enumeration of it must report.
///
/// SOURCE: the recorded AWS `ListPolicies` answer for this page, which carries each of these
/// ARNs and none of [`UNPUBLISHED_UNDER_PAGE`]. They span five families AWS files here — a
/// service's channel grants, its appliance and service roles, and the per-component grants of
/// its migration and disaster-recovery agents — so the rows differ in family and not only in
/// name, and they include both a policy AWS publishes beside a `_v2` successor and the
/// successor itself.
const PUBLISHED_UNDER_PAGE: &[&str] = &[
    "AIDevOpsChannelAccessPolicy",
    "AIDevOpsConstellationAccessPolicy",
    "AWSAppRunnerServicePolicyForECRAccess",
    "AWSApplicationMigrationAgentPolicy_v2",
    "AWSApplicationMigrationConversionServerPolicy",
    "AWSApplicationMigrationFSxProxyPolicy",
    "AWSApplicationMigrationFSxProxyVPCPolicy",
    "AWSApplicationMigrationMGHAccess",
    "AWSApplicationMigrationReplicationServerPolicy",
    "AWSElasticDisasterRecoveryAgentPolicy",
    "AWSElasticDisasterRecoveryConversionServerPolicy",
    "AWSElasticDisasterRecoveryCrossAccountReplicationPolicy",
    "AWSElasticDisasterRecoveryEc2InstancePolicy",
    "AWSElasticDisasterRecoveryFailbackPolicy",
    "AWSElasticDisasterRecoveryNetworkReplicationPolicy",
    "AWSElasticDisasterRecoveryRecoveryInstancePolicy",
    "AWSElasticDisasterRecoveryReplicationServerPolicy",
    "AWSElasticDisasterRecoveryStagingAccountPolicy",
    "AWSElasticDisasterRecoveryStagingAccountPolicy_v2",
    "AWSPanoramaApplianceRolePolicy",
    "AWSPanoramaApplianceServiceRolePolicy",
    "AWSPanoramaGreengrassGroupRolePolicy",
    "AWSPanoramaSageMakerRolePolicy",
    "AWSPanoramaServiceRolePolicy",
];

/// Names of this page's SHAPE that AWS publishes nothing under, so no read of them resolves.
///
/// Each spells a value `policyNameType` admits (1..128 characters of `^[\w+=,.@-]+$`), so
/// what the refusal is about is the catalog's reach rather than the input's form. The first
/// row is the name a carried `_v2` entry supersedes, which the recorded page does not carry:
/// a name AWS no longer publishes resolves to nothing, like one it never did.
const UNPUBLISHED_UNDER_PAGE: &[&str] = &[
    "AWSApplicationMigrationAgentPolicy",
    "AWSElasticDisasterRecoveryAgent",
    "AWSPanoramaApplianceServiceRole",
];

/// The ARN AWS publishes a managed policy of this page under.
fn page_arn(policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{PAGE}{policy_name}")
}

/// What one member of `arn` reports through `GetPolicy`, which must resolve.
async fn read_member(router: &MultiServiceRouter, case: &str, arn: &str, member: &str) -> String {
    let (status, body) = call(router, "GetPolicy", &[("PolicyArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
    );
    element(&body, member)
}

/// The page as the paged enumeration projects it: one entry per ARN, carrying the four
/// published members the rule is about.
async fn enumerate_page(router: &MultiServiceRouter, case: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let params = [
        ("Scope", "AWS"),
        ("PathPrefix", PAGE),
        ("MaxItems", PAGE_SIZE),
    ];
    let arns = walk_policies(router, case, &params, "Arn").await;
    assert!(
        !arns.is_empty(),
        "case {case:?}: the page must enumerate at least one policy"
    );
    let mut page: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for member in ["PolicyId", "DefaultVersionId", "CreateDate", "UpdateDate"] {
        let values = walk_policies(router, case, &params, member).await;
        assert_eq!(
            values.len(),
            arns.len(),
            "case {case:?}: every member of the page carries {member}, got {} values for {} \
             ARNs",
            values.len(),
            arns.len()
        );
        for (arn, value) in arns.iter().zip(values) {
            page.entry(arn.clone())
                .or_default()
                .insert(member.to_string(), value);
        }
    }
    assert_eq!(
        page.len(),
        arns.len(),
        "case {case:?}: the page must report each ARN once, got {} distinct of {}",
        page.len(),
        arns.len()
    );
    page
}

/// RULE: each member of this page is the value AWS publishes for that ARN, and the single
/// read and the enumeration report the same value — two projections of one catalog entry.
#[tokio::test]
async fn published_service_role_members_are_the_values_aws_publishes() {
    let router = router();
    let page = enumerate_page(&router, "the page").await;

    for (policy_name, member, value) in PUBLISHED_MEMBERS {
        let arn = page_arn(policy_name);
        let case = format!("{arn} <{member}>");

        let read = read_member(&router, &case, &arn, member).await;
        assert_eq!(
            read, *value,
            "case {case:?}: expected the value AWS publishes, got {read:?}"
        );

        let reported = page
            .get(&arn)
            .and_then(|members| members.get(*member))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the page's enumeration must report this policy")
            });
        assert_eq!(
            reported, value,
            "case {case:?}: expected the enumeration to report the same published value, got \
             {reported:?}"
        );
    }
}

/// RULE's membership half: the page projects the catalog's `/service-role/` entries, each
/// once — so every policy AWS publishes under the page that this project has read is
/// discoverable by enumerating it.
#[tokio::test]
async fn the_page_enumerates_every_policy_published_under_it() {
    let router = router();
    let page = enumerate_page(&router, "the page").await;

    let carried: BTreeSet<String> = state::AWS_MANAGED_POLICIES
        .iter()
        .filter(|entry| entry.path == PAGE)
        .map(|entry| entry.arn())
        .collect();
    let listed: BTreeSet<String> = page.keys().cloned().collect();
    assert_eq!(
        listed, carried,
        "case the page: the enumeration must project exactly the catalog's {PAGE} entries"
    );

    for policy_name in PUBLISHED_UNDER_PAGE {
        let arn = page_arn(policy_name);
        assert!(
            listed.contains(&arn),
            "case {arn:?}: a policy AWS publishes under {PAGE} must be discoverable by \
             enumerating it"
        );
    }
}

/// RULE applied to every member of the page a client reaches by name: each one resolves for a
/// read, the version its `DefaultVersionId` names is served, and it can be put on an identity
/// and taken off again — while a name of the same shape AWS publishes nothing under resolves
/// to nothing, for the read and for the attachment alike.
#[tokio::test]
async fn every_policy_published_under_the_page_resolves_for_reads_and_attachments() {
    let router = router();
    let role = "ServiceRolePageRole";
    let (status, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreateRole must succeed, got {status}: {body}"
    );

    for policy_name in PUBLISHED_UNDER_PAGE {
        let arn = page_arn(policy_name);
        let case = arn.clone();
        let entry = state::aws_managed_policy(&arn).unwrap_or_else(|| {
            panic!("case {case:?}: the catalog must carry the policy AWS publishes under {PAGE}")
        });

        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must resolve a published policy, got {status}: {body}"
        );
        assert_eq!(
            (
                element(&body, "Arn"),
                element(&body, "Path"),
                element(&body, "PolicyId"),
                element(&body, "DefaultVersionId"),
            ),
            (
                arn.clone(),
                PAGE.to_string(),
                entry.policy_id.to_string(),
                entry.default_version_id.to_string(),
            ),
            "case {case:?}: the read must report this policy's own identity and publication \
             data, got {body}"
        );

        let (status, body) = call(
            &router,
            "GetPolicyVersion",
            &[
                ("PolicyArn", arn.as_str()),
                ("VersionId", entry.default_version_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the version DefaultVersionId names, \
             got {status}: {body}"
        );

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: AttachRolePolicy must take a published policy, got {status}: {body}"
        );
        let (status, body) = call(&router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
        assert!(
            (status, elements(&body, "PolicyArn").contains(&arn)) == (200, true),
            "case {case:?}: the attachment must be reported back, got {status}: {body}"
        );

        // Taking it off again leaves the role carrying none of the page, so the attachment
        // above was a stored one rather than an answer, and the next row starts clean.
        let (status, body) = call(
            &router,
            "DetachRolePolicy",
            &[("RoleName", role), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DetachRolePolicy must succeed, got {status}: {body}"
        );
        let (status, body) = call(&router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
        assert!(
            (status, elements(&body, "PolicyArn").contains(&arn)) == (200, false),
            "case {case:?}: the policy must be reported as released, got {status}: {body}"
        );
    }

    for policy_name in UNPUBLISHED_UNDER_PAGE {
        let arn = page_arn(policy_name);
        assert!(
            state::aws_managed_policy(&arn).is_none(),
            "case {arn:?}: the row must name no catalog entry"
        );
        for (action, params) in [
            ("GetPolicy", vec![("PolicyArn", arn.as_str())]),
            (
                "AttachRolePolicy",
                vec![("RoleName", role), ("PolicyArn", arn.as_str())],
            ),
        ] {
            let case = format!("{arn} through {action}");
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 404,
                "case {case:?}: an ARN AWS publishes no policy under names nothing, got \
                 {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "NoSuchEntity",
                "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
                error_code(&body)
            );
        }
    }
}
