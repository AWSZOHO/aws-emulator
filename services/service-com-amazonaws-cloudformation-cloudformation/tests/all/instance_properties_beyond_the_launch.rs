// SPDX-License-Identifier: CC0-1.0

//! The `AWS::EC2::Instance` properties that are members of NO `RunInstances` parameter, driven
//! end to end: the instance a stack declares really carries each of them in the service that
//! owns what the property is about.
//!
//! RULE: every property a resource type publishes is applied through the API of the service
//! that owns the resource — as a member of the create where that call has one, and as the
//! further call that writes it where it has none — so a declaration that states such a
//! property is deployed (or refused by the owning service itself) rather than failed by
//! CloudFormation for a property it declines to apply.
//!
//! Why it matters: a resource failed over a property CloudFormation will not apply takes the
//! whole stack to `ROLLBACK_COMPLETE`, so a client deploying an ordinary SSM-managed node fleet
//! — nodes given a State Manager association, a data volume, tagged launch volumes — gets no
//! estate at all, no identifiers out of its own outputs, and no refusal on any one API call to
//! act on.
//!
//! The rows differ along what the rule generalises over: WHICH call applies the property
//! (`ModifyInstanceAttribute` on Amazon EC2, `AttachVolume` on it, `CreateTags` on the volumes
//! a launch made, `CreateAssociation` on AWS Systems Manager), the owning SERVICE (two of
//! them, on two different wires), the property's SHAPE (a boolean, a list of structures, a list
//! of structures nesting a list of values), and WHEN it can be applied (as soon as the launch
//! answers, or only once Amazon EC2 reports the instance running).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::ssm;
use crate::harness::xml_blocks;
use crate::stack_lifecycle::{
    call, create_stack, ec2, ec2_tag_value, is_service_assigned_id, member, output_value,
    router_with_engine, settled_stack, xml_text, xml_texts,
};

/// The Availability Zone the estate's subnet and its data volume are created in: the Region's
/// first, which offers every instance type the catalog publishes.
const ZONE: &str = "us-east-1a";

/// The public Systems Manager parameter the templates resolve their AMI from — a name in AWS's
/// own `/aws/service/` hierarchy, which the published catalog answers for, so no template here
/// names an image id this suite invented.
const IMAGE_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The status a stack that deployed reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The status a stack whose deletion finished reports.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The refusal wording CloudFormation fails a resource with for a property it does not apply —
/// what no row of this suite may be answered with, since every property it declares is one the
/// type publishes.
const UNAPPLIED: &str = "does not apply";

/// The command document the association rows apply, and the two parameters it declares
/// (`AWS-UpdateSSMAgent`: `version`, and `allowDowngrade`, whose allowed values are the two
/// words) — a document AWS Systems Manager publishes in every account, so no row creates one.
const AGENT_DOCUMENT: &str = "AWS-UpdateSSMAgent";

/// What the rule says the owning service must report for one row's property.
enum Expected {
    /// Amazon EC2 must report this instance ATTRIBUTE with this value.
    Attribute {
        attribute: &'static str,
        value: &'static str,
    },
    /// Every volume the launch created must carry the instance's own tags, which this key and
    /// value is one of.
    VolumeTag {
        key: &'static str,
        value: &'static str,
    },
    /// Amazon EC2 must report a volume attached to the instance at this device.
    Attachment { device: &'static str },
    /// AWS Systems Manager must hold an association of this document for the node, carrying
    /// exactly these parameters.
    Association {
        document: &'static str,
        parameters: Value,
    },
}

/// One row: the instance properties it declares beside the three every row carries, the extra
/// resources its declaration references, and what must then be true in the owning service.
struct Row {
    case: &'static str,
    /// The stack the row is deployed as, so a failure names which row's stack to read.
    stack: &'static str,
    declared: Value,
    /// Resources the row adds to the template beside the network and the instance.
    extra_resources: Value,
    expected: Expected,
}

/// Every property of the type that `RunInstances` has no member for, one row each — and the
/// shapes a declaration writes them in.
///
/// Source: AWS's CloudFormation resource reference for `AWS::EC2::Instance` read against
/// `smithy_query(query="operation",operation="RunInstances")`: `SourceDestCheck`,
/// `SsmAssociations`, `Volumes` and `PropagateTagsToVolumeOnCreation` are the published
/// properties that call takes no member for.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "source/destination checking turned off, the way a NAT instance asks for it",
            stack: "instance-beyond-launch-source-dest-check",
            declared: json!({ "SourceDestCheck": false }),
            extra_resources: json!({}),
            expected: Expected::Attribute {
                attribute: "sourceDestCheck",
                value: "false",
            },
        },
        Row {
            case: "a State Manager association naming a published document and no parameters",
            stack: "instance-beyond-launch-association",
            declared: json!({ "SsmAssociations": [{ "DocumentName": AGENT_DOCUMENT }] }),
            extra_resources: json!({}),
            expected: Expected::Association {
                document: AGENT_DOCUMENT,
                // An association's `Parameters` is the document's own declared parameters
                // RESOLVED, so one made with none reports the default that document declares
                // for each of them (the owning service's
                // `all/association_parameter_defaults.rs` pins the rule).
                parameters: json!({ "version": [""], "allowDowngrade": ["false"] }),
            },
        },
        Row {
            case: "an association whose parameters are the document's own, each a list of \
                   values",
            stack: "instance-beyond-launch-association-parameters",
            declared: json!({
                "SsmAssociations": [{
                    "DocumentName": AGENT_DOCUMENT,
                    "AssociationParameters": [
                        { "Key": "allowDowngrade", "Value": ["true"] },
                        { "Key": "version", "Value": ["3.2.1377.0"] },
                    ],
                }],
            }),
            extra_resources: json!({}),
            expected: Expected::Association {
                document: AGENT_DOCUMENT,
                parameters: json!({
                    "allowDowngrade": ["true"],
                    "version": ["3.2.1377.0"],
                }),
            },
        },
        Row {
            case: "a volume of the same stack attached at the device the declaration names",
            stack: "instance-beyond-launch-attached-volume",
            declared: json!({
                "Volumes": [{ "VolumeId": { "Ref": "Data" }, "Device": "/dev/sdf" }],
            }),
            extra_resources: json!({
                "Data": {
                    "Type": "AWS::EC2::Volume",
                    "Properties": {
                        "AvailabilityZone": ZONE,
                        "Size": 8,
                        "VolumeType": "gp3",
                    },
                },
            }),
            expected: Expected::Attachment { device: "/dev/sdf" },
        },
        Row {
            case: "the volumes the launch creates inheriting the instance's tags",
            stack: "instance-beyond-launch-propagated-tags",
            declared: json!({ "PropagateTagsToVolumeOnCreation": true }),
            extra_resources: json!({}),
            expected: Expected::VolumeTag {
                key: "Fleet",
                value: "managed-nodes",
            },
        },
    ]
}

/// The template of one row: the smallest network an instance can be launched into, the
/// instance the row declares, and whatever extra resources that declaration references.
fn row_template(row: &Row) -> String {
    let mut instance = json!({
        "ImageId": { "Ref": "NodeAmi" },
        "InstanceType": "t3.micro",
        "SubnetId": { "Ref": "Subnet" },
        "Tags": [{ "Key": "Fleet", "Value": "managed-nodes" }],
    });
    if let Value::Object(extra) = &row.declared {
        for (property, value) in extra {
            instance[property] = value.clone();
        }
    }
    let mut resources = json!({
        "Vpc": { "Type": "AWS::EC2::VPC", "Properties": { "CidrBlock": "10.40.0.0/16" } },
        "Subnet": {
            "Type": "AWS::EC2::Subnet",
            "Properties": {
                "VpcId": { "Ref": "Vpc" },
                "CidrBlock": "10.40.1.0/24",
                "AvailabilityZone": ZONE,
            }
        },
        "Node": { "Type": "AWS::EC2::Instance", "Properties": instance },
    });
    if let Value::Object(extra) = &row.extra_resources {
        for (logical_id, resource) in extra {
            resources[logical_id] = resource.clone();
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "NodeAmi": {
                "Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                "Default": IMAGE_PARAMETER,
            }
        },
        "Resources": resources,
        "Outputs": { "NodeId": { "Value": { "Ref": "Node" } } }
    })
    .to_string()
}

/// The reason of every event a stack recorded a FAILURE in, which is where a refused resource's
/// account of itself is.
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

/// Deploy one row and answer the router it ran on beside the instance id the stack published.
async fn deploy(row: &Row) -> (MultiServiceRouter, String) {
    let (router, _engine) = router_with_engine();
    let (status, created) =
        create_stack(&router, row.stack, &row_template(row), &[]).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateStack must answer 200 — the stack reports the outcome — got {status} \
         {created}",
        row.case
    );
    let described = settled_stack(&router, row.case, row.stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    let reasons = failure_reasons(&router, row.stack).await;
    assert!(
        !reasons.iter().any(|reason| reason.contains(UNAPPLIED)),
        "case {:?}: expected every declared property to be applied, got the failures {reasons:?}",
        row.case
    );
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {:?}: expected {CREATE_COMPLETE}, got {settled:?} with the failures {reasons:?}",
        row.case
    );
    let instance = output_value(&described, "NodeId").unwrap_or_default();
    assert!(
        is_service_assigned_id(&instance, "i"),
        "case {:?}: expected the instance id Amazon EC2 assigned, got {instance:?}",
        row.case
    );
    (router, instance)
}

/// What Amazon EC2 reports about the volumes it holds attached to `instance`.
async fn volumes_of(router: &MultiServiceRouter, case: &str, instance: &str) -> String {
    let (status, body) = ec2(
        router,
        "DescribeVolumes",
        &[
            ("Filter.1.Name", "attachment.instance-id"),
            ("Filter.1.Value.1", instance),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeVolumes for {instance} must answer 200, got {status} {body}"
    );
    body
}

#[tokio::test]
async fn every_published_property_the_launch_has_no_member_for_is_applied() {
    for row in rows() {
        let case = row.case;
        let (router, instance) = deploy(&row).await;
        match &row.expected {
            Expected::Attribute { attribute, value } => {
                let (status, body) = ec2(
                    &router,
                    "DescribeInstanceAttribute",
                    &[("InstanceId", instance.as_str()), ("Attribute", attribute)],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DescribeInstanceAttribute({attribute}) must answer 200, got \
                     {status} {body}"
                );
                let reported = xml_blocks(&body, attribute)
                    .first()
                    .and_then(|block| xml_text(block, "value"));
                assert_eq!(
                    reported.as_deref(),
                    Some(*value),
                    "case {case:?}: expected Amazon EC2 to report {attribute} as {value:?}, got \
                     {reported:?} in {body}"
                );
            }
            Expected::VolumeTag { key, value } => {
                let body = volumes_of(&router, case, &instance).await;
                let held = ec2_tag_value(&body, key);
                assert_eq!(
                    held.as_deref(),
                    Some(*value),
                    "case {case:?}: expected the launched volume to carry the instance's \
                     {key:?} tag as {value:?}, got {held:?} in {body}"
                );
                // The whole set the instance carries is inherited, the stack's own keys
                // included — which is what says the tags came off the instance rather than
                // from the declaration's `Tags` alone.
                let stack_tag = ec2_tag_value(&body, "aws:cloudformation:logical-id");
                assert_eq!(
                    stack_tag.as_deref(),
                    Some("Node"),
                    "case {case:?}: expected the launched volume to carry the instance's stack \
                     tags, got {stack_tag:?} in {body}"
                );
            }
            Expected::Attachment { device } => {
                let body = volumes_of(&router, case, &instance).await;
                let devices = xml_texts(&body, "device");
                assert!(
                    devices.iter().any(|held| held == device),
                    "case {case:?}: expected a volume attached to {instance} at {device:?}, got \
                     the devices {devices:?} in {body}"
                );
            }
            Expected::Association {
                document,
                parameters,
            } => {
                let (status, answered) = ssm(
                    &router,
                    "DescribeAssociation",
                    &json!({ "Name": document, "InstanceId": instance }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected Systems Manager to hold the association of \
                     {document} for {instance}, got {status} {answered}"
                );
                let described = &answered["AssociationDescription"];
                assert_eq!(
                    described["InstanceId"].as_str(),
                    Some(instance.as_str()),
                    "case {case:?}: expected the association to be the node's own, got \
                     {described}"
                );
                let held = described
                    .get("Parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                assert_eq!(
                    &held, parameters,
                    "case {case:?}: expected the association parameters {parameters:?}, got \
                     {held:?}"
                );
            }
        }
    }
}

/// RULE, on the way back out: the associations a declaration gave the node are unmade when the
/// stack that made them is deleted, so the deployment leaves nothing of itself behind in the
/// service that owns them.
#[tokio::test]
async fn a_deleted_stack_releases_the_associations_it_gave_the_node() {
    let case = "a deleted stack's State Manager association";
    let row = Row {
        case,
        stack: "instance-beyond-launch-association-released",
        declared: json!({ "SsmAssociations": [{ "DocumentName": AGENT_DOCUMENT }] }),
        extra_resources: json!({}),
        expected: Expected::Association {
            document: AGENT_DOCUMENT,
            parameters: json!({}),
        },
    };
    let (router, instance) = deploy(&row).await;
    let (status, answered) = ssm(
        &router,
        "DescribeAssociation",
        &json!({ "Name": AGENT_DOCUMENT, "InstanceId": instance }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the deployed node to carry the association, got {status} \
         {answered}"
    );

    let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack must answer 200, got {status} {body}"
    );
    let described = settled_stack(&router, case, row.stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert!(
        settled.is_empty() || settled == DELETE_COMPLETE,
        "case {case:?}: expected the deletion to finish, got {settled:?}"
    );
    let (status, answered) = ssm(
        &router,
        "DescribeAssociation",
        &json!({ "Name": AGENT_DOCUMENT, "InstanceId": instance }),
    )
    .await;
    assert_ne!(
        status, 200,
        "case {case:?}: expected the deleted stack to have released the association, Systems \
         Manager still reports {answered}"
    );
}
