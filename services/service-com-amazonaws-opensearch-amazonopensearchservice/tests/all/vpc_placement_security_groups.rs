// SPDX-License-Identifier: CC0-1.0

//! The security groups a VPC-access domain is reported to be behind, and what a later change
//! leaves of them.
//!
//! RULE: `VPCOptions$SecurityGroupIds` is "the list of security group IDs associated with
//! the VPC endpoints for the domain. If you do not provide a security group ID, OpenSearch
//! Service uses the default security group for the VPC"
//! (`smithy_query(query="doc",shape="VPCOptions",member="SecurityGroupIds")`) — so the
//! member reports the groups the placement is ACTUALLY behind and is never empty for a
//! domain inside a VPC: the ids the request named, or the VPC's own default group where it
//! named none. The same holds of every call that states the placement, so an
//! `UpdateDomainConfig` whose `VPCOptions` names no group leaves the domain behind that
//! default group rather than behind none at all.
//!
//! A security group is Amazon EC2's resource, so this suite mounts Amazon EC2 beside this
//! service on ONE shared engine ([`Emulator::with_network`]) and mints the VPC, the subnets
//! and the groups through that service's own operations, including reading the group EC2
//! created the VPC with rather than naming one by hand.
//!
//! The rows differ along what the rule generalises over: how many groups the create names
//! (none, one, two), and what a later change re-states about the placement (the same
//! subnet, a different subnet of the same VPC, the same subnet behind a different group,
//! or nothing about the placement at all).

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator};
use super::domain_vpc_network_interfaces::ec2;

/// The engine release every domain below runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// The instance type every domain below runs its data nodes on.
const INSTANCE_TYPE: &str = "t3.small.search";

/// The address prefix the suite's VPC is created with; each subnet takes one `/24` of it.
const CIDR_PREFIX: &str = "10.160";

/// The zones the suite's subnets are created in, one subnet per zone.
const ZONES: &[&str] = &["us-east-1a", "us-east-1b"];

/// The name Amazon EC2 gives the security group every VPC is created with, which is the
/// group a placement naming none of its own runs under.
const DEFAULT_GROUP_NAME: &str = "default";

/// The network every row is placed in, minted through Amazon EC2 itself so every identifier
/// a request carries is one that service handed out.
struct Network {
    /// One subnet per zone of [`ZONES`].
    subnets: Vec<String>,
    /// Two groups of that same VPC, so a row can name one of them, both, or neither.
    groups: Vec<String>,
    /// The group EC2 created the VPC with, read back off that service rather than guessed.
    default_group: String,
}

/// Mint the suite's network in Amazon EC2 and read the VPC's own default group back off it.
async fn given_network(client: &::aws_sdk_ec2::Client) -> Network {
    let vpc = client
        .create_vpc()
        .cidr_block(format!("{CIDR_PREFIX}.0.0/16"))
        .send()
        .await
        .expect("setup: EC2 must create the VPC")
        .vpc
        .and_then(|vpc| vpc.vpc_id)
        .expect("setup: the created VPC must carry an id");
    let mut subnets = Vec::new();
    for (index, zone) in ZONES.iter().enumerate() {
        subnets.push(
            client
                .create_subnet()
                .vpc_id(&vpc)
                .cidr_block(format!("{CIDR_PREFIX}.{}.0/24", index + 1))
                .availability_zone(*zone)
                .send()
                .await
                .expect("setup: EC2 must create the subnet")
                .subnet
                .and_then(|subnet| subnet.subnet_id)
                .expect("setup: the created subnet must carry an id"),
        );
    }
    let mut groups = Vec::new();
    for suffix in ["a", "b"] {
        groups.push(
            client
                .create_security_group()
                .group_name(format!("opensearch-placement-{suffix}"))
                .description("a group a VPC-access placement may name")
                .vpc_id(&vpc)
                .send()
                .await
                .expect("setup: EC2 must create the security group")
                .group_id
                .expect("setup: the created group must carry an id"),
        );
    }
    let default_group = client
        .describe_security_groups()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("vpc-id")
                .values(&vpc)
                .build(),
        )
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("group-name")
                .values(DEFAULT_GROUP_NAME)
                .build(),
        )
        .send()
        .await
        .expect("setup: EC2 must report the account's security groups")
        .security_groups
        .unwrap_or_default()
        .into_iter()
        .find_map(|group| group.group_id)
        .expect("setup: every VPC comes with a default security group");
    Network {
        subnets,
        groups,
        default_group,
    }
}

/// What a later change re-states about the placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// `VPCOptions` naming only the subnet the domain is already placed in.
    SameSubnet,
    /// `VPCOptions` naming only a DIFFERENT subnet of the same VPC.
    OtherSubnet,
    /// `VPCOptions` re-stating the placement with a different set of groups.
    OtherGroups,
    /// A change that says nothing about the placement at all.
    NoPlacement,
}

/// One domain to create and the change to apply to it afterwards.
struct Row {
    case: &'static str,
    /// Inside `DomainName`'s own `^[a-z][a-z0-9\-]+$` and 3..28 characters.
    name: &'static str,
    /// How many of the suite's own groups the create names, `0` naming none at all.
    created_groups: usize,
    change: Change,
}

/// The table: every count of named groups, against every shape a later change takes.
const ROWS: &[Row] = &[
    Row {
        case: "one group named, then a change re-stating only the same subnet",
        name: "vpc-sg-kept",
        created_groups: 1,
        change: Change::SameSubnet,
    },
    Row {
        case: "two groups named, then a change moving the placement to another subnet",
        name: "vpc-sg-moved",
        created_groups: 2,
        change: Change::OtherSubnet,
    },
    Row {
        case: "no group named, then a change re-stating only the same subnet",
        name: "vpc-sg-default",
        created_groups: 0,
        change: Change::SameSubnet,
    },
    Row {
        case: "one group named, then a change naming the other group",        name: "vpc-sg-replaced",
        created_groups: 1,
        change: Change::OtherGroups,
    },
    Row {
        case: "no group named, then a change that says nothing about the placement",
        name: "vpc-sg-untouched",
        created_groups: 0,
        change: Change::NoPlacement,
    },
];

/// The `CreateDomain` body for one row: a single-zone cluster placed in the suite's first
/// subnet, naming as many of the suite's groups as the row does.
fn create_body(row: &Row, network: &Network) -> Value {
    let mut options = json!({ "SubnetIds": [network.subnets[0].clone()] });
    if row.created_groups > 0 {
        options["SecurityGroupIds"] = json!(network.groups[..row.created_groups]);
    }
    json!({
        "DomainName": row.name,
        "EngineVersion": ENGINE_VERSION,
        "ClusterConfig": { "InstanceType": INSTANCE_TYPE, "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        "VPCOptions": options,
    })
}

/// The `UpdateDomainConfig` body for one row's change.
fn change_body(row: &Row, network: &Network) -> Value {
    match row.change {
        Change::SameSubnet => {
            json!({ "VPCOptions": { "SubnetIds": [network.subnets[0].clone()] } })
        }
        Change::OtherSubnet => {
            json!({ "VPCOptions": { "SubnetIds": [network.subnets[1].clone()] } })
        }
        Change::OtherGroups => json!({
            "VPCOptions": {
                "SubnetIds": [network.subnets[0].clone()],
                "SecurityGroupIds": [network.groups[1].clone()],
            }
        }),
        Change::NoPlacement => json!({ "SnapshotOptions": { "AutomatedSnapshotStartHour": 3 } }),
    }
}

/// The groups the create leaves the domain behind: the ids it named, or the VPC's own
/// default group where it named none.
fn groups_after_create(row: &Row, network: &Network) -> Vec<String> {
    if row.created_groups == 0 {
        return vec![network.default_group.clone()];
    }
    network.groups[..row.created_groups].to_vec()
}

/// The groups the change leaves the domain behind: the set it names, the VPC's own default
/// group for a change that states the placement without naming a group, and the set the
/// domain already held for a change that states no placement at all.
fn groups_after_change(row: &Row, network: &Network) -> Vec<String> {
    match row.change {
        Change::OtherGroups => vec![network.groups[1].clone()],
        Change::NoPlacement => groups_after_create(row, network),
        Change::SameSubnet | Change::OtherSubnet => vec![network.default_group.clone()],
    }
}

/// The subnet the domain sits in after the change, and the zone that subnet is in.
fn subnet_after_change(row: &Row, network: &Network) -> (String, &'static str) {
    match row.change {
        Change::OtherSubnet => (network.subnets[1].clone(), ZONES[1]),
        _ => (network.subnets[0].clone(), ZONES[0]),
    }
}

/// The text entries of a `VPCDerivedInfo` list member, in the order it reports them.
fn list_member(options: &Value, member: &str) -> Vec<String> {
    options[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(str::to_owned))
        .collect()
}

/// The placement the domain reports, as `(vpc id, subnets, zones, groups)`.
///
/// Read off `DescribeDomain` AND off `DescribeDomainConfig`, which reports the same
/// container wrapped in its option status: a placement a caller reads through either
/// descriptor is the same placement, so the two have to agree.
async fn reported_placement(
    emulator: &Emulator,
    case: &str,
    name: &str,
) -> (Option<String>, Vec<String>, Vec<String>, Vec<String>) {
    let status = settled_domain(emulator, name).await;
    let described = status["VPCOptions"].clone();
    let configured = emulator.describe_config(name).await;
    assert_eq!(
        configured.status, 200,
        "case {case:?}: DescribeDomainConfig must be served, got {} with {}",
        configured.status, configured.body
    );
    let through_config = configured.body["DomainConfig"]["VPCOptions"]["Options"].clone();
    assert_eq!(
        described, through_config,
        "case {case:?}: both descriptors must report one placement, got {described} through \
         DescribeDomain and {through_config} through DescribeDomainConfig"
    );
    (
        described["VPCId"].as_str().map(str::to_owned),
        list_member(&described, "SubnetIds"),
        list_member(&described, "AvailabilityZones"),
        list_member(&described, "SecurityGroupIds"),
    )
}

#[tokio::test]
async fn a_vpc_domain_is_always_reported_behind_a_security_group() {
    let emulator = Emulator::with_network();
    let client = ec2(&emulator);
    let network = given_network(&client).await;

    for row in ROWS {
        let case = row.case;
        let created = emulator.create(create_body(row, &network)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateDomain must be served, got {} with {}",
            created.status, created.body
        );

        // What the create left: the groups it named, or the VPC's own default group — never
        // none at all — beside the placement's subnet and the members EC2 derives from it.
        let (vpc_id, subnets, zones, groups) = reported_placement(&emulator, case, row.name).await;
        let expected_groups = groups_after_create(row, &network);
        assert_eq!(
            groups, expected_groups,
            "case {case:?}: expected the created domain to report {expected_groups:?}, got \
             {groups:?}"
        );
        assert_eq!(
            (subnets.as_slice(), zones.as_slice()),
            (
                [network.subnets[0].clone()].as_slice(),
                [ZONES[0].to_string()].as_slice()
            ),
            "case {case:?}: expected the create's own subnet and its zone, got {subnets:?} in \
             {zones:?}"
        );
        assert!(
            vpc_id.is_some(),
            "case {case:?}: expected the domain to report the VPC its subnet is in, got none"
        );

        // ... and what the change leaves: the groups it names, or the VPC's own default
        // group where it states the placement and names none — never no group at all.
        let changed = emulator
            .update_config(row.name, change_body(row, &network))
            .await;
        assert_eq!(
            changed.status, 200,
            "case {case:?}: UpdateDomainConfig must be served, got {} with {}",
            changed.status, changed.body
        );
        let (changed_vpc, changed_subnets, changed_zones, changed_groups) =
            reported_placement(&emulator, case, row.name).await;
        let expected_groups = groups_after_change(row, &network);
        assert_eq!(
            changed_groups, expected_groups,
            "case {case:?}: expected the changed domain to report {expected_groups:?}, got \
             {changed_groups:?}"
        );
        let (expected_subnet, expected_zone) = subnet_after_change(row, &network);
        assert_eq!(
            (changed_subnets.as_slice(), changed_zones.as_slice()),
            (
                [expected_subnet.clone()].as_slice(),
                [expected_zone.to_string()].as_slice()
            ),
            "case {case:?}: expected the placement to sit in {expected_subnet} in \
             {expected_zone}, got {changed_subnets:?} in {changed_zones:?}"
        );
        assert_eq!(
            changed_vpc, vpc_id,
            "case {case:?}: a change inside one VPC must leave the VPC the domain reports"
        );
    }
}
