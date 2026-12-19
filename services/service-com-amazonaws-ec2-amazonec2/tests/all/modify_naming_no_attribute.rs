// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ONE refusal every modify-attribute surface of this service
//! answers for a request that names no attribute, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE: a modify whose attributes are named by the OPTIONAL members of its request, and
//! which carries none of them, has asked for no modification at all; EC2 refuses it HTTP 400
//! `InvalidParameterCombination` with the fixed sentence `No attributes specified.`, naming
//! no member of the request. The code is the combination class rather than
//! `MissingParameter` because no single parameter is the one the caller left out — any ONE
//! attribute member would have served — and the sentence discloses no member names.
//!
//! The table below spans that class rather than one recorded request: every modify-attribute
//! operation of this service whose attribute is chosen by the members the request carries —
//! a VPC, a subnet, a volume, a network interface, an instance and a security group — each
//! with the resource it modifies really created in the store, each proved to SERVE the very
//! same request once ONE attribute is named, so what the refusal answers is the absent
//! attribute rather than the resource. Those are resources of five different kinds and
//! attribute members of four different shapes (a boolean value, a text value, an integer and
//! an enum), which is what the rule generalises over.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for: the one the default network is seeded for.
const REGION: &str = "us-east-1";

/// An AMI id of the right FORM that this account holds no image for: the instance row asks
/// about an attribute of an instance, which is independent of the image it runs.
const UNHELD_AMI: &str = "ami-0123456789abcdef0";

/// One instance type the emulator offers, for the launch the instance row needs.
const INSTANCE_TYPE: &str = "t3.micro";

/// One ec2Query call, as its HTTP status and XML body.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call that must succeed, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = api(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The default VPC's first subnet and the VPC that holds it, read off the store the account
/// is seeded with.
fn a_default_subnet(engine: &engine::InMemoryEngine) -> (String, String) {
    let state = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
    let store = state.lock();
    let (subnet_id, subnet) = store
        .subnets
        .iter()
        .next()
        .expect("a fresh account has the default VPC's subnets");
    (
        subnet_id.clone(),
        subnet.vpc_id.clone().unwrap_or_default(),
    )
}

/// Look again until `instance_id` reports the state `wanted`, or a generous deadline passes.
///
/// The condition is looked at AGAIN in a loop rather than waited out, so nothing here depends
/// on how fast the host runs; the deadline is a multiple of the service's own transition span,
/// far enough out that a loaded host is never the reason it fails.
async fn poll_until_state(case: &str, router: &MultiServiceRouter, instance_id: &str, wanted: &str) {
    let deadline = std::time::Instant::now() + ec2::state::TRANSITION_DELAY * 40;
    loop {
        let state = super::ec2_query::described_instance_state(router, REGION, instance_id).await;
        if state == wanted {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the instance {instance_id} must reach {wanted:?}, last read {state:?}"
        );
        tokio::time::sleep(ec2::state::TRANSITION_DELAY / 10).await;
    }
}

/// One row of the table: the operation, the fields that name its resource and nothing else,
/// and the fields that name ONE attribute of it.
struct Surface {
    case: &'static str,
    action: &'static str,
    resource: Vec<Param>,
    one_attribute: Vec<Param>,
}

#[tokio::test]
async fn a_modify_that_names_no_attribute_is_one_refusal_on_every_surface() {
    let (router, engine) = super::ec2_query::emulator();
    let (subnet_id, vpc_id) = a_default_subnet(&engine);

    let zone = ec2::state::availability_zones_in_region(REGION)[0]
        .zone_name
        .clone();
    let volume_body = ok(
        "the volume",
        &router,
        "CreateVolume",
        &[
            param("AvailabilityZone", &zone),
            param("VolumeType", "gp2"),
            param("Size", "8"),
        ],
    )
    .await;
    let volume_id = element(&volume_body, "volumeId")
        .unwrap_or_else(|| panic!("no <volumeId> in {volume_body}"));

    let interface_body = ok(
        "the network interface",
        &router,
        "CreateNetworkInterface",
        &[param("SubnetId", &subnet_id)],
    )
    .await;
    let interface_id = element(&interface_body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("no <networkInterfaceId> in {interface_body}"));

    let group_body = ok(
        "the security group",
        &router,
        "CreateSecurityGroup",
        &[
            param("VpcId", &vpc_id),
            param("GroupName", "no-attribute-named"),
            param("GroupDescription", "a group this suite created"),
        ],
    )
    .await;
    let group_id =
        element(&group_body, "groupId").unwrap_or_else(|| panic!("no <groupId> in {group_body}"));

    let instance_body = ok(
        "the instance",
        &router,
        "RunInstances",
        &[
            param("ImageId", UNHELD_AMI),
            param("InstanceType", INSTANCE_TYPE),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    let instance_id = element(&instance_body, "instanceId")
        .unwrap_or_else(|| panic!("no <instanceId> in {instance_body}"));
    poll_until_state("the instance", &router, &instance_id, "running").await;

    let surfaces: Vec<Surface> = vec![
        Surface {
            case: "a VPC attribute, a boolean value member",
            action: "ModifyVpcAttribute",
            resource: vec![param("VpcId", &vpc_id)],
            one_attribute: vec![
                param("VpcId", &vpc_id),
                param("EnableDnsSupport.Value", "true"),
            ],
        },
        Surface {
            case: "a subnet attribute, a boolean value member",
            action: "ModifySubnetAttribute",
            resource: vec![param("SubnetId", &subnet_id)],
            one_attribute: vec![
                param("SubnetId", &subnet_id),
                param("MapPublicIpOnLaunch.Value", "true"),
            ],
        },
        Surface {
            case: "a subnet attribute, an enum member",
            action: "ModifySubnetAttribute",
            resource: vec![param("SubnetId", &subnet_id)],
            one_attribute: vec![
                param("SubnetId", &subnet_id),
                param("PrivateDnsHostnameTypeOnLaunch", "ip-name"),
            ],
        },
        Surface {
            case: "a volume attribute, the one member this request has",
            action: "ModifyVolumeAttribute",
            resource: vec![param("VolumeId", &volume_id)],
            one_attribute: vec![
                param("VolumeId", &volume_id),
                param("AutoEnableIO.Value", "true"),
            ],
        },
        Surface {
            case: "a network interface attribute, a text value member",
            action: "ModifyNetworkInterfaceAttribute",
            resource: vec![param("NetworkInterfaceId", &interface_id)],
            one_attribute: vec![
                param("NetworkInterfaceId", &interface_id),
                param("Description.Value", "named one attribute"),
            ],
        },
        Surface {
            case: "an instance attribute, a boolean value member",
            action: "ModifyInstanceAttribute",
            resource: vec![param("InstanceId", &instance_id)],
            one_attribute: vec![
                param("InstanceId", &instance_id),
                param("SourceDestCheck.Value", "false"),
            ],
        },
        Surface {
            case: "a security group attribute, an integer member",
            action: "ModifySecurityGroupAttribute",
            resource: vec![param("GroupId", &group_id)],
            one_attribute: vec![param("GroupId", &group_id), param("MaxRules", "5")],
        },
    ];

    for surface in &surfaces {
        let case = surface.case;
        let (status, body) = api(&router, surface.action, &surface.resource).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {action} naming no attribute, got {status} \
             with body {body}",
            action = surface.action
        );
        let code = error_code(&body);
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_COMBINATION,
            "case {case:?}: expected the combination class from {action}, got {code:?} in \
             {body}",
            action = surface.action
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            ec2::state::NO_ATTRIBUTES_SPECIFIED,
            "case {case:?}: expected EC2's fixed sentence from {action}, got {message:?}",
            action = surface.action
        );
        // The sentence states the request named no attribute and discloses nothing else: no
        // member of the request, and no id of the resource it named.
        for named in surface.one_attribute.iter().map(|(key, _)| key.as_str()) {
            assert!(
                !message.contains(named),
                "case {case:?}: the refusal must disclose no member names, {named} is in \
                 {message:?}"
            );
        }

        // The same request with ONE attribute named is SERVED, so the refusal above answers
        // the absent attribute rather than the resource the request named.
        let (status, body) = api(&router, surface.action, &surface.one_attribute).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action} naming one attribute, got {status} \
             with body {body}",
            action = surface.action
        );
    }
}
