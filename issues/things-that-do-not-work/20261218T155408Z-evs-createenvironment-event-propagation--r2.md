Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: abda7a411b29ba86415803bad4eb694822a77f88

# The HCX VLAN's hcxNetworkAclId never reaches Amazon EC2, so the provisioned HCX subnet stays governed by the VPC's default network ACL

_Filed: 2026-12-18T15:54:08Z_
_Operation: CreateEnvironment | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `abda7a411b29ba86415803bad4eb694822a77f88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateEnvironment` provisions the ten VLAN subnets as REAL subnets of the caller's VPC in the account's own Amazon EC2 store, and it resolves `initialVlans.hcxNetworkAclId` against that same store (refusing an id the account holds no network ACL for in that VPC). But the resolved network ACL is then only copied onto this service's own VLAN record and reported back as `Vlan$networkAclId`: nothing associates the EC2 subnet EVS just created with that ACL.

The practical effect is that the association the member names does not exist in the one store both services read. `ec2:DescribeNetworkAcls` for the id the HCX VLAN reports lists no association to the HCX VLAN subnet, and the HCX subnet is instead associated with the VPC's DEFAULT network ACL — because EC2's own `insert_subnet`, the writer this crate provisions through, auto-associates every subnet it stores with the VPC's default ACL. So the subnet that the request asked to be governed by `acl-...` is governed by a different ACL, and the one the caller named governs nothing.

This is the same class of gap already filed and FIXED twice for this crate — a host's `placementGroupId`/`dedicatedHostId` never reaching the EC2 instance (20261119T093627Z-evs-createenvironmenthost-event-propagation--r2) and a host's ENIs never reaching EC2's interface store (20261119T033401Z-evs-createenvironmenthost-wrong-behavior--r2) — applied to the one remaining EC2 reference that is resolved but not written. The teardown half needs nothing: EC2's `remove_subnet`, which `release_vlan_subnets` calls on `DeleteEnvironment`, already drops a subnet's ACL associations.

Distinct from the fixed issue 20261028T150331Z-evs-createenvironment-validation--r5, which was about RESOLVING the id (now done); this is about the association never being recorded.

## Evidence

The model member — smithy_query(query="doc", shape="InitialVlans", member="hcxNetworkAclId"):
> "A unique ID for a network access control list that the HCX VLAN uses. Required when isHcxPublic is set to true."

This crate's own stated premise, that the named list is what the VLAN subnet USES — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state/ec2_resources.rs:416-423:
```
/// A network ACL is an Amazon EC2 resource of the caller's own account that Amazon EVS does
/// not create — every VPC comes with its default one and `CreateNetworkAcl` mints the rest —
/// so an id that names no list of the account names nothing for a VLAN subnet to use,
/// exactly as a `securityGroups` entry names no group ([`security_group_failures`]) and
/// `vpcId` no VPC ([`network_failures`]). A network ACL belongs to ONE VPC
/// (`NetworkAcl$VpcId`) and controls traffic of that VPC's subnets, so a list of some other
/// VPC cannot be used by a VLAN subnet provisioned in this one
```

But the provisioning request this crate hands EC2 carries no ACL at all — src/state/ec2_resources.rs:1261-1269:
```
pub struct VlanSubnetRequest<'a> {
    /// The path of the `initialVlans` member this VLAN subnet came from.
    pub member: &'a str,
    /// The CIDR block the request supplied for it.
    pub cidr: &'a str,
    /// Whether Amazon EVS provisions this VLAN subnet public.
    pub is_public: bool,
}
```
and the call site drops the planned ACL id — src/ops/create_environment.rs:890-897:
```
            let planned: Vec<crate::state::ec2_resources::VlanSubnetRequest<'_>> = vlan_plan
                .iter()
                .map(|planned| crate::state::ec2_resources::VlanSubnetRequest {
                    member: planned.member,
                    cidr: planned.cidr,
                    is_public: planned.is_public,
                })
```
while `PlannedVlan` does carry it — src/ops/create_environment.rs:1441-1448:
```
        // Only the HCX VLAN can be public, and only it carries a network ACL id.
        PlannedVlan {
            function_name: "hcx",
            member: "initialVlans.hcx",
            cidr: &initial.hcx.cidr,
            is_public: initial.is_hcx_public,
            network_acl_id: initial.hcx_network_acl_id.as_deref(),
        },
```
The write itself associates nothing — src/state/ec2_resources.rs:1557-1576 (`store.insert_subnet(ec2::SubnetSpec { … })` followed only by the `type` stamp and the `subnet_available_at` entry), so the only ACL the HCX subnet ends up with is the one EC2's writer adds by itself — services/service-com-amazonaws-ec2-amazonec2/src/state/vpcs_and_security_groups.rs:580-587:
```
        // "If you don't explicitly associate a subnet with a network ACL, the subnet is
        // automatically associated with the default network ACL" (Amazon VPC User Guide,
        // "Control subnet traffic with network access control lists") — recorded HERE, the
        // one place a subnet is stored, so no writer of a subnet can leave it associated
        // with no ACL at all. …
        self.associate_subnet_with_default_network_acl(&subnet_id, &spec_vpc_id);
        subnet_id
```
The writer this path needs is already published by the EC2 crate — services/service-com-amazonaws-ec2-amazonec2/src/state/network_acl_store.rs:216 `pub fn associate_subnet_with_network_acl(` and :278 `pub fn replace_network_acl_association(` ("The subnet of the displaced association keeps being associated with exactly one ACL"), and the release side is already handled — services/service-com-amazonaws-ec2-amazonec2/src/state/resource_dependencies_and_conversion_tasks.rs:442-445:
```
        // An association between a network ACL and THIS subnet cannot outlive the subnet:
        // it goes here rather than being left behind for `DescribeNetworkAcls` to report an
        // ACL associated with a subnet that no longer exists.
        self.disassociate_subnet_from_network_acls(subnet_id);
```
The sibling path of this same module DOES write the request's reference onto the EC2 resource it creates — src/state/ec2_resources.rs:54-58:
```
//! * an Amazon EVS host IS an EC2 bare metal instance (`Host` doc), so
//!   [`launch_host_instance`] puts that instance in EC2's own store through EC2's own
//!   state API, and the host reports the id EC2 minted for it — with the placement the
//!   request named recorded on that instance, so the one store both services read cannot
//!   disagree about where the host runs;
```

Test coverage: `tests/all/hcx_network_acl_references.rs:351` (`the_list_the_hcx_vlan_reports_is_one_amazon_ec2_resolves`) pins only that the reported id RESOLVES in EC2 (:455-470 `DescribeNetworkAcls` with that id answers 200), and it happens to pass the VPC's own DEFAULT acl id (:444-449 asserts `reported["networkAclId"] == default_acl_id`), so the association it would observe is the one `insert_subnet` makes by itself. No test asserts the HCX subnet is among the named ACL's associations; `tests/all/vlan_subnet_propagation.rs` pins that the subnets themselves reach EC2.

## Steps to Reproduce

1. Create a VPC and a service access subnet in the account's EC2 store, and add a secondary CIDR block for the public HCX VLAN (as tests/all/hcx_network_acl_references.rs does).
2. Call ec2:CreateNetworkAcl for that VPC to mint a NON-default network ACL, e.g. acl-aaaa… — note the id.
3. Call CreateEnvironment with initialVlans.isHcxPublic=true, initialVlans.hcx.cidr a /28 inside the secondary block, and initialVlans.hcxNetworkAclId set to that minted id.
4. Observe HTTP 200, and ListEnvironmentVlans reporting the hcx VLAN with networkAclId = the minted id and a subnetId EC2 holds.
5. Call ec2:DescribeNetworkAcls with NetworkAclId.1 = the minted id: its associationSet does not name the HCX VLAN's subnetId.
6. Call ec2:DescribeNetworkAcls for the VPC's DEFAULT network ACL: its associationSet names the HCX VLAN's subnetId, so the subnet is governed by the default ACL and not by the one the request named.
7. Compare with the sibling propagation the crate already performs: ec2:DescribeInstances for a host created with placementGroupId reports that placement on the instance (src/state/ec2_resources.rs:796-809).
