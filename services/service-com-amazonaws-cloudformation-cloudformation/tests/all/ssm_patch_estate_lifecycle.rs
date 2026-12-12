// SPDX-License-Identifier: CC0-1.0

//! The patch-management estate a CloudFormation template declares, from `CreateStack` to
//! `DELETE_COMPLETE`: the `AWS::SSM::PatchBaseline` it declares, the patch groups that baseline
//! is registered for, the `AWS::SSM::Association` that applies a patch document over the EC2
//! network the same template builds, and what is left in each owning service once the stack is
//! deleted.
//!
//! Two rules, one estate.
//!
//! RULE (create): **a resource type this service provisions is created in the service that OWNS
//! it by the operation that deploys the template, and the stack's physical id for it is the
//! identifier that service minted — so a template declaring only such types reaches
//! `CREATE_COMPLETE` and every declared resource is readable through its owning service by the
//! identifier the stack published.** A type whose provider is missing fails its resource, and a
//! failed resource takes the whole stack to `ROLLBACK_COMPLETE`, so nothing the template
//! declared survives: the rule is what separates a deployed estate from no estate at all.
//!
//! RULE (delete): **a stack's deletion asks each resource's owning service to take it away in an
//! order that service accepts — a resource after everything that depends on it — so the stack
//! reaches `DELETE_COMPLETE` and nothing it created is still held anywhere.** Amazon EC2 is what
//! makes the order observable (it refuses to delete a VPC while anything still sits in it), and
//! AWS Systems Manager is what makes the completeness observable (an association outliving the
//! stack that owns it would still be applying its document to the estate's nodes).
//!
//! The rows of [`every_declared_patch_baseline_is_created_in_systems_manager`] differ along what
//! the create rule generalises over: whether the declaration states a `Name` of its own or has
//! one generated for it, which operating system the baseline applies to (including a declaration
//! that states none), how many patch groups it is registered for (none, one, two), whether it is
//! made the default baseline of its operating system, and how it approves patches — by naming
//! them, by a rule that selects them, or by both — beside the rejection and filtering properties
//! it carries.
//!
//! The rows of [`deleting_a_patch_managed_estate_releases_every_resource`] differ along what the
//! delete rule generalises over: the resource SET of the estate (whether it carries a patch
//! baseline at all, and how many subnets and route tables sit in its VPC), the dependency DEPTH
//! under the VPC, and the form in which the association selects the nodes it applies to (a tag
//! criterion, or the instance's own id through a `Ref`). Each row reads every identifier the stack
//! published back through the service that owns it — Amazon EC2 for the instance, security group,
//! subnets, route tables, internet gateway and VPC, IAM for the role and instance profile, and
//! Systems Manager for the association and the baseline.
//!
//! Nothing here waits a fixed time: a stack operation's terminal status is a stored due instant,
//! so every deployment and every teardown is LOOKED AT AGAIN until the stack settles or the
//! shared waiter's deadline passes, and no assertion is made about elapsed time.

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2::state::{
    INVALID_GROUP_NOT_FOUND, INVALID_INTERNET_GATEWAY_ID_NOT_FOUND,
    INVALID_ROUTE_TABLE_ID_NOT_FOUND, INVALID_SUBNET_ID_NOT_FOUND, INVALID_VPC_ID_NOT_FOUND,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::ssm;
use crate::dynamodb_table_resources::failure_reasons;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, ec2, iam, is_service_assigned_id, member, output_value,
    router, settled_stack, xml_text,
};

/// The public Systems Manager parameter the estate resolves its image from — a name in AWS's own
/// `/aws/service/` hierarchy, which the published catalog answers for, so no template here names
/// an image id this suite invented.
const IMAGE_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The Availability Zone the estate's subnets are created in.
const ZONE: &str = "us-east-1a";

/// The document a patch-management association applies, and the document the other row's
/// association applies. Both are documents Systems Manager PUBLISHES, so the association
/// resolves against that service's own catalogue rather than against anything a test wrote.
const RUN_PATCH_BASELINE: &str = "AWS-RunPatchBaseline";
const UPDATE_SSM_AGENT: &str = "AWS-UpdateSSMAgent";

/// The tag whose value is a managed node's patch group, as Patch Manager reads it.
const PATCH_GROUP_TAG: &str = "Patch Group";

/// The status a stack that deployed reports, and the one a stack that was deleted reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The operating system a baseline that declares none applies to: "Defines the operating system
/// the patch baseline applies to. The default value is WINDOWS"
/// (`CreatePatchBaselineRequest$OperatingSystem`).
const DEFAULT_OPERATING_SYSTEM: &str = "WINDOWS";

/// The state Amazon EC2 reports an instance in once it has finished terminating one, and how it
/// refuses a read addressing an instance it no longer reports at all.
const TERMINATED: &str = "terminated";
const INVALID_INSTANCE_ID_NOT_FOUND: &str = "InvalidInstanceID.NotFound";

/// The error code Systems Manager answers a read of a patch baseline it does not hold with
/// (`GetPatchBaseline`'s modelled `DoesNotExistException`), and the one it answers a read of an
/// association it does not hold with (`DescribeAssociation`'s modelled
/// `AssociationDoesNotExist`).
const DOES_NOT_EXIST: &str = "DoesNotExistException";
const ASSOCIATION_DOES_NOT_EXIST: &str = "AssociationDoesNotExist";

/// The error code IAM answers a read of an entity it does not hold with.
const NO_SUCH_ENTITY: &str = "NoSuchEntity";

/// The error code a Systems Manager refusal carries, as its awsJson1_1 envelope spells it: the
/// shape name, which the `__type` member carries, possibly behind a namespace.
fn ssm_error_code(body: &Value) -> String {
    let reported = body
        .get("__type")
        .and_then(Value::as_str)
        .or_else(|| body.get("code").and_then(Value::as_str))
        .unwrap_or_default();
    reported
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The baseline Systems Manager holds under `baseline_id`, or the error code it refused the read
/// with.
async fn get_patch_baseline(
    router: &MultiServiceRouter,
    baseline_id: &str,
) -> Result<Value, String> {
    let (status, body) = ssm(
        router,
        "GetPatchBaseline",
        &json!({ "BaselineId": baseline_id }),
    )
    .await;
    if status == 200 {
        Ok(body)
    } else {
        Err(ssm_error_code(&body))
    }
}

/// The baseline Systems Manager reports as the default for `operating_system`, or the error code
/// it refused the read with.
async fn default_patch_baseline(
    router: &MultiServiceRouter,
    operating_system: &str,
) -> Result<Value, String> {
    let (status, body) = ssm(
        router,
        "GetDefaultPatchBaseline",
        &json!({ "OperatingSystem": operating_system }),
    )
    .await;
    if status == 200 {
        Ok(body)
    } else {
        Err(ssm_error_code(&body))
    }
}

/// The association Systems Manager holds under `association_id`, or the error code it refused the
/// read with.
async fn describe_association(
    router: &MultiServiceRouter,
    association_id: &str,
) -> Result<Value, String> {
    let (status, body) = ssm(
        router,
        "DescribeAssociation",
        &json!({ "AssociationId": association_id }),
    )
    .await;
    if status == 200 {
        Ok(body
            .get("AssociationDescription")
            .cloned()
            .unwrap_or(Value::Null))
    } else {
        Err(ssm_error_code(&body))
    }
}

/// Deploy `template` as `stack`, acknowledging the IAM resources it declares, and answer the
/// `DescribeStacks` body the settled stack was reported by — after asserting it settled on
/// `CREATE_COMPLETE`.
async fn deployed(case: &str, router: &MultiServiceRouter, stack: &str, template: &str) -> String {
    let (status, created) = create_stack(router, stack, template, &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200 — the stack reports the outcome — got \
         {status} {created}"
    );
    let described = settled_stack(router, case, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected {CREATE_COMPLETE}, got {settled:?} with the failures {:?}",
        failure_reasons(router, stack).await
    );
    described
}

/// One output of a settled stack, or a panic naming what the stack did report.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish the output {key:?}: {described}")
        })
}

// ---------------------------------------------------------------------------------------------
// The create rule, over the patch baselines a template may declare.
// ---------------------------------------------------------------------------------------------

/// One row of the patch-baseline table.
struct Baseline {
    case: &'static str,
    stack: &'static str,
    /// The properties the `AWS::SSM::PatchBaseline` declares.
    declared: Value,
    /// The operating system Systems Manager must report the baseline applies to.
    operating_system: &'static str,
    /// The patch groups Systems Manager must report the baseline is registered for.
    groups: &'static [&'static str],
    /// The operating system the baseline must be reported as the DEFAULT baseline of, for a row
    /// whose declaration asked for that with `DefaultBaseline`; `None` for a row that did not.
    default_for: Option<&'static str>,
    /// The members `GetPatchBaseline` must report for the baseline, each under its own name.
    reported: Value,
}

fn baselines() -> Vec<Baseline> {
    vec![
        Baseline {
            case: "a named baseline with approval rules, approved patches and one patch group",
            stack: "patch-baseline-named",
            declared: json!({
                "Name": "patch-baseline-named-production",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "Description": "the production baseline",
                "ApprovedPatches": ["kernel", "openssl"],
                "ApprovedPatchesComplianceLevel": "CRITICAL",
                "ApprovedPatchesEnableNonSecurity": true,
                "PatchGroups": ["patch-baseline-named-group"],
                "ApprovalRules": {
                    "PatchRules": [{
                        "PatchFilterGroup": {
                            "PatchFilters": [
                                { "Key": "CLASSIFICATION", "Values": ["Security"] }
                            ]
                        },
                        "ApproveAfterDays": 7,
                        "ComplianceLevel": "CRITICAL",
                        "EnableNonSecurity": true
                    }]
                }
            }),
            operating_system: "AMAZON_LINUX_2023",
            groups: &["patch-baseline-named-group"],
            default_for: None,
            reported: json!({
                "Name": "patch-baseline-named-production",
                "Description": "the production baseline",
                "ApprovedPatches": ["kernel", "openssl"],
                "ApprovedPatchesComplianceLevel": "CRITICAL",
                "ApprovedPatchesEnableNonSecurity": true
            }),
        },
        Baseline {
            case: "a baseline declaring no name of its own, approving by rule alone, for another \
                   operating system, registered for two patch groups and made the default for \
                   that system",
            stack: "patch-baseline-generated",
            declared: json!({
                "OperatingSystem": "UBUNTU",
                "DefaultBaseline": true,
                "RejectedPatches": ["linux-image-generic"],
                "RejectedPatchesAction": "BLOCK",
                "GlobalFilters": {
                    "PatchFilters": [{ "Key": "PRIORITY", "Values": ["required"] }]
                },
                "ApprovalRules": {
                    "PatchRules": [{
                        "PatchFilterGroup": {
                            "PatchFilters": [
                                { "Key": "PRIORITY", "Values": ["required", "important"] }
                            ]
                        },
                        "ApproveAfterDays": 0,
                        "ComplianceLevel": "MEDIUM"
                    }]
                },
                "PatchGroups": ["patch-baseline-generated-a", "patch-baseline-generated-b"]
            }),
            operating_system: "UBUNTU",
            groups: &["patch-baseline-generated-a", "patch-baseline-generated-b"],
            default_for: Some("UBUNTU"),
            reported: json!({
                "RejectedPatches": ["linux-image-generic"],
                "RejectedPatchesAction": "BLOCK"
            }),
        },
        Baseline {
            case: "a baseline approving by naming patches alone, for no stated operating system \
                   and no patch group",
            stack: "patch-baseline-bare",
            declared: json!({
                "Description": "the account's fallback baseline",
                "ApprovedPatches": ["KB5000001"]
            }),
            operating_system: DEFAULT_OPERATING_SYSTEM,
            groups: &[],
            default_for: None,
            reported: json!({
                "Description": "the account's fallback baseline",
                "ApprovedPatches": ["KB5000001"]
            }),
        },
    ]
}

/// The template one baseline row deploys: the declared baseline, and the two return values the
/// type publishes for it.
fn baseline_template(declared: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Baseline": { "Type": "AWS::SSM::PatchBaseline", "Properties": declared }
        },
        "Outputs": {
            "Reference": { "Value": { "Ref": "Baseline" } },
            "Attribute": { "Value": { "Fn::GetAtt": ["Baseline", "Id"] } }
        }
    })
    .to_string()
}

/// RULE (create): every row's stack reaches `CREATE_COMPLETE`, publishes the `pb-…` id Systems
/// Manager minted as the baseline's `Ref` and its `Id` attribute, and that service really holds
/// the baseline the declaration describes under it — registered for exactly the patch groups the
/// declaration named.
#[tokio::test]
async fn every_declared_patch_baseline_is_created_in_systems_manager() {
    for row in baselines() {
        let case = row.case;
        let router = router();
        let described =
            deployed(case, &router, row.stack, &baseline_template(&row.declared)).await;

        let reference = published(case, &described, "Reference");
        let attribute = published(case, &described, "Attribute");
        assert_eq!(
            reference, attribute,
            "case {case:?}: expected Ref and the Id attribute to be the one minted id, got \
             {reference:?} and {attribute:?}"
        );
        assert!(
            is_service_assigned_id(&reference, "pb"),
            "case {case:?}: expected the baseline id Systems Manager mints, got {reference:?}"
        );

        let baseline = get_patch_baseline(&router, &reference)
            .await
            .unwrap_or_else(|code| {
                panic!(
                    "case {case:?}: expected Systems Manager to hold the baseline under the \
                     published id {reference:?}, got the refusal {code:?}"
                )
            });
        assert_eq!(
            baseline.get("BaselineId").and_then(Value::as_str),
            Some(reference.as_str()),
            "case {case:?}: expected the baseline to report the published id, got {baseline}"
        );
        assert_eq!(
            baseline.get("OperatingSystem").and_then(Value::as_str),
            Some(row.operating_system),
            "case {case:?}: expected the baseline to apply to {:?}, got {baseline}",
            row.operating_system
        );
        for (name, expected) in row
            .reported
            .as_object()
            .expect("a row's expected members are an object")
        {
            assert_eq!(
                baseline.get(name),
                Some(expected),
                "case {case:?}: expected the baseline's {name} to be {expected}, got {baseline}"
            );
        }
        // A declaration that names no `Name` has one generated for it the way CloudFormation
        // generates every unnamed resource's name — `<stack>-<logical id>-<unique>` — so the
        // baseline Systems Manager holds is never nameless.
        let name = baseline
            .get("Name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if row.declared.get("Name").is_none() {
            let prefix = format!("{}-Baseline-", row.stack);
            assert!(
                name.starts_with(&prefix),
                "case {case:?}: expected a generated name starting {prefix:?}, got {name:?}"
            );
        }
        // The patch groups the declaration named are REGISTERED with the baseline there: a
        // baseline no group is registered for is a baseline no node is patched against.
        let mut registered: Vec<String> = baseline
            .get("PatchGroups")
            .and_then(Value::as_array)
            .map(|groups| {
                groups
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        registered.sort();
        let mut expected: Vec<String> = row.groups.iter().map(|group| group.to_string()).collect();
        expected.sort();
        assert_eq!(
            registered, expected,
            "case {case:?}: expected the baseline to be registered for {expected:?}, got \
             {registered:?} in {baseline}"
        );
        // ...and a declaration asking for `DefaultBaseline` is the one Patch Manager reports as
        // the default for the baseline's operating system, which is a register of its own.
        if let Some(operating_system) = row.default_for {
            let default = default_patch_baseline(&router, operating_system)
                .await
                .unwrap_or_else(|code| {
                    panic!(
                        "case {case:?}: expected Systems Manager to report a default baseline \
                         for {operating_system}, got the refusal {code:?}"
                    )
                });
            assert_eq!(
                default.get("BaselineId").and_then(Value::as_str),
                Some(reference.as_str()),
                "case {case:?}: expected the declared baseline to be the default for \
                 {operating_system}, got {default}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The delete rule, over the patch-managed estates a template may declare.
// ---------------------------------------------------------------------------------------------

/// How a resource the stack created is read back after the teardown, and what its owning service
/// must answer once the stack has taken it away.
enum Released {
    /// An `ec2Query` read addressing the resource by `member`, refused with `code`.
    Ec2 {
        action: &'static str,
        member: &'static str,
        code: &'static str,
    },
    /// An IAM read addressing the entity by `member`, refused with `NoSuchEntity`.
    Iam {
        action: &'static str,
        member: &'static str,
    },
    /// An Amazon EC2 instance, which that service reports `terminated` once it has finished with
    /// it (and stops reporting at all thereafter).
    TerminatedInstance,
    /// A State Manager association, refused `AssociationDoesNotExist` once it is gone.
    Association,
    /// A patch baseline, refused `DoesNotExistException` once it is gone.
    PatchBaseline,
}

/// One row of the estate table: the template it deploys, and every resource the teardown must
/// have released, as the output carrying its identifier.
struct Estate {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The document the estate's association applies, which is read back before the teardown.
    document: &'static str,
    /// The patch group the estate's host is tagged with, which its baseline — where the row
    /// declares one — must be registered for.
    patch_group: &'static str,
    /// The outputs whose resources must be gone, each with how it is read back.
    released: Vec<(&'static str, Released)>,
}

/// The network every estate row builds: a VPC with an internet gateway, `subnets` public subnets
/// each on a route table of its own, and one security group — the resource set and the dependency
/// depth a client's own estate carries.
fn network(subnets: usize) -> Value {
    let mut resources = json!({
        "Vpc": {
            "Type": "AWS::EC2::VPC",
            "Properties": {
                "CidrBlock": "10.40.0.0/16",
                "EnableDnsSupport": true,
                "EnableDnsHostnames": true
            }
        },
        "Igw": { "Type": "AWS::EC2::InternetGateway" },
        "IgwAttachment": {
            "Type": "AWS::EC2::VPCGatewayAttachment",
            "Properties": {
                "VpcId": { "Ref": "Vpc" },
                "InternetGatewayId": { "Ref": "Igw" }
            }
        },
        "HostGroup": {
            "Type": "AWS::EC2::SecurityGroup",
            "Properties": {
                "GroupDescription": "the patch-managed hosts",
                "VpcId": { "Ref": "Vpc" },
                "SecurityGroupEgress": [
                    { "IpProtocol": "-1", "CidrIp": "0.0.0.0/0", "Description": "out" }
                ]
            }
        }
    });
    for index in 1..=subnets {
        let subnet = format!("Subnet{index}");
        let table = format!("RouteTable{index}");
        let route = format!("Route{index}");
        let association = format!("SubnetAssociation{index}");
        resources[&subnet] = json!({
            "Type": "AWS::EC2::Subnet",
            "Properties": {
                "VpcId": { "Ref": "Vpc" },
                "CidrBlock": format!("10.40.{index}.0/24"),
                "AvailabilityZone": ZONE,
                "MapPublicIpOnLaunch": true
            }
        });
        resources[&table] = json!({
            "Type": "AWS::EC2::RouteTable",
            "Properties": { "VpcId": { "Ref": "Vpc" } }
        });
        resources[&route] = json!({
            "Type": "AWS::EC2::Route",
            "DependsOn": "IgwAttachment",
            "Properties": {
                "RouteTableId": { "Ref": table },
                "DestinationCidrBlock": "0.0.0.0/0",
                "GatewayId": { "Ref": "Igw" }
            }
        });
        resources[&association] = json!({
            "Type": "AWS::EC2::SubnetRouteTableAssociation",
            "Properties": {
                "SubnetId": { "Ref": subnet },
                "RouteTableId": { "Ref": table }
            }
        });
    }
    resources
}

/// The instance profile, role and instance every estate row launches into that network, tagged
/// with the patch group its nodes belong to.
fn host(patch_group: &str) -> Value {
    json!({
        "HostRole": {
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "ec2.amazonaws.com" },
                        "Action": "sts:AssumeRole"
                    }]
                },
                "ManagedPolicyArns": [
                    "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"
                ]
            }
        },
        "HostProfile": {
            "Type": "AWS::IAM::InstanceProfile",
            "Properties": { "Roles": [{ "Ref": "HostRole" }] }
        },
        "Host": {
            "Type": "AWS::EC2::Instance",
            "Properties": {
                "ImageId": { "Ref": "EstateAmi" },
                "InstanceType": "t3.micro",
                "SubnetId": { "Ref": "Subnet1" },
                "SecurityGroupIds": [{ "Ref": "HostGroup" }],
                "IamInstanceProfile": { "Ref": "HostProfile" },
                "Tags": [{ "Key": PATCH_GROUP_TAG, "Value": patch_group }]
            }
        }
    })
}

/// The template of one estate row, assembled from the network, the host, the association the row
/// declares and — where the row carries one — the patch baseline registered for the host's patch
/// group.
fn estate_template(
    subnets: usize,
    patch_group: &str,
    association: Value,
    baseline: bool,
) -> String {
    let mut resources = network(subnets);
    for (logical_id, declared) in host(patch_group)
        .as_object()
        .expect("the host resources are an object")
    {
        resources[logical_id] = declared.clone();
    }
    resources["PatchTask"] = association;
    let mut outputs = json!({
        "VpcId": { "Value": { "Ref": "Vpc" } },
        "IgwId": { "Value": { "Ref": "Igw" } },
        "GroupId": { "Value": { "Fn::GetAtt": ["HostGroup", "GroupId"] } },
        "RoleName": { "Value": { "Ref": "HostRole" } },
        "ProfileName": { "Value": { "Ref": "HostProfile" } },
        "InstanceId": { "Value": { "Ref": "Host" } },
        "AssociationId": { "Value": { "Ref": "PatchTask" } }
    });
    for index in 1..=subnets {
        outputs[format!("Subnet{index}Id")] = json!({
            "Value": { "Ref": format!("Subnet{index}") }
        });
        outputs[format!("RouteTable{index}Id")] = json!({
            "Value": { "Ref": format!("RouteTable{index}") }
        });
    }
    if baseline {
        resources["Baseline"] = json!({
            "Type": "AWS::SSM::PatchBaseline",
            "Properties": {
                "Name": "patch-estate-baseline",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "ApprovedPatchesComplianceLevel": "HIGH",
                "ApprovalRules": {
                    "PatchRules": [{
                        "PatchFilterGroup": {
                            "PatchFilters": [
                                { "Key": "CLASSIFICATION", "Values": ["Security"] }
                            ]
                        },
                        "ApproveAfterDays": 7,
                        "ComplianceLevel": "HIGH"
                    }]
                },
                "PatchGroups": [patch_group]
            }
        });
        outputs["BaselineId"] = json!({ "Value": { "Ref": "Baseline" } });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "EstateAmi": {
                "Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                "Default": IMAGE_PARAMETER
            }
        },
        "Resources": resources,
        "Outputs": outputs
    })
    .to_string()
}

/// The outputs that publish the per-subnet resources of an estate, one entry per subnet a row
/// may declare: the subnet's own id and the id of the route table it sits on, under the keys
/// [`estate_template`] publishes for the same index.
const SUBNET_OUTPUTS: &[(&str, &str)] =
    &[("Subnet1Id", "RouteTable1Id"), ("Subnet2Id", "RouteTable2Id")];

/// The EC2, IAM and Systems Manager resources every estate row must have released, beside the
/// ones a particular row adds.
fn released_network(subnets: usize) -> Vec<(&'static str, Released)> {
    assert!(
        subnets <= SUBNET_OUTPUTS.len(),
        "a row declaring {subnets} subnets needs that many entries in SUBNET_OUTPUTS, which \
         carries {}",
        SUBNET_OUTPUTS.len()
    );
    let mut released: Vec<(&'static str, Released)> = vec![
        ("InstanceId", Released::TerminatedInstance),
        (
            "GroupId",
            Released::Ec2 {
                action: "DescribeSecurityGroups",
                member: "GroupId.1",
                code: INVALID_GROUP_NOT_FOUND,
            },
        ),
        (
            "IgwId",
            Released::Ec2 {
                action: "DescribeInternetGateways",
                member: "InternetGatewayId.1",
                code: INVALID_INTERNET_GATEWAY_ID_NOT_FOUND,
            },
        ),
        (
            "VpcId",
            Released::Ec2 {
                action: "DescribeVpcs",
                member: "VpcId.1",
                code: INVALID_VPC_ID_NOT_FOUND,
            },
        ),
        (
            "RoleName",
            Released::Iam {
                action: "GetRole",
                member: "RoleName",
            },
        ),
        (
            "ProfileName",
            Released::Iam {
                action: "GetInstanceProfile",
                member: "InstanceProfileName",
            },
        ),
        ("AssociationId", Released::Association),
    ];
    // Every subnet the row declared, and the route table it sits on, read back by the outputs
    // that published their ids.
    for (subnet, route_table) in SUBNET_OUTPUTS.iter().take(subnets) {
        released.push((
            subnet,
            Released::Ec2 {
                action: "DescribeSubnets",
                member: "SubnetId.1",
                code: INVALID_SUBNET_ID_NOT_FOUND,
            },
        ));
        released.push((
            route_table,
            Released::Ec2 {
                action: "DescribeRouteTables",
                member: "RouteTableId.1",
                code: INVALID_ROUTE_TABLE_ID_NOT_FOUND,
            },
        ));
    }
    released
}

fn estates() -> Vec<Estate> {
    let mut rows = Vec::new();

    let patch_group = "patch-estate-production";
    let mut released = released_network(1);
    released.push(("BaselineId", Released::PatchBaseline));
    rows.push(Estate {
        case: "a one-subnet estate carrying a patch baseline registered for the host's patch \
               group, whose association applies the patch document by tag",
        stack: "patch-estate-tagged",
        template: estate_template(
            1,
            patch_group,
            json!({
                "Type": "AWS::SSM::Association",
                "Properties": {
                    "Name": RUN_PATCH_BASELINE,
                    "AssociationName": "patch-estate-scan",
                    "Parameters": { "Operation": ["Scan"] },
                    "Targets": [
                        { "Key": format!("tag:{PATCH_GROUP_TAG}"), "Values": [patch_group] }
                    ],
                    "ScheduleExpression": "rate(1 day)"
                }
            }),
            true,
        ),
        document: RUN_PATCH_BASELINE,
        patch_group,
        released,
    });

    rows.push(Estate {
        case: "a two-subnet estate carrying no patch baseline, whose association applies the \
               agent update to the instance by id",
        stack: "patch-estate-by-instance",
        template: estate_template(
            2,
            "patch-estate-staging",
            json!({
                "Type": "AWS::SSM::Association",
                "Properties": {
                    "Name": UPDATE_SSM_AGENT,
                    "Targets": [
                        { "Key": "InstanceIds", "Values": [{ "Ref": "Host" }] }
                    ]
                }
            }),
            false,
        ),
        document: UPDATE_SSM_AGENT,
        patch_group: "patch-estate-staging",
        released: released_network(2),
    });

    rows
}

/// Delete `stack` and look again until it has settled; a deleted stack either reports
/// `DELETE_COMPLETE` or stops resolving by name, and never `DELETE_FAILED`.
async fn torn_down(case: &str, router: &MultiServiceRouter, stack: &str) {
    let (status, body) = call(router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack must answer 200, got {status} {body}"
    );
    let described = settled_stack(router, case, stack).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    assert!(
        described.is_empty() || reported == DELETE_COMPLETE,
        "case {case:?}: expected the teardown to reach {DELETE_COMPLETE}, got {reported:?} with \
         the failures {:?}",
        failure_reasons(router, stack).await
    );
}

/// RULE (delete): every row's estate deploys, its association and baseline are really held by
/// Systems Manager, and the stack's deletion reaches `DELETE_COMPLETE` with every resource
/// released in the service that owns it.
#[tokio::test]
async fn deleting_a_patch_managed_estate_releases_every_resource() {
    for row in estates() {
        let case = row.case;
        let router = router();
        let described = deployed(case, &router, row.stack, &row.template).await;

        // The association really exists in Systems Manager, applying the declared document.
        let association_id = published(case, &described, "AssociationId");
        let association = describe_association(&router, &association_id)
            .await
            .unwrap_or_else(|code| {
                panic!(
                    "case {case:?}: expected Systems Manager to hold the association under \
                     {association_id:?}, got the refusal {code:?}"
                )
            });
        assert_eq!(
            association.get("Name").and_then(Value::as_str),
            Some(row.document),
            "case {case:?}: expected the association to apply {:?}, got {association}",
            row.document
        );

        // ...and so does the baseline, where the row declared one, registered for the group the
        // estate's host is tagged with.
        if let Some(baseline_id) = output_value(&described, "BaselineId") {
            let baseline = get_patch_baseline(&router, &baseline_id)
                .await
                .unwrap_or_else(|code| {
                    panic!(
                        "case {case:?}: expected Systems Manager to hold the baseline under \
                         {baseline_id:?}, got the refusal {code:?}"
                    )
                });
            let groups = baseline.get("PatchGroups").cloned().unwrap_or(Value::Null);
            assert_eq!(
                groups,
                json!([row.patch_group]),
                "case {case:?}: expected the baseline to be registered for the host's patch \
                 group, got {groups} in {baseline}"
            );
        }

        // Every identifier the row reads back after the teardown, taken while the stack still
        // publishes them.
        let addressed: Vec<(&str, String, &Released)> = row
            .released
            .iter()
            .map(|(key, released)| (*key, published(case, &described, key), released))
            .collect();

        torn_down(case, &router, row.stack).await;

        for (key, id, released) in &addressed {
            match released {
                Released::Ec2 {
                    action,
                    member,
                    code,
                } => {
                    let (status, refused) = ec2(&router, action, &[(member, id.as_str())]).await;
                    assert_eq!(
                        (status, xml_text(&refused, "Code").unwrap_or_default()),
                        (400, (*code).to_string()),
                        "case {case:?}: expected {action} on the released {key} ({id}) to be \
                         refused {code}, got {status} {refused}"
                    );
                }
                Released::Iam { action, member } => {
                    let (status, refused) = iam(&router, action, &[(member, id.as_str())]).await;
                    assert_eq!(
                        (status, xml_text(&refused, "Code").unwrap_or_default()),
                        (404, NO_SUCH_ENTITY.to_string()),
                        "case {case:?}: expected {action} on the released {key} ({id}) to be \
                         refused {NO_SUCH_ENTITY}, got {status} {refused}"
                    );
                }
                Released::TerminatedInstance => {
                    let (status, body) =
                        ec2(&router, "DescribeInstances", &[("InstanceId.1", id.as_str())]).await;
                    let refused = xml_text(&body, "Code").unwrap_or_default();
                    let state = xml_text(&body, "name").unwrap_or_default();
                    assert!(
                        (status == 400 && refused == INVALID_INSTANCE_ID_NOT_FOUND)
                            || (status == 200 && state == TERMINATED),
                        "case {case:?}: expected the released {key} ({id}) to be reported \
                         {TERMINATED} or refused {INVALID_INSTANCE_ID_NOT_FOUND}, got {status} \
                         {body}"
                    );
                }
                Released::Association => {
                    let held = describe_association(&router, id).await;
                    assert_eq!(
                        held.as_ref().err().map(String::as_str),
                        Some(ASSOCIATION_DOES_NOT_EXIST),
                        "case {case:?}: expected the released {key} ({id}) to be refused \
                         {ASSOCIATION_DOES_NOT_EXIST}, got {held:?}"
                    );
                }
                Released::PatchBaseline => {
                    let held = get_patch_baseline(&router, id).await;
                    assert_eq!(
                        held.as_ref().err().map(String::as_str),
                        Some(DOES_NOT_EXIST),
                        "case {case:?}: expected the released {key} ({id}) to be refused \
                         {DOES_NOT_EXIST}, got {held:?}"
                    );
                }
            }
        }
    }
}
