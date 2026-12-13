// SPDX-License-Identifier: CC0-1.0

//! The Region segment of an IPAM-family ARN, driven over the wire the service speaks
//! (`ec2Query`: an `application/x-www-form-urlencoded` POST answered with XML, README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! THE RULE: a resource of EC2's IPAM family is region-agnostic, so the EC2 ARN that names it
//! carries an EMPTY Region segment — `arn:aws:ec2::<account>:<resource type>/<id>` — and the
//! resource's home Region is reported in a Region member of its own instead. It holds for
//! every operation that reports such a resource, read or write, and however the call was
//! signed: the ARN is the resource's identity, so a describe, a create and a delete all spell
//! it the same way.
//!
//! The rows span what that generalises over: WHICH resource of the family the ARN names (the
//! IPAM, a scope, a pool, a policy, an internet registry association, an external resource
//! verification token and a resource discovery — the resource types are the ones this crate's
//! own ARN builder is defined on), and WHICH Region the call was signed for, which is also the
//! Region the IPAM is homed in. Nothing in a row is read off the code under test: the ARN each
//! case expects is written out here from the account id the emulator serves.
//!
//! Beside the ARN the row names, every OTHER IPAM-family ARN the same response carries (a
//! pool reports its scope's and its IPAM's) is held to the same rule, so a member no row names
//! cannot drift either.

use std::collections::BTreeSet;

use ec2::state::{
    RESOURCE_TYPE_IPAM, RESOURCE_TYPE_IPAM_EXTERNAL_RESOURCE_VERIFICATION_TOKEN,
    RESOURCE_TYPE_IPAM_INTERNET_REGISTRY_ASSOCIATION, RESOURCE_TYPE_IPAM_POLICY,
    RESOURCE_TYPE_IPAM_POOL, RESOURCE_TYPE_IPAM_RESOURCE_DISCOVERY, RESOURCE_TYPE_IPAM_SCOPE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, indexed};
use super::wire::{Param, document, param};

/// The Regions the table is driven over: each is the Region a row's calls are signed for, and
/// so the home Region of the IPAM everything in that row belongs to. A Region may never reach
/// an IPAM-family ARN, so a row whose Region differs from another's must still produce the
/// same ARN shape.
const REGIONS: &[&str] = &["us-east-1", "us-west-2", "eu-west-2", "ap-southeast-1"];

/// The partition and service every ARN under test carries, as the prefix an EC2 ARN starts
/// with.
const EC2_ARN_PREFIX: &str = "arn:aws:ec2";

/// One call of `action` signed for `region`, requiring success, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, region: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One member a response must carry.
fn required(case: &str, body: &str, name: &str) -> String {
    element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a <{name}> member, got body {body}"))
}

/// The Region and the resource portion of an EC2 ARN — `None` for a value that is no EC2 ARN
/// at all.
///
/// An ARN is `arn:<partition>:<service>:<region>:<account>:<resource>`, so the Region is the
/// fourth segment and the resource everything after the fifth.
fn ec2_arn_region_and_resource(arn: &str) -> Option<(&str, &str)> {
    let rest = arn.strip_prefix(EC2_ARN_PREFIX)?.strip_prefix(':')?;
    let (region, rest) = rest.split_once(':')?;
    let (_account, resource) = rest.split_once(':')?;
    Some((region, resource))
}

/// Whether `resource_type` names a resource of EC2's IPAM family — the resources whose ARNs
/// the rule under test is about.
fn is_ipam_family(resource_type: &str) -> bool {
    resource_type == RESOURCE_TYPE_IPAM || resource_type.starts_with("ipam-")
}

/// The ARN an IPAM-family resource of `resource_type` and `id` must carry, written out here
/// rather than built by the code under test: the EC2 ARN of this account with an EMPTY Region
/// segment.
fn expected_family_arn(resource_type: &str, id: &str) -> String {
    format!(
        "{EC2_ARN_PREFIX}::{account}:{resource_type}/{id}",
        account = engine::emulator_account_id()
    )
}

/// Hold one reported ARN to the rule: it names the resource it is supposed to name, in this
/// account, with no Region segment.
fn assert_family_arn(case: &str, resource_type: &str, id: &str, arn: &str) {
    let expected = expected_family_arn(resource_type, id);
    let reported_region = ec2_arn_region_and_resource(arn).map(|(region, _)| region);
    assert_eq!(
        arn, expected,
        "case {case:?}: expected the {resource_type} ARN {expected:?} with no Region segment, \
         got {arn:?} whose Region segment is {reported_region:?}"
    );
}

/// Hold every IPAM-family ARN `body` carries to the same rule, whichever member reported it.
///
/// Every element whose text is an EC2 ARN naming an IPAM-family resource is checked, so a
/// response that reports a related resource's ARN beside the one a row names (a pool reports
/// its scope's and its IPAM's) cannot carry a Region segment either.
fn assert_every_family_arn_in(case: &str, body: &str) {
    let parsed = document(case, body);
    let mut checked = 0usize;
    for node in parsed.descendants().filter(roxmltree::Node::is_element) {
        let Some(text) = node.text() else { continue };
        let Some((region, resource)) = ec2_arn_region_and_resource(text) else {
            continue;
        };
        let resource_type = resource.split('/').next().unwrap_or_default();
        if !is_ipam_family(resource_type) {
            continue;
        }
        checked += 1;
        assert!(
            region.is_empty(),
            "case {case:?}: expected the <{member}> ARN of the IPAM-family resource \
             {resource:?} to carry no Region segment, got {text:?} whose Region segment is \
             {region:?}",
            member = node.tag_name().name()
        );
    }
    assert!(
        checked > 0,
        "case {case:?}: expected the response to carry at least one IPAM-family ARN, got body \
         {body}"
    );
}

/// One IPAM-family resource a row created: what it is called in a failure message, the ARN
/// resource type that names its kind, the id the service minted and the ARN it reported.
struct Minted {
    label: &'static str,
    resource_type: &'static str,
    id: String,
    arn: String,
}

/// Create one resource of every kind of the IPAM family, signed for `region`, and answer each
/// one as the create reported it.
///
/// Each create's whole response is held to the rule as it is read, so the ARNs of the parent
/// resources a child reports are covered too.
async fn family(case: &str, router: &MultiServiceRouter, region: &str) -> Vec<Minted> {
    let mut minted: Vec<Minted> = Vec::new();

    let body = ok(case, router, region, "CreateIpam", &[]).await;
    assert_every_family_arn_in(case, &body);
    let ipam_id = required(case, &body, "ipamId");
    minted.push(Minted {
        label: "the IPAM itself",
        resource_type: RESOURCE_TYPE_IPAM,
        id: ipam_id.clone(),
        arn: required(case, &body, "ipamArn"),
    });

    let body = ok(
        case,
        router,
        region,
        "CreateIpamScope",
        &[param("IpamId", &ipam_id)],
    )
    .await;
    assert_every_family_arn_in(case, &body);
    let scope_id = required(case, &body, "ipamScopeId");
    minted.push(Minted {
        label: "a scope of that IPAM",
        resource_type: RESOURCE_TYPE_IPAM_SCOPE,
        id: scope_id.clone(),
        arn: required(case, &body, "ipamScopeArn"),
    });

    let body = ok(
        case,
        router,
        region,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", "ipv4"),
        ],
    )
    .await;
    assert_every_family_arn_in(case, &body);
    minted.push(Minted {
        label: "a pool of that scope",
        resource_type: RESOURCE_TYPE_IPAM_POOL,
        id: required(case, &body, "ipamPoolId"),
        arn: required(case, &body, "ipamPoolArn"),
    });

    let body = ok(
        case,
        router,
        region,
        "CreateIpamPolicy",
        &[param("IpamId", &ipam_id)],
    )
    .await;
    assert_every_family_arn_in(case, &body);
    minted.push(Minted {
        label: "a policy of that IPAM",
        resource_type: RESOURCE_TYPE_IPAM_POLICY,
        id: required(case, &body, "ipamPolicyId"),
        arn: required(case, &body, "ipamPolicyArn"),
    });

    let body = ok(
        case,
        router,
        region,
        "CreateIpamInternetRegistryAssociation",
        &[
            param("IpamId", &ipam_id),
            // One member of the modelled `Rir` catalog, with a handle that registry spells.
            param("Rir", "arin"),
            param("OrganizationHandle", "EXAMPLE-ORG"),
        ],
    )
    .await;
    assert_every_family_arn_in(case, &body);
    minted.push(Minted {
        label: "an internet registry association of that IPAM",
        resource_type: RESOURCE_TYPE_IPAM_INTERNET_REGISTRY_ASSOCIATION,
        id: required(case, &body, "ipamInternetRegistryAssociationId"),
        arn: required(case, &body, "ipamInternetRegistryAssociationArn"),
    });

    let body = ok(
        case,
        router,
        region,
        "CreateIpamExternalResourceVerificationToken",
        &[param("IpamId", &ipam_id)],
    )
    .await;
    assert_every_family_arn_in(case, &body);
    minted.push(Minted {
        label: "an external resource verification token of that IPAM",
        resource_type: RESOURCE_TYPE_IPAM_EXTERNAL_RESOURCE_VERIFICATION_TOKEN,
        id: required(case, &body, "ipamExternalResourceVerificationTokenId"),
        arn: required(case, &body, "ipamExternalResourceVerificationTokenArn"),
    });

    let body = ok(case, router, region, "CreateIpamResourceDiscovery", &[]).await;
    assert_every_family_arn_in(case, &body);
    minted.push(Minted {
        label: "a resource discovery",
        resource_type: RESOURCE_TYPE_IPAM_RESOURCE_DISCOVERY,
        id: required(case, &body, "ipamResourceDiscoveryId"),
        arn: required(case, &body, "ipamResourceDiscoveryArn"),
    });

    minted
}

/// THE RULE, across the family and across the Region a call is signed for: every IPAM-family
/// ARN is `arn:aws:ec2::<account>:<resource type>/<id>`, with nothing in the Region position.
#[tokio::test]
async fn every_ipam_family_arn_leaves_the_region_segment_empty() {
    for region in REGIONS {
        let (router, _engine) = super::ec2_query::emulator();
        let case = format!("signed for {region}");
        for resource in family(&case, &router, region).await {
            let case = format!("{case}, {label}", label = resource.label);
            assert_family_arn(&case, resource.resource_type, &resource.id, &resource.arn);
            assert!(
                !resource.arn.contains(region),
                "case {case:?}: no part of an IPAM-family ARN names the Region, got {arn:?}",
                arn = resource.arn
            );
        }
    }
}

/// The same rule through the policy's own READS and its DELETE: the ARN an IPAM policy is
/// reported with is one string, whichever call reports it, while the policy's Region is what
/// `ipamPolicyRegion` carries.
#[tokio::test]
async fn an_ipam_policy_reports_one_region_less_arn_through_every_call() {
    for region in REGIONS {
        let (router, _engine) = super::ec2_query::emulator();
        let case = format!("a policy of an IPAM homed in {region}");
        let ipam_id = required(
            &case,
            &ok(&case, &router, region, "CreateIpam", &[]).await,
            "ipamId",
        );
        let created = ok(
            &case,
            &router,
            region,
            "CreateIpamPolicy",
            &[param("IpamId", &ipam_id)],
        )
        .await;
        let policy_id = required(&case, &created, "ipamPolicyId");
        let expected = expected_family_arn(RESOURCE_TYPE_IPAM_POLICY, &policy_id);

        // The create, the report of every policy of the account, the report narrowed to this
        // policy's id, and the delete that takes it away: four callers of one identity.
        let described_all = ok(&case, &router, region, "DescribeIpamPolicies", &[]).await;
        let described_one = ok(
            &case,
            &router,
            region,
            "DescribeIpamPolicies",
            &indexed("IpamPolicyId", &[policy_id.as_str()]),
        )
        .await;
        let deleted = ok(
            &case,
            &router,
            region,
            "DeleteIpamPolicy",
            &[param("IpamPolicyId", &policy_id)],
        )
        .await;

        let mut reported: BTreeSet<String> = BTreeSet::new();
        for (call_name, body) in [
            ("CreateIpamPolicy", &created),
            ("DescribeIpamPolicies", &described_all),
            ("DescribeIpamPolicies narrowed to the id", &described_one),
            ("DeleteIpamPolicy", &deleted),
        ] {
            let case = format!("{case}, as {call_name} reports it");
            let arn = required(&case, body, "ipamPolicyArn");
            assert_family_arn(&case, RESOURCE_TYPE_IPAM_POLICY, &policy_id, &arn);
            assert_eq!(
                element(body, "ipamPolicyRegion").as_deref(),
                Some(*region),
                "case {case:?}: the policy's Region is what its own member carries, got body \
                 {body}"
            );
            reported.insert(arn);
        }
        assert_eq!(
            reported,
            [expected.clone()].into_iter().collect::<BTreeSet<String>>(),
            "case {case:?}: every call reports the one ARN {expected:?}, got {reported:?}"
        );
    }
}
