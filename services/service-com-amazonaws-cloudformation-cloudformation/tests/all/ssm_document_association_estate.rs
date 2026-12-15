// SPDX-License-Identifier: CC0-1.0

//! The SSM-on-EC2 estate a CloudFormation template declares: the `AWS::SSM::Document` it
//! creates, the `AWS::SSM::Association` that applies that document to the managed node the same
//! template launches, and what AWS Systems Manager then reports about the node and the
//! application — driven end to end over each service's own wire, with CloudFormation, Amazon
//! EC2, IAM and Systems Manager on one engine.
//!
//! RULE: **a deployed association is APPLIED on every managed node its targets select — State
//! Manager runs the command document on each of them through Run Command — so the identifiers
//! the stack publishes resolve in Systems Manager and the application is an invocation of that
//! document on that node, which reaches a terminal status.** Each of those is a polled read a
//! client waits on after `stack_create_complete`: the stack's own status, the association id its
//! outputs carry, the node's `PingStatus`, and the invocation the association's run left. An
//! application Run Command holds no invocation for leaves such a client waiting for a record
//! nothing ever writes.
//!
//! Nothing here waits a fixed time: every stage is a stored due instant, so each read LOOKS
//! AGAIN until the condition holds or a generous deadline passes, and nothing asserts on elapsed
//! time.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::ssm;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, is_service_assigned_id, member, output_value,
    router_with_engine, settled_stack, xml_blocks, xml_text, xml_texts,
};

/// The stack the estate is deployed as.
const STACK: &str = "ssm-document-association-estate";

/// The Availability Zone the estate's subnet is created in.
const ZONE: &str = "us-east-1a";

/// The public Systems Manager parameter the template resolves its image from, so no template
/// here names an image id this suite invented.
const IMAGE_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The status a stack that deployed reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `PingStatus` a managed node whose agent is reporting carries
/// (`InstanceInformation$PingStatus`).
const ONLINE: &str = "Online";

/// The terminal status the association's own progress and its application on the node reach.
const SUCCESS: &str = "Success";

/// The value of the tag the association's target names, which the template puts on the host.
const TARGET_TAG_VALUE: &str = "ssm-association-target";

/// The marker the declared document echoes in the node's guest, which is what proves the
/// document the STACK created is what ran there.
const MARKER: &str = "estate-applied";

/// How long a stage is looked for: generous on purpose, since every stage is a stored due
/// instant that nothing sleeps for.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// The estate's template: the subnet the host sits in, the instance profile its agent registers
/// with, the command document the stack creates, and the association that applies that document
/// to the host by the tag it carries.
fn estate_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "Ami": {
                "Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                "Default": IMAGE_PARAMETER,
            }
        },
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": { "CidrBlock": "10.60.0.0/16", "EnableDnsHostnames": true }
            },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "CidrBlock": "10.60.1.0/24",
                    "AvailabilityZone": ZONE,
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
            "Host": {
                "Type": "AWS::EC2::Instance",
                "Properties": {
                    "ImageId": { "Ref": "Ami" },
                    "InstanceType": "t3.micro",
                    "SubnetId": { "Ref": "Subnet" },
                    "IamInstanceProfile": { "Ref": "NodeProfile" },
                    "Tags": [{ "Key": "Name", "Value": TARGET_TAG_VALUE }],
                }
            },
            "Document": {
                "Type": "AWS::SSM::Document",
                "Properties": {
                    "DocumentType": "Command",
                    "DocumentFormat": "JSON",
                    "Content": {
                        "schemaVersion": "2.2",
                        "description": "echo a marker on the estate's managed node",
                        "mainSteps": [{
                            "action": "aws:runShellScript",
                            "name": "runEcho",
                            "inputs": { "runCommand": [format!("echo {MARKER}")] },
                        }],
                    },
                }
            },
            "Association": {
                "Type": "AWS::SSM::Association",
                "Properties": {
                    "Name": { "Ref": "Document" },
                    "Targets": [{ "Key": "tag:Name", "Values": [TARGET_TAG_VALUE] }],
                }
            },
        },
        "Outputs": {
            "InstanceId": { "Value": { "Ref": "Host" } },
            "DocumentName": { "Value": { "Ref": "Document" } },
            "AssociationId": {
                "Value": { "Fn::GetAtt": ["Association", "AssociationId"] }
            },
        },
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

#[tokio::test]
async fn a_deployed_association_is_applied_on_the_node_the_same_stack_launched() {
    let case = "the document-association estate";
    let (router, _engine) = router_with_engine();
    let (status, created) =
        create_stack(&router, STACK, &estate_template(), &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "CreateStack must answer 200 — the stack reports the outcome — got {status} {created}"
    );
    let described = settled_stack(&router, case, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        CREATE_COMPLETE,
        "expected the estate to deploy to {CREATE_COMPLETE}, got {settled:?} with the failures \
         {:?}",
        failure_reasons(&router, STACK).await
    );

    // Every identifier the next step needs is in the stack's own outputs.
    let instance = output_value(&described, "InstanceId").unwrap_or_default();
    assert!(
        is_service_assigned_id(&instance, "i"),
        "expected the instance id Amazon EC2 assigned, got {instance:?}"
    );
    let document = output_value(&described, "DocumentName").unwrap_or_default();
    assert!(
        !document.is_empty(),
        "expected the name the document was created under, got {document:?}"
    );
    let association_id = output_value(&described, "AssociationId").unwrap_or_default();
    assert!(
        !association_id.is_empty(),
        "expected the association id Systems Manager minted, got {association_id:?}"
    );

    // The host registers as a managed node whose agent is reporting.
    let until = Instant::now() + DEADLINE;
    let ping = loop {
        let (status, body) = ssm(
            &router,
            "DescribeInstanceInformation",
            &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance.clone()] }] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "DescribeInstanceInformation must answer 200, got {status} {body}"
        );
        let reported = body["InstanceInformationList"]
            .as_array()
            .and_then(|list| list.first().cloned());
        if let Some(reported) = reported {
            break reported["PingStatus"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        assert!(
            Instant::now() < until,
            "expected {instance} to register as a managed node"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    };
    assert_eq!(
        ping, ONLINE,
        "expected the node the stack launched to report {ONLINE}"
    );

    // ... the association the stack published settles ...
    let until = Instant::now() + DEADLINE;
    loop {
        let (status, body) = ssm(
            &router,
            "DescribeAssociation",
            &json!({ "AssociationId": association_id.clone() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "DescribeAssociation({association_id}) must answer 200, got {status} {body}"
        );
        let overview = body["AssociationDescription"]["Overview"].clone();
        let reported = overview["Status"].as_str().unwrap_or_default().to_string();
        if reported == SUCCESS || reported == "Failed" {
            assert_eq!(
                reported, SUCCESS,
                "expected the association to settle {SUCCESS}, got {overview}"
            );
            break;
        }
        assert!(
            Instant::now() < until,
            "expected the association to settle, last {overview}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }

    // ... and the run it dispatched is an invocation of the stack's own document on that node,
    // carrying what the document's script wrote in the node's guest.
    let until = Instant::now() + DEADLINE;
    let invocation = loop {
        let (status, body) = ssm(
            &router,
            "ListCommandInvocations",
            &json!({ "InstanceId": instance.clone(), "Details": true }),
        )
        .await;
        assert_eq!(
            status, 200,
            "ListCommandInvocations({instance}) must answer 200, got {status} {body}"
        );
        if let Some(reported) = body["CommandInvocations"]
            .as_array()
            .and_then(|list| list.first().cloned())
        {
            break reported;
        }
        assert!(
            Instant::now() < until,
            "expected the association's application to be an invocation on {instance}, got \
             {body}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    };
    assert_eq!(
        invocation["Status"].as_str(),
        Some(SUCCESS),
        "expected the application to be reported {SUCCESS} — the run was over before this read \
         — got {invocation}"
    );
    assert_eq!(
        invocation["DocumentName"].as_str(),
        Some(document.as_str()),
        "expected the invocation of the document the stack created, got {invocation}"
    );
    let command_id = invocation["CommandId"].as_str().unwrap_or_default().to_string();
    let (status, read) = ssm(
        &router,
        "GetCommandInvocation",
        &json!({ "CommandId": command_id, "InstanceId": instance.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetCommandInvocation must answer 200, got {status} {read}"
    );
    let wrote = read["StandardOutputContent"].as_str().unwrap_or_default();
    assert!(
        wrote.contains(MARKER),
        "expected what the declared document echoed in the guest, got {read}"
    );
}
