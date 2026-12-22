// SPDX-License-Identifier: CC0-1.0

//! The resources a launch names on its NETWORK INTERFACE ENTRIES belong to ONE Region, driven
//! over the wire the service speaks (`ec2Query`, through the shared [`super::ec2_query`]
//! harness, which carries the Region in the SigV4 `Credential=` scope of every call).
//!
//! The rule under test: EC2 is a regional service, so every resource a `RunInstances` request
//! names is resolved within the Region the request was signed for — on the launch's own members
//! and on each entry of `RunInstancesRequest$NetworkInterfaces` alike. A `SubnetId` the Region
//! holds no subnet under names no subnet at all, whichever entry carries it, and is refused
//! `InvalidSubnetID.NotFound`; a security group id resolved for an entry is looked up in the
//! VPC that entry's subnet belongs to, so one of another Region is refused
//! `InvalidGroup.NotFound` naming that VPC. A refused launch stores nothing, and an accepted
//! one is reported by `DescribeInstances` in its own Region only — under the VPC it was placed
//! in, with the subnet and the groups the entry asked for.
//!
//! The rows differ along what the rule generalises over: which ordered pair of Regions the
//! foreign id comes from, which member of an entry carries it (the subnet or a group), and
//! which entry carries it (the primary one at device index 0, whose members ARE the launch's
//! own, or a second one at device index 1).
//!
//! [`super::region_scoped_key_pairs_and_launches`] asserts the same rule for the launch's
//! instance-level `SubnetId`, `SecurityGroupId` and `KeyName`; this suite is the
//! network-interface half of it. [`super::run_instances_network_interfaces`] covers what those
//! entries do within one Region.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, elements, error_code, error_message, filters, launch_interface, required,
};
use super::wire::{param, Param};

/// The Regions every table here is crossed over: three Regions of the commercial partition the
/// account can use without opting in, of differing code shapes. Each is checked against every
/// other, so "resolved in its own Region only" is asserted in both directions.
const REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "eu-west-1"];

/// The image every launch here names; which image an instance came from has no bearing on which
/// Region holds the resources its interfaces name.
const AMI: &str = "ami-0123456789abcdef0";

/// A PREVIOUS-generation instance type, which every Availability Zone of a Region offers, so a
/// launch of this suite is refused for its REGION rather than for its zone's offerings. It
/// carries two network interfaces, which is what the rows naming a second entry need.
const EVERYWHERE_TYPE: &str = "m1.small";

/// The code EC2 answers for a subnet id the Region holds no subnet under.
const INVALID_SUBNET_ID_NOT_FOUND: &str = "InvalidSubnetID.NotFound";

/// The code EC2 answers for a security group id the VPC the lookup was scoped to holds none of.
const INVALID_GROUP_NOT_FOUND: &str = "InvalidGroup.NotFound";

/// The tag key every accepted launch of this suite carries, so a describe can select its
/// instance by tag the way a client that named its launch does.
const NAME_TAG: &str = "Name";

/// One `action` call signed for `region` that has to succeed, and the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action} in {region}, got {status} with body \
         {body}"
    );
    body
}

/// The members every launch of this suite carries beside its interfaces.
fn launch_base() -> Vec<Param> {
    vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("InstanceType", EVERYWHERE_TYPE),
    ]
}

/// The resources one Region holds for this suite: a VPC, two subnets of it in one zone (so a
/// launch may name a second interface in a subnet of its own Region) and a security group.
#[derive(Debug, Clone)]
struct RegionalNetwork {
    region: &'static str,
    vpc_id: String,
    primary_subnet: String,
    second_subnet: String,
    group_id: String,
}

/// Create those resources in `region`, through the operations a client would use.
async fn create_network(
    router: &MultiServiceRouter,
    region: &'static str,
    index: usize,
) -> RegionalNetwork {
    let case = format!("the network of {region}");
    let cidr = format!("10.{}.0.0/16", 150 + index);
    let vpc_id = required(
        &case,
        &ok(&case, router, region, "CreateVpc", &[param("CidrBlock", &cidr)]).await,
        "vpcId",
    );
    // The Region's first Availability Zone, read from the service's own facts about the Region
    // rather than spelled out here. Both subnets sit in it: two interfaces of one instance are
    // in one zone.
    let zone = ec2::state::availability_zones_in_region(region)[0]
        .zone_name
        .clone();
    let subnet = async |cidr_block: &str| -> String {
        required(
            &case,
            &ok(
                &case,
                router,
                region,
                "CreateSubnet",
                &[
                    param("VpcId", &vpc_id),
                    param("CidrBlock", cidr_block),
                    param("AvailabilityZone", &zone),
                ],
            )
            .await,
            "subnetId",
        )
    };
    let primary_subnet = subnet(&cidr.replace(".0.0/16", ".1.0/24")).await;
    let second_subnet = subnet(&cidr.replace(".0.0/16", ".2.0/24")).await;
    let group_id = required(
        &case,
        &ok(
            &case,
            router,
            region,
            "CreateSecurityGroup",
            &[
                param("VpcId", &vpc_id),
                param("GroupName", &format!("interfaces-{region}")),
                param("GroupDescription", "a group a launch of this Region applies"),
            ],
        )
        .await,
        "groupId",
    );
    RegionalNetwork {
        region,
        vpc_id,
        primary_subnet,
        second_subnet,
        group_id,
    }
}

/// Every Region's network, in the order of [`REGIONS`].
async fn networks(router: &MultiServiceRouter) -> Vec<RegionalNetwork> {
    let mut held = Vec::new();
    for (index, region) in REGIONS.iter().enumerate() {
        held.push(create_network(router, region, index).await);
    }
    held
}

/// Assert that `RunInstances` signed for `region` with `params` was refused HTTP 400 with
/// `code` and exactly `message`.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, region, "RunInstances", params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from RunInstances in {region}, got {status} with body \
         {body}"
    );
    let actual_code = error_code(&body);
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected the code {code:?}, got {actual_code:?} in {body}"
    );
    let actual_message = error_message(&body);
    assert_eq!(
        actual_message, message,
        "case {case:?}: expected the message {message:?}, got {actual_message:?}"
    );
}

/// A launch whose interface entry names another Region's subnet or security group is refused as
/// the absent resource it names, whichever entry carries it, and stores no instance anywhere.
#[tokio::test]
async fn an_interface_entry_resolves_its_resources_in_the_launch_region() {
    let (router, _engine) = super::ec2_query::emulator();
    let held = networks(&router).await;

    for home in &held {
        for foreign in held.iter().filter(|other| other.region != home.region) {
            // (what the entry carries from the other Region, the entries the launch sends, the
            // code and the sentence EC2 answers)
            let rows: [(&str, Vec<Param>, &str, String); 4] = [
                (
                    "the primary entry's subnet",
                    launch_interface(
                        1,
                        &[("DeviceIndex", "0"), ("SubnetId", &foreign.primary_subnet)],
                    ),
                    INVALID_SUBNET_ID_NOT_FOUND,
                    format!(
                        "The subnet ID '{}' does not exist",
                        foreign.primary_subnet
                    ),
                ),
                (
                    // The primary entry sits in this Region's own subnet, so the group is the
                    // only foreign reference: it is resolved in the VPC that subnet belongs
                    // to, which is the VPC the sentence names.
                    "the primary entry's security group",
                    launch_interface(
                        1,
                        &[
                            ("DeviceIndex", "0"),
                            ("SubnetId", &home.primary_subnet),
                            ("SecurityGroupId.1", &foreign.group_id),
                        ],
                    ),
                    INVALID_GROUP_NOT_FOUND,
                    format!(
                        "The security group '{}' does not exist in VPC '{}'",
                        foreign.group_id, home.vpc_id
                    ),
                ),
                (
                    "a second entry's subnet",
                    {
                        let mut fields = launch_interface(
                            1,
                            &[("DeviceIndex", "0"), ("SubnetId", &home.primary_subnet)],
                        );
                        fields.extend(launch_interface(
                            2,
                            &[("DeviceIndex", "1"), ("SubnetId", &foreign.second_subnet)],
                        ));
                        fields
                    },
                    INVALID_SUBNET_ID_NOT_FOUND,
                    format!("The subnet ID '{}' does not exist", foreign.second_subnet),
                ),
                (
                    "a second entry's security group",
                    {
                        let mut fields = launch_interface(
                            1,
                            &[("DeviceIndex", "0"), ("SubnetId", &home.primary_subnet)],
                        );
                        fields.extend(launch_interface(
                            2,
                            &[
                                ("DeviceIndex", "1"),
                                ("SubnetId", &home.second_subnet),
                                ("SecurityGroupId.1", &foreign.group_id),
                            ],
                        ));
                        fields
                    },
                    INVALID_GROUP_NOT_FOUND,
                    format!(
                        "The security group '{}' does not exist in VPC '{}'",
                        foreign.group_id, home.vpc_id
                    ),
                ),
            ];

            for (carrier, entries, code, message) in rows {
                let case = format!(
                    "{carrier} from {} in a launch signed for {}",
                    foreign.region, home.region
                );
                let mut params = launch_base();
                params.extend(entries);
                refused(&case, &router, home.region, &params, code, &message).await;
            }
        }
    }

    // Every refusal above launched nothing: no Region holds an instance at all.
    for network in &held {
        let case = format!("the instances of {} after the refusals", network.region);
        let described = ok(&case, &router, network.region, "DescribeInstances", &[]).await;
        assert_eq!(
            elements(&described, "instanceId"),
            Vec::<String>::new(),
            "case {case:?}: expected a refused launch to store no instance, got {described}"
        );
    }
}

/// The same interface entry made of the launch Region's own resources launches one instance,
/// which `DescribeInstances` reports there — selected by its VPC and by its `Name` tag, with the
/// subnet and the group the entry asked for — and in no other Region.
#[tokio::test]
async fn an_accepted_launch_is_reported_under_its_own_vpc_and_region_only() {
    let (router, _engine) = super::ec2_query::emulator();
    let held = networks(&router).await;

    let mut launched: Vec<(RegionalNetwork, String, String)> = Vec::new();
    for home in &held {
        let case = format!("the launch of {}'s own resources", home.region);
        let name = format!("workload-{}", home.region);
        let mut params = launch_base();
        params.extend(launch_interface(
            1,
            &[
                ("DeviceIndex", "0"),
                ("SubnetId", &home.primary_subnet),
                ("SecurityGroupId.1", &home.group_id),
            ],
        ));
        params.extend(super::ec2_query::tag_specification(
            "instance",
            &[(NAME_TAG, name.as_str())],
        ));
        let body = ok(&case, &router, home.region, "RunInstances", &params).await;
        let instance_id = required(&case, &body, "instanceId");
        launched.push((home.clone(), instance_id, name));
    }

    for (home, instance_id, name) in &launched {
        // Selected by the VPC the launch was placed in.
        let case = format!("{instance_id} under {} in {}", home.vpc_id, home.region);
        let described = ok(
            &case,
            &router,
            home.region,
            "DescribeInstances",
            &filters(&[("vpc-id", &[home.vpc_id.as_str()])]),
        )
        .await;
        assert_eq!(
            elements(&described, "instanceId"),
            vec![instance_id.clone()],
            "case {case:?}: expected the VPC filter to report exactly {instance_id}, got \
             {described}"
        );
        assert!(
            elements(&described, "subnetId").contains(&home.primary_subnet),
            "case {case:?}: expected the instance to report the subnet {} the entry named, got \
             {described}",
            home.primary_subnet
        );
        assert!(
            elements(&described, "groupId").contains(&home.group_id),
            "case {case:?}: expected the instance to report the group {} the entry named, got \
             {described}",
            home.group_id
        );

        // Selected by the tag the launch carried, in its own Region and in every other.
        for network in &held {
            let case = format!("{instance_id} selected by its {NAME_TAG} tag in {}", network.region);
            let by_tag = ok(
                &case,
                &router,
                network.region,
                "DescribeInstances",
                &filters(&[(format!("tag:{NAME_TAG}").as_str(), &[name.as_str()])]),
            )
            .await;
            let expected = match network.region == home.region {
                true => vec![instance_id.clone()],
                false => Vec::new(),
            };
            assert_eq!(
                elements(&by_tag, "instanceId"),
                expected,
                "case {case:?}: expected {expected:?} from the tag filter, got {by_tag}"
            );
        }

        // And the instance is not reported under another Region's VPC either, a VPC being a
        // resource of one Region as well.
        for other in held.iter().filter(|other| other.region != home.region) {
            let case = format!(
                "{instance_id} looked for under {} in {}",
                other.vpc_id, other.region
            );
            let elsewhere = ok(
                &case,
                &router,
                other.region,
                "DescribeInstances",
                &filters(&[("vpc-id", &[home.vpc_id.as_str()])]),
            )
            .await;
            assert!(
                !elements(&elsewhere, "instanceId").contains(instance_id),
                "case {case:?}: expected {} to report no instance of {}, got {elsewhere}",
                other.region,
                home.vpc_id
            );
        }
    }
}
