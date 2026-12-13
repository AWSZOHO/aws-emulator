// SPDX-License-Identifier: CC0-1.0

//! The MIXED-PLATFORM managed-node fleet a template declares: one Amazon EC2 instance per
//! operating-system family the SSM Agent is published for, deployed by ONE stack and read back
//! through AWS Systems Manager's own managed-node view.
//!
//! RULE: an `AWS::EC2::Instance` is created by `RunInstances`, so every value its declaration
//! resolves to must be one that call accepts — and an `ImageId` a template resolves from a
//! PUBLIC Systems Manager parameter resolves only if this emulator publishes that parameter.
//! The published image catalog is therefore the population of the alias hierarchies a client
//! resolves an AMI through: one for every operating-system family AWS and its publishing
//! vendors publish a current public AMI of. A family the catalog does not hold is a name that
//! resolves to nothing, the launch is refused the non-AMI value that is left, and the stack
//! rolls back with no estate at all.
//!
//! Why it matters: a fleet of managed nodes is declared one node per platform — that is what
//! makes it a fleet — so ONE missing family takes down the whole deployment and with it every
//! identifier the stack's outputs were to hand to the next step.
//!
//! The rows differ along what the rule generalises over: the operating-system FAMILY and its
//! publisher (Amazon's own Amazon Linux, Microsoft Windows Server published by Amazon,
//! Canonical's Ubuntu Server published from Canonical's own account), the alias HIERARCHY the
//! image is resolved through (`ami-amazon-linux-latest`, `ami-windows-latest`,
//! `canonical/ubuntu`), and the platform the node then reports.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::ssm;
use crate::harness::xml_blocks;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, ec2, is_service_assigned_id, member, output_value,
    router_with_engine, settled_stack, xml_text, xml_texts,
};

/// The stack the fleet is deployed as.
const STACK: &str = "ssm-managed-node-fleet";

/// The Availability Zone the fleet's subnet is created in: the Region's first, which offers
/// every instance type the catalog publishes.
const ZONE: &str = "us-east-1a";

/// The status a stack that deployed reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How long a case waits for every node of the fleet to register: generous on purpose, since
/// each registration is a stored due instant that nothing sleeps for — the case LOOKS AGAIN
/// until the condition holds rather than waiting a fixed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses before polling again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// The `PlatformType` a node whose image declares no platform reports, and the one a Windows
/// image's node reports (`InstanceInformation$PlatformType`).
const PLATFORM_TYPE_LINUX: &str = "Linux";
const PLATFORM_TYPE_WINDOWS: &str = "Windows";

/// One node of the fleet: the family it runs, the public parameter its image is resolved
/// through, and what Systems Manager must then report about it.
struct Node {
    case: &'static str,
    /// The logical id the template declares it under, which is also its output key.
    logical_id: &'static str,
    /// The public Systems Manager parameter the template resolves its `ImageId` from — a name
    /// in AWS's own `/aws/service/` hierarchy, so no row names an image id this suite
    /// invented.
    image_parameter: &'static str,
    /// `InstanceInformation$PlatformType`.
    platform_type: &'static str,
    /// `InstanceInformation$PlatformName`: the `NAME` the guest's own release metadata
    /// carries.
    platform_name: &'static str,
    /// `InstanceInformation$PlatformVersion`.
    platform_version: &'static str,
}

/// Every node of the fleet, one row each.
///
/// Sources: the `/aws/service/ami-amazon-linux-latest/` and `/aws/service/ami-windows-latest/`
/// names the Amazon EC2 User Guide lists for Amazon's own published families, and the
/// `/aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/ebs-<volume
/// type>/ami-id` hierarchy Canonical publishes its Ubuntu Server builds under. The platform
/// each node reports is the operating system of the image it was launched from.
const FLEET: &[Node] = &[
    Node {
        case: "the Amazon Linux 2023 node",
        logical_id: "AmazonLinux2023Node",
        image_parameter: "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
        platform_type: PLATFORM_TYPE_LINUX,
        platform_name: "Amazon Linux",
        platform_version: "2023",
    },
    Node {
        case: "the Ubuntu Server 22.04 LTS node",
        logical_id: "Ubuntu2204Node",
        image_parameter: "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/\
                          ebs-gp2/ami-id",
        platform_type: PLATFORM_TYPE_LINUX,
        platform_name: "Ubuntu",
        platform_version: "22.04",
    },
    Node {
        case: "the Windows Server 2022 node",
        logical_id: "Windows2022Node",
        image_parameter: "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base",
        platform_type: PLATFORM_TYPE_WINDOWS,
        platform_name: "Microsoft Windows Server 2022 Datacenter",
        platform_version: "10.0.20348",
    },
    Node {
        case: "the Windows Server 2016 node",
        logical_id: "Windows2016Node",
        image_parameter: "/aws/service/ami-windows-latest/Windows_Server-2016-English-Full-Base",
        platform_type: PLATFORM_TYPE_WINDOWS,
        platform_name: "Microsoft Windows Server 2016 Datacenter",
        platform_version: "10.0.14393",
    },
];

/// The template of the fleet: the public subnet the nodes sit in, the instance profile their
/// agents register with, and one instance per [`FLEET`] row — each resolving its image through
/// the public parameter of its own family.
fn fleet_template() -> String {
    let mut parameters = serde_json::Map::new();
    let mut resources = json!({
        "Vpc": {
            "Type": "AWS::EC2::VPC",
            "Properties": { "CidrBlock": "10.50.0.0/16", "EnableDnsHostnames": true }
        },
        "Subnet": {
            "Type": "AWS::EC2::Subnet",
            "Properties": {
                "VpcId": { "Ref": "Vpc" },
                "CidrBlock": "10.50.1.0/24",
                "AvailabilityZone": ZONE,
            }
        },
        "Igw": { "Type": "AWS::EC2::InternetGateway", "Properties": {} },
        "IgwAttachment": {
            "Type": "AWS::EC2::VPCGatewayAttachment",
            "Properties": { "VpcId": { "Ref": "Vpc" }, "InternetGatewayId": { "Ref": "Igw" } }
        },
        "PublicRouteTable": {
            "Type": "AWS::EC2::RouteTable",
            "Properties": { "VpcId": { "Ref": "Vpc" } }
        },
        "DefaultRoute": {
            "Type": "AWS::EC2::Route",
            "DependsOn": "IgwAttachment",
            "Properties": {
                "RouteTableId": { "Ref": "PublicRouteTable" },
                "DestinationCidrBlock": "0.0.0.0/0",
                "GatewayId": { "Ref": "Igw" },
            }
        },
        "SubnetAssociation": {
            "Type": "AWS::EC2::SubnetRouteTableAssociation",
            "Properties": {
                "SubnetId": { "Ref": "Subnet" },
                "RouteTableId": { "Ref": "PublicRouteTable" },
            }
        },
        "NodeGroup": {
            "Type": "AWS::EC2::SecurityGroup",
            "Properties": {
                "GroupDescription": "the managed nodes of the fleet",
                "VpcId": { "Ref": "Vpc" },
                "SecurityGroupEgress": [{
                    "IpProtocol": "-1",
                    "CidrIp": "0.0.0.0/0",
                    "Description": "everything out, including the agent calls",
                }],
            }
        },
        "NodeRole": {
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "ec2.amazonaws.com" },
                        "Action": "sts:AssumeRole",
                    }],
                },
                "ManagedPolicyArns": [
                    "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"
                ],
            }
        },
        "NodeProfile": {
            "Type": "AWS::IAM::InstanceProfile",
            "Properties": { "Roles": [{ "Ref": "NodeRole" }] }
        },
    });
    let mut outputs = serde_json::Map::new();
    for node in FLEET {
        let parameter_key = format!("{}Ami", node.logical_id);
        parameters.insert(
            parameter_key.clone(),
            json!({
                "Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                "Default": node.image_parameter,
            }),
        );
        resources[node.logical_id] = json!({
            "Type": "AWS::EC2::Instance",
            "Properties": {
                "ImageId": { "Ref": parameter_key },
                "InstanceType": "t3.micro",
                "SubnetId": { "Ref": "Subnet" },
                "SecurityGroupIds": [{ "Ref": "NodeGroup" }],
                "IamInstanceProfile": { "Ref": "NodeProfile" },
                "Tags": [{ "Key": "Name", "Value": node.logical_id }],
            }
        });
        outputs.insert(
            node.logical_id.to_string(),
            json!({ "Value": { "Ref": node.logical_id } }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": Value::Object(parameters),
        "Resources": resources,
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The reason of every event the stack recorded a FAILURE in, which is where a refused
/// resource's account of itself is.
async fn failure_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (status, events) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "DescribeStackEvents({stack}) must answer 200, got {status} {events}"
    );
    xml_blocks(&events, "member")
        .into_iter()
        .filter(|event| {
            xml_texts(event, "ResourceStatus")
                .first()
                .is_some_and(|reported| reported.ends_with("_FAILED"))
        })
        .filter_map(|event| xml_texts(&event, "ResourceStatusReason").into_iter().next())
        .collect()
}

/// The `InstanceInformation` Systems Manager reports for `instance_id`, or `None` when it
/// reports none.
async fn node_information(router: &MultiServiceRouter, instance_id: &str) -> Option<Value> {
    let (status, body) = ssm(
        router,
        "DescribeInstanceInformation",
        &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance_id] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeInstanceInformation({instance_id}) must answer 200, got {status} {body}"
    );
    body["InstanceInformationList"]
        .as_array()
        .and_then(|reported| reported.first().cloned())
}

/// Look again until Systems Manager reports `instance_id` as a managed node, or [`DEADLINE`]
/// passes.
async fn registered_node(router: &MultiServiceRouter, case: &str, instance_id: &str) -> Value {
    let until = Instant::now() + DEADLINE;
    loop {
        if let Some(reported) = node_information(router, instance_id).await {
            return reported;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to register as a managed node, and \
             DescribeInstanceInformation reported none"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

#[tokio::test]
async fn a_mixed_platform_managed_node_fleet_deploys_and_registers_every_node() {
    let (router, _engine) = router_with_engine();
    let (status, created) = create_stack(
        &router,
        STACK,
        &fleet_template(),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateStack must answer 200 — the stack reports the outcome — got {status} {created}"
    );
    let described = settled_stack(&router, "the managed-node fleet", STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        CREATE_COMPLETE,
        "expected the fleet to deploy to {CREATE_COMPLETE}, got {settled:?} with the failures \
         {:?}",
        failure_reasons(&router, STACK).await
    );

    // Every node's output is the instance id Amazon EC2 minted, and that service reports
    // exactly that instance for it: the only way a client gets the fleet's ids out of its own
    // deployment.
    let mut launched: Vec<(&Node, String)> = Vec::new();
    for node in FLEET {
        let case = node.case;
        let instance = output_value(&described, node.logical_id).unwrap_or_default();
        assert!(
            is_service_assigned_id(&instance, "i"),
            "case {case:?}: expected the instance id Amazon EC2 assigned, got {instance:?}"
        );
        let (status, body) = ec2(
            &router,
            "DescribeInstances",
            &[("InstanceId.1", instance.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeInstances({instance}) must answer 200, got {status} {body}"
        );
        assert_eq!(
            xml_texts(&body, "instanceId"),
            vec![instance.clone()],
            "case {case:?}: expected exactly that one instance, got {body}"
        );
        launched.push((node, instance));
    }

    // ...and each one registers as a managed node reporting the operating system of the image
    // its family's public parameter resolved to.
    for (node, instance) in &launched {
        let case = node.case;
        let reported = registered_node(&router, case, instance).await;
        for (member, expected) in [
            ("PlatformType", node.platform_type),
            ("PlatformName", node.platform_name),
            ("PlatformVersion", node.platform_version),
        ] {
            let held = reported[member].as_str();
            assert_eq!(
                held,
                Some(expected),
                "case {case:?}: expected {member} {expected:?}, got {held:?} in {reported}"
            );
        }
    }

    // The fleet is COUNTED through that view: a read narrowed to the Windows platform reports
    // the Windows nodes of the fleet and no other.
    let (status, body) = ssm(
        &router,
        "DescribeInstanceInformation",
        &json!({ "Filters": [{ "Key": "PlatformTypes", "Values": [PLATFORM_TYPE_WINDOWS] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Windows-narrowed DescribeInstanceInformation must answer 200, got {status} {body}"
    );
    let mut counted: Vec<String> = body["InstanceInformationList"]
        .as_array()
        .map(|reported| {
            reported
                .iter()
                .filter_map(|node| node["InstanceId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    counted.sort();
    let mut expected: Vec<String> = launched
        .iter()
        .filter(|(node, _)| node.platform_type == PLATFORM_TYPE_WINDOWS)
        .map(|(_, instance)| instance.clone())
        .collect();
    expected.sort();
    assert_eq!(
        counted, expected,
        "expected the Windows nodes of the fleet, got {counted:?} against {expected:?} in \
         {body}"
    );
}
