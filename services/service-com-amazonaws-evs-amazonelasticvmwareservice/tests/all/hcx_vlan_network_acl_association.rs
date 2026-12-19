// SPDX-License-Identifier: CC0-1.0

//! The network access control list a VLAN USES is the list Amazon EC2 reports governing
//! that VLAN's subnet.
//!
//! The rule under test, one level above the example: a reference to ANOTHER service's
//! resource that a request supplies for a resource this service provisions in that other
//! service's store is recorded ON that resource there, so both services read one fact
//! rather than this service reporting an association the other one does not hold. It is the
//! rule `CreateEnvironmentHost` already follows for a host's `placementGroupId` and
//! `dedicatedHostId`, which are recorded on the EC2 instance the host IS
//! (`tests/all/host_placement_references.rs`), and for the ENIs of that host
//! (`tests/all/host_network_interfaces.rs`).
//!
//! For `CreateEnvironment`: `initialVlans.hcxNetworkAclId` is "A unique ID for a network
//! access control list that the HCX VLAN uses" (`smithy_query(query="doc",
//! shape="InitialVlans", member="hcxNetworkAclId")`), and what a subnet of a VPC USES is the
//! network ACL it is ASSOCIATED with — a subnet no caller associated with a list of its own
//! is associated with the VPC's default list (Amazon VPC User Guide, "Control subnet traffic
//! with network access control lists"), and a subnet is associated with exactly one list at a
//! time. So, of the ten VLAN subnets `CreateEnvironment` provisions in the account's own
//! Amazon EC2 store:
//!
//! * the HCX VLAN's subnet is associated with the list the request named, which
//!   `ec2 DescribeNetworkAcls` reports among that list's associations — and with no other
//!   list;
//! * every VLAN the request named no list for keeps the VPC's DEFAULT list, the service
//!   access subnet the caller created included;
//! * the association is exactly one, however the request names the list — naming the VPC's
//!   own default list leaves the subnet associated with it once, not twice;
//! * `DeleteEnvironment`, which releases those subnets, leaves no association naming one.
//!
//! The rows differ along what the rule generalises over: WHICH list of the VPC the request
//! names (one Amazon EC2 minted for it, the second of two it minted, the VPC's own default
//! one, none at all) and whether the HCX VLAN is provisioned public — none of which changes
//! what the named list governs. The recorded case (a public HCX VLAN naming a list of the
//! VPC) is one row.
//!
//! Every resource of the network, and every list, is created through Amazon EC2 ITSELF over
//! the wire, and every association is read back through Amazon EC2's own
//! `DescribeNetworkAcls`, so what the rows assert is that the two services read and write ONE
//! store.

use std::collections::BTreeSet;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::environment_lifecycle::{
    call_in_region, error_type, poll_environment_created, vlans_with_prefix, PUBLIC_HCX_CIDR,
    PUBLIC_HCX_SECONDARY_CIDR, REGION,
};
use crate::vlan_subnet_propagation::{call_ec2, element, elements, emulator as evs_with_ec2};

/// Which network access control list of the VPC the row's request names for its HCX VLAN.
#[derive(Debug, Clone, Copy)]
enum Names {
    /// One list Amazon EC2 minted for the VPC through `CreateNetworkAcl`.
    AMintedList,
    /// The SECOND of two lists Amazon EC2 minted for it, so the association can only be with
    /// the one the request named.
    TheSecondOfTwoMintedLists,
    /// The VPC's own default list — the one its subnets are associated with anyway.
    TheVpcsDefaultList,
    /// No list at all, which only a private HCX VLAN may leave out ("Required when
    /// isHcxPublic is set to true", `hcxNetworkAclId` doc).
    NoList,
}

/// One row: what it is, which list the request names, and whether the HCX VLAN is public.
struct Row {
    case: &'static str,
    names: Names,
    public: bool,
}

/// The `InitialVlans` member whose subnet the request names a network ACL for, as the VLAN
/// reports its traffic type in `Vlan$functionName`.
const HCX_MEMBER: &str = "hcx";

/// The VPC every row deploys into.
const VPC_CIDR: &str = "10.0.0.0/16";

/// The service access subnet of that VPC, high in its range so it overlaps no VLAN block.
const SERVICE_ACCESS_CIDR: &str = "10.0.240.0/24";

/// The Availability Zone the environment's subnets are in.
const ZONE: &str = "us-west-2a";

/// Create a network access control list of `vpc_id` through Amazon EC2 itself, and answer
/// the `NetworkAclId` EC2 minted for it.
async fn create_network_acl(router: &MultiServiceRouter, case: &str, vpc_id: &str) -> String {
    let (status, xml) = call_ec2(router, REGION, "CreateNetworkAcl", &[("VpcId", vpc_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateNetworkAcl expected 200, got {status} {xml}"
    );
    element(&xml, "networkAclId")
        .unwrap_or_else(|| panic!("case {case:?}: no networkAclId in {xml}"))
}

/// The id of the DEFAULT network ACL of `vpc_id`, read through Amazon EC2's own filters:
/// "Your VPC automatically comes with a modifiable default network ACL", so the account
/// holds one without creating any.
async fn default_network_acl(router: &MultiServiceRouter, case: &str, vpc_id: &str) -> String {
    let (status, xml) = call_ec2(
        router,
        REGION,
        "DescribeNetworkAcls",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", vpc_id),
            ("Filter.2.Name", "default"),
            ("Filter.2.Value.1", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNetworkAcls in {vpc_id}: expected 200, got {status} {xml}"
    );
    element(&xml, "networkAclId")
        .unwrap_or_else(|| panic!("case {case:?}: no default network ACL of {vpc_id} in {xml}"))
}

/// What Amazon EC2 holds about the subnet `subnet_id`'s network ACL associations: the lists
/// associated with it, and how MANY associations name it.
///
/// Read through EC2's own `association.subnet-id` filter — "The ID of the subnet involved in
/// the association" (`DescribeNetworkAclsRequest$Filters`) — so the answer is the one EC2
/// reports to any caller. Every `networkAclId` a selected list reports (its own and the one
/// on each of its associations) is that list's id, so the distinct ids ARE the lists
/// associated with the subnet; the associations naming the subnet all live on those lists,
/// so counting the subnet among the reported `subnetId` values counts them.
async fn associated_lists(
    router: &MultiServiceRouter,
    case: &str,
    subnet_id: &str,
) -> (BTreeSet<String>, usize) {
    let (status, xml) = call_ec2(
        router,
        REGION,
        "DescribeNetworkAcls",
        &[
            ("Filter.1.Name", "association.subnet-id"),
            ("Filter.1.Value.1", subnet_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNetworkAcls for {subnet_id}: expected 200, got {status} {xml}"
    );
    let lists: BTreeSet<String> = elements(&xml, "networkAclId").into_iter().collect();
    let associations = elements(&xml, "subnetId")
        .into_iter()
        .filter(|held| held == subnet_id)
        .count();
    (lists, associations)
}

/// Create the row's network through Amazon EC2 itself, and answer the VPC and service
/// access subnet ids EC2 minted.
async fn create_network(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let case = row.case;
    let (status, xml) = call_ec2(router, REGION, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVpc expected 200, got {status} {xml}"
    );
    let vpc_id =
        element(&xml, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no vpcId in {xml}"));

    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreateSubnet",
        &[
            ("VpcId", &vpc_id),
            ("CidrBlock", SERVICE_ACCESS_CIDR),
            ("AvailabilityZone", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSubnet expected 200, got {status} {xml}"
    );
    let subnet_id =
        element(&xml, "subnetId").unwrap_or_else(|| panic!("case {case:?}: no subnetId in {xml}"));

    // A row whose HCX VLAN is PUBLIC takes that VLAN's block out of a SECONDARY CIDR block
    // of the VPC — "The HCX public VLAN CIDR block must be added to the VPC as a secondary
    // CIDR block" (`InitialVlans$hcx` doc) — added through Amazon EC2 itself.
    if row.public {
        let (status, xml) = call_ec2(
            router,
            REGION,
            "AssociateVpcCidrBlock",
            &[("VpcId", &vpc_id), ("CidrBlock", PUBLIC_HCX_SECONDARY_CIDR)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: AssociateVpcCidrBlock expected 200, got {status} {xml}"
        );
    }
    (vpc_id, subnet_id)
}

/// Every VLAN of `environment_id`, as the pair of its traffic type and the subnet it names.
async fn listed_vlans(
    router: &MultiServiceRouter,
    case: &str,
    environment_id: &str,
) -> Vec<(String, String)> {
    let (status, listed) = call_in_region(
        router,
        REGION,
        "ListEnvironmentVlans",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentVlans expected 200, got {status} {listed}"
    );
    listed["environmentVlans"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentVlans in {listed}"))
        .iter()
        .map(|vlan| {
            let function = vlan["functionName"].as_str().unwrap_or("<none>").to_string();
            let subnet_id = vlan["subnetId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: {function}: no subnetId in {vlan}"))
                .to_string();
            (function, subnet_id)
        })
        .collect()
}

#[tokio::test]
async fn the_list_the_hcx_vlan_uses_governs_its_subnet_in_amazon_ec2() {
    let rows = [
        Row {
            case: "a list Amazon EC2 minted for the VPC, public HCX VLAN",
            names: Names::AMintedList,
            public: true,
        },
        Row {
            case: "a list Amazon EC2 minted for the VPC, private HCX VLAN",
            names: Names::AMintedList,
            public: false,
        },
        Row {
            case: "the second of two lists the VPC holds, public HCX VLAN",
            names: Names::TheSecondOfTwoMintedLists,
            public: true,
        },
        Row {
            case: "the VPC's own default list, public HCX VLAN",
            names: Names::TheVpcsDefaultList,
            public: true,
        },
        Row {
            case: "no list at all, private HCX VLAN",
            names: Names::NoList,
            public: false,
        },
    ];

    for row in rows {
        let case = row.case;
        // A fresh emulator per row, so what Amazon EC2 holds is exactly what this row made.
        let router = evs_with_ec2();
        let (vpc_id, service_access_subnet_id) = create_network(&router, &row).await;
        let default_acl_id = default_network_acl(&router, case, &vpc_id).await;

        let named = match row.names {
            Names::AMintedList => Some(create_network_acl(&router, case, &vpc_id).await),
            Names::TheSecondOfTwoMintedLists => {
                let first = create_network_acl(&router, case, &vpc_id).await;
                let second = create_network_acl(&router, case, &vpc_id).await;
                assert_ne!(
                    first, second,
                    "case {case:?}: Amazon EC2 mints a distinct id per list, got {first} twice"
                );
                Some(second)
            }
            Names::TheVpcsDefaultList => Some(default_acl_id.clone()),
            Names::NoList => None,
        };

        let mut vlans = vlans_with_prefix(28);
        if row.public {
            vlans["isHcxPublic"] = json!(true);
            vlans["hcx"] = json!({ "cidr": PUBLIC_HCX_CIDR });
        }
        if let Some(named) = &named {
            vlans["hcxNetworkAclId"] = json!(named);
        }

        let (status, created) = call_in_region(
            &router,
            REGION,
            "CreateEnvironment",
            &json!({
                "environmentName": "hcx-acl-association",
                "vpcId": vpc_id,
                "serviceAccessSubnetId": service_access_subnet_id,
                "vcfVersion": "SELF_DEPLOYED",
                "termsAccepted": true,
                "initialVlans": vlans,
            }),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: CreateEnvironment expected HTTP 200, got {status} ({}) {created}",
            error_type(&created)
        );
        let environment_id = created["environment"]["environmentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {created}"))
            .to_string();

        // Wait for the deployment the clock owes the environment to BE done, rather than for
        // a span of wall clock: its VLANs are listable once it is deployed.
        poll_environment_created(&router, case, &environment_id).await;
        let vlans = listed_vlans(&router, case, &environment_id).await;

        // A VLAN the request named a list for is governed by THAT list; every other VLAN
        // subnet, and the service access subnet the caller created, by the VPC's default
        // list. Either way the subnet is associated with exactly one list.
        let expected_hcx = named.clone().unwrap_or_else(|| default_acl_id.clone());
        let mut hcx_subnet_id = None;
        for (function, subnet_id) in &vlans {
            let expected = if function == HCX_MEMBER {
                hcx_subnet_id = Some(subnet_id.clone());
                expected_hcx.clone()
            } else {
                default_acl_id.clone()
            };
            let (lists, associations) = associated_lists(&router, case, subnet_id).await;
            assert_eq!(
                lists,
                BTreeSet::from([expected.clone()]),
                "case {case:?}: {function}: expected subnet {subnet_id} to be governed by \
                 {expected} alone, got {lists:?}"
            );
            assert_eq!(
                associations, 1,
                "case {case:?}: {function}: expected exactly one association naming subnet \
                 {subnet_id}, got {associations}"
            );
        }
        let (lists, associations) =
            associated_lists(&router, case, &service_access_subnet_id).await;
        assert_eq!(
            lists,
            BTreeSet::from([default_acl_id.clone()]),
            "case {case:?}: expected the service access subnet to keep the VPC's default \
             list {default_acl_id}, got {lists:?}"
        );
        assert_eq!(
            associations, 1,
            "case {case:?}: expected exactly one association naming the service access \
             subnet, got {associations}"
        );

        let hcx_subnet_id =
            hcx_subnet_id.unwrap_or_else(|| panic!("case {case:?}: no hcx VLAN in {vlans:?}"));

        // The deletion that releases the VLAN subnets leaves no association naming one: an
        // association is the PAIR, so it cannot outlive the subnet.
        let (status, deleted) = call_in_region(
            &router,
            REGION,
            "DeleteEnvironment",
            &json!({ "environmentId": environment_id }),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: DeleteEnvironment expected HTTP 200, got {status} ({}) {deleted}",
            error_type(&deleted)
        );
        let (lists, associations) = associated_lists(&router, case, &hcx_subnet_id).await;
        assert!(
            lists.is_empty() && associations == 0,
            "case {case:?}: expected no list to name the released subnet {hcx_subnet_id}, got \
             {lists:?} with {associations} association(s)"
        );
    }
}

#[tokio::test]
async fn the_list_the_hcx_vlan_reports_is_the_list_governing_its_subnet() {
    // The two halves of the same fact cannot disagree: the id `ListEnvironmentVlans` reports
    // for the HCX VLAN is the id Amazon EC2 reports governing the subnet that VLAN names.
    let row = Row {
        case: "the reported list and the governing list are one",
        names: Names::AMintedList,
        public: true,
    };
    let case = row.case;
    let router = evs_with_ec2();
    let (vpc_id, service_access_subnet_id) = create_network(&router, &row).await;
    let named = create_network_acl(&router, case, &vpc_id).await;

    let mut vlans = vlans_with_prefix(28);
    vlans["isHcxPublic"] = json!(true);
    vlans["hcx"] = json!({ "cidr": PUBLIC_HCX_CIDR });
    vlans["hcxNetworkAclId"] = json!(named);

    let (status, created) = call_in_region(
        &router,
        REGION,
        "CreateEnvironment",
        &json!({
            "environmentName": "hcx-acl-reported",
            "vpcId": vpc_id,
            "serviceAccessSubnetId": service_access_subnet_id,
            "vcfVersion": "SELF_DEPLOYED",
            "termsAccepted": true,
            "initialVlans": vlans,
        }),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: CreateEnvironment expected HTTP 200, got {status} ({}) {created}",
        error_type(&created)
    );
    let environment_id = created["environment"]["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {created}"))
        .to_string();
    poll_environment_created(&router, case, &environment_id).await;

    let (status, listed) = call_in_region(
        &router,
        REGION,
        "ListEnvironmentVlans",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentVlans expected 200, got {status} {listed}"
    );
    let hcx = listed["environmentVlans"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentVlans in {listed}"))
        .iter()
        .find(|vlan| vlan["functionName"] == json!(HCX_MEMBER))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no hcx VLAN in {listed}"));
    let reported = hcx["networkAclId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the HCX VLAN reports no networkAclId: {hcx}"));
    let subnet_id = hcx["subnetId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the HCX VLAN names no subnet: {hcx}"));

    let (lists, associations) = associated_lists(&router, case, subnet_id).await;
    assert_eq!(
        lists,
        BTreeSet::from([reported.to_string()]),
        "case {case:?}: expected the list the HCX VLAN reports ({reported}) to govern its \
         subnet {subnet_id}, got {lists:?}"
    );
    assert_eq!(
        associations, 1,
        "case {case:?}: expected exactly one association naming subnet {subnet_id}, got \
         {associations}"
    );

    // And the list the VLAN reports is one Amazon EC2 resolves by id, with that subnet among
    // its own associations.
    let (status, xml) = call_ec2(
        &router,
        REGION,
        "DescribeNetworkAcls",
        &[("NetworkAclId.1", reported)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNetworkAcls {reported}: expected 200, got {status} {xml}"
    );
    assert!(
        elements(&xml, "subnetId").iter().any(|held| held == subnet_id),
        "case {case:?}: expected {reported} to name subnet {subnet_id} among its \
         associations, got {xml}"
    );
}
