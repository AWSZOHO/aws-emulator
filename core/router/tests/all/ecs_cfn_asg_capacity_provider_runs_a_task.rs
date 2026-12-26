// SPDX-License-Identifier: CC0-1.0

//! The ECS-on-EC2 capacity-provider estate deployed DECLARATIVELY and then USED: a
//! CloudFormation stack that declares the container-agent role and its instance profile, a
//! launch template whose user data joins the stack's own cluster, an Auto Scaling group holding
//! one instance, an `AWS::ECS::CapacityProvider` over that group and an
//! `AWS::ECS::ClusterCapacityProviderAssociations` binding the provider to the cluster — and a
//! `RunTask` that places a task on the capacity the stack brought up.
//!
//! RULE under test, from the members the placement is judged by: `ContainerInstance$status`
//! documents `ACTIVE` as the status in which "the container instance can accept tasks",
//! `ContainerInstance$agentConnected` that "only instances connected to an agent can accept
//! task placement requests", `ContainerInstance$capacityProviderName` as "the capacity provider
//! that's associated with the container instance", and `CapacityProviderStrategyItem` that
//! "only capacity providers that are already associated with a cluster ... can be used in a
//! capacity provider strategy":
//!
//! > **An Auto Scaling group a capacity provider binds onto is the cluster's capacity, whoever
//! > created the resources and however the launch names that cluster**: every instance the group
//! > holds registers as an `ACTIVE`, agent-connected container instance of the cluster its own
//! > launch configures the agent with — or, where the launch configures none, of the cluster the
//! > provider binding its group is associated with — reporting the provider as its
//! > `capacityProviderName`, and a placement whose `capacityProviderStrategy` names that provider
//! > lands on one of those instances — `launchType` `EC2` and the registered instance's own
//! > `containerInstanceArn` — reaching `RUNNING`. The estate is then
//! > TORN DOWN: once the caller releases its task, the association, the provider, the group and
//! > the cluster are removed and the stack reaches `DELETE_COMPLETE`.
//!
//! Five crates have to agree for this to hold, which is why the suite lives here:
//! CloudFormation makes every create and delete call, IAM holds the role and the instance
//! profile, Systems Manager publishes the image the launch template names, Amazon EC2 holds that
//! template and the instances, Amazon EC2 Auto Scaling holds the group and launches into it, and
//! Amazon ECS owns the provider, the cluster the instances register into and the task the
//! strategy places. Nothing is written into a store by hand: every assertion reads what one of
//! those services persisted, through its own API.
//!
//! The rows differ along what the rule generalises over: the NETWORK the group launches into —
//! the account's own default VPC, and a VPC the client created itself — WHO resolves the image the
//! launch template boots (the stack, through the Systems Manager parameter type the
//! ECS-optimized AMI is published under, or the client, with its own `GetParameter` call), HOW the
//! launch configures the container agent (a shell script that appends the assignment, a bare
//! configuration line, and a launch template that configures NO cluster at all, which leaves the
//! provider's own association to say which cluster the machine is capacity of), and the SHAPE of
//! the revision the strategy places (one that names `requiresCompatibilities` and a command of its
//! own, and one that names neither).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, elements, form_encode, opt_element};

const REGION: &str = "us-east-1";
const EC2_API_VERSION: &str = "2016-11-15";
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(200);
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

const TERMINAL_CREATE_STATUSES: [&str; 6] = [
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
];

fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_autoscaling_autoscaling_2011_01_01::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(engine),
    );
    router
}

fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

async fn ecs(router: &MultiServiceRouter, operation: &str, request: Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("ecs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The template one row deploys: the estate a client provisions to make an ASG-backed capacity
/// provider usable — the cluster, the container-agent role and its instance profile, the launch
/// template whose user data joins that cluster, the Auto Scaling group holding one instance, the
/// capacity provider over that group, and the association that binds the provider to the cluster
/// as its default strategy.
///
/// The network and the cluster's name arrive as PARAMETERS, and the image as the SSM parameter
/// the ECS-optimized AMI is published under, so the declaration carries the forms a deployment
/// of this pattern really uses.
const TEMPLATE: &str = r##"Parameters:
  ClusterName:
    Type: String
  SubnetId:
    Type: String
  SecurityGroupId:
    Type: String
  ProviderName:
    Type: String
__AMI_PARAMETER__
Resources:
  InstanceRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: "2012-10-17"
        Statement:
          - Effect: Allow
            Action: sts:AssumeRole
            Principal:
              Service:
                - ec2.amazonaws.com
      ManagedPolicyArns:
        - arn:aws:iam::aws:policy/service-role/AmazonEC2ContainerServiceforEC2Role
  InstanceProfile:
    Type: AWS::IAM::InstanceProfile
    Properties:
      Roles:
        - !Ref InstanceRole
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: !Ref ClusterName
  LaunchTemplate:
    Type: AWS::EC2::LaunchTemplate
    Properties:
      LaunchTemplateData:
        ImageId: !Ref AmiId
        InstanceType: t3.micro
        SecurityGroupIds:
          - !Ref SecurityGroupId
        IamInstanceProfile:
          Arn: !GetAtt InstanceProfile.Arn
__USER_DATA__
  Group:
    Type: AWS::AutoScaling::AutoScalingGroup
    Properties:
      MinSize: "1"
      MaxSize: "1"
      DesiredCapacity: "1"
      VPCZoneIdentifier:
        - !Ref SubnetId
      LaunchTemplate:
        LaunchTemplateId: !Ref LaunchTemplate
        Version: !GetAtt LaunchTemplate.LatestVersionNumber
  Provider:
    Type: AWS::ECS::CapacityProvider
    Properties:
      Name: !Ref ProviderName
      AutoScalingGroupProvider:
        AutoScalingGroupArn: !Ref Group
        ManagedScaling:
          Status: ENABLED
          TargetCapacity: 100
        ManagedTerminationProtection: DISABLED
  Associations:
    Type: AWS::ECS::ClusterCapacityProviderAssociations
    Properties:
      Cluster: !Ref Cluster
      CapacityProviders:
        - !Ref Provider
      DefaultCapacityProviderStrategy:
        - CapacityProvider: !Ref Provider
          Weight: 1
"##;

async fn settled_stack(router: &MultiServiceRouter, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "cloudformation",
            "2010-05-15",
            "DescribeStacks",
            &[("StackName", stack)],
        )
        .await;
        assert_eq!(status, 200, "DescribeStacks answered {status}: {body}");
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if TERMINAL_CREATE_STATUSES.contains(&reported.as_str()) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "the stack never settled; last status {reported:?} in {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// How the stack NAMES the image its launch template boots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ami {
    /// The stack resolves it itself, through the Systems Manager parameter type the
    /// ECS-optimized AMI is published under.
    StackResolved,
    /// The CLIENT resolves it with its own `GetParameter` call and passes the image id in as a
    /// plain `String` parameter.
    ClientResolved,
}

/// One row of the table: the NETWORK the capacity is placed in — the rule holds whoever made
/// the subnet the Auto Scaling group launches into — and the names this row's own resources
/// take so no two rows collide.
struct Row {
    case: &'static str,
    /// `Some(cidr)` for a VPC the client creates itself and places the group in; `None` for the
    /// account's own default VPC, which a deployment that creates no network uses.
    own_vpc: Option<&'static str>,
    /// Who resolves the image the launch template boots.
    ami: Ami,
    /// The user-data document the launch template carries, as the template spells it, or `None`
    /// for a launch template that carries NONE: the rule is about which cluster the machine is
    /// capacity of, and a launch that configures the agent with no cluster at all is capacity of
    /// the cluster the provider binding its group is associated with.
    user_data: Option<&'static str>,
    /// Whether the revision the row places names `requiresCompatibilities` at all: a `bridge`
    /// revision that names none is an EC2 revision, so the placement is the same placement.
    names_compatibilities: bool,
    /// Whether the one container of that revision carries a `command` of its own, or runs the
    /// image's own entry point.
    names_command: bool,
    stack: &'static str,
    cluster: &'static str,
    provider: &'static str,
    family: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the account's own default network",
        own_vpc: None,
        ami: Ami::StackResolved,
        user_data: Some(r"#!/bin/bash\necho ECS_CLUSTER=${Cluster} >> /etc/ecs/ecs.config\n"),
        names_compatibilities: true,
        names_command: true,
        stack: "cfncpdefaultstack",
        cluster: "cfncpdefaultcluster",
        provider: "cfncpdefaultprovider",
        family: "cfncpdefaulttask",
    },
    Row {
        case: "a VPC the client created itself",
        own_vpc: Some("10.91.0.0/16"),
        ami: Ami::StackResolved,
        user_data: Some(r"#!/bin/bash\necho ECS_CLUSTER=${Cluster} >> /etc/ecs/ecs.config\n"),
        names_compatibilities: true,
        names_command: true,
        stack: "cfncpownstack",
        cluster: "cfncpowncluster",
        provider: "cfncpownprovider",
        family: "cfncpowntask",
    },
    Row {
        case: "a client-resolved image and a bare agent configuration line",
        own_vpc: None,
        ami: Ami::ClientResolved,
        user_data: Some(r"echo ECS_CLUSTER=${ClusterName} >> /etc/ecs/ecs.config\n"),
        names_compatibilities: false,
        names_command: true,
        stack: "cfncpbarestack",
        cluster: "cfncpbarecluster",
        provider: "cfncpbareprovider",
        family: "cfncpbaretask",
    },
    Row {
        case: "a revision that names neither its compatibilities nor a command",
        own_vpc: None,
        ami: Ami::ClientResolved,
        user_data: Some(r"echo ECS_CLUSTER=${ClusterName} >> /etc/ecs/ecs.config\n"),
        names_compatibilities: false,
        names_command: false,
        stack: "cfncpplainstack",
        cluster: "cfncpplaincluster",
        provider: "cfncpplainprovider",
        family: "cfncpplaintask",
    },
    Row {
        case: "a launch template that configures the agent with no cluster at all",
        own_vpc: None,
        ami: Ami::ClientResolved,
        user_data: None,
        names_compatibilities: true,
        names_command: true,
        stack: "cfncpnouserdatastack",
        cluster: "cfncpnouserdatacluster",
        provider: "cfncpnouserdataprovider",
        family: "cfncpnouserdatatask",
    },
];

/// The template this row deploys: [`TEMPLATE`] with the image parameter the row names the
/// image through and the user-data document it carries put in.
fn template_for(row: &Row) -> String {
    let ami = match row.ami {
        Ami::StackResolved => {
            "  AmiId:\n    Type: AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>\n    \
             Default: /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id"
        }
        Ami::ClientResolved => "  AmiId:\n    Type: String",
    };
    let user_data = match row.user_data {
        Some(document) => {
            format!("        UserData:\n          Fn::Base64: !Sub \"{document}\"")
        }
        None => String::new(),
    };
    TEMPLATE
        .replace("__AMI_PARAMETER__", ami)
        .replace("__USER_DATA__", &user_data)
}

/// The image id AWS Systems Manager publishes the ECS-optimized AMI under, read the way a
/// client resolves it before it configures a launch.
async fn published_image(router: &MultiServiceRouter, case: &str) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ssm.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "AmazonSSM.GetParameter")
        .header("authorization", authorization("ssm"))
        .body(Bytes::from(
            json!({ "Name": "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id" })
                .to_string(),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    parsed["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a published image id, got {parsed}"))
        .to_string()
}

/// The subnet the group launches into and the security group its instances carry, read out of
/// Amazon EC2 itself: either the account's own default network, or one this row creates.
async fn network(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let case = row.case;
    let vpc = match row.own_vpc {
        None => {
            let (_, described) = query(
                router,
                "ec2",
                EC2_API_VERSION,
                "DescribeVpcs",
                &[("Filter.1.Name", "isDefault"), ("Filter.1.Value.1", "true")],
            )
            .await;
            elements(&described, "vpcId")
                .first()
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: the account must hold a default VPC"))
        }
        Some(cidr) => {
            let (status, created) = query(
                router,
                "ec2",
                EC2_API_VERSION,
                "CreateVpc",
                &[("CidrBlock", cidr)],
            )
            .await;
            assert_eq!(status, 200, "case {case:?}: CreateVpc answered {created}");
            element(&created, "vpcId")
        }
    };
    let subnet = match row.own_vpc {
        None => {
            let (_, described) = query(
                router,
                "ec2",
                EC2_API_VERSION,
                "DescribeSubnets",
                &[
                    ("Filter.1.Name", "vpc-id"),
                    ("Filter.1.Value.1", &vpc),
                    ("Filter.2.Name", "default-for-az"),
                    ("Filter.2.Value.1", "true"),
                ],
            )
            .await;
            elements(&described, "subnetId")
                .first()
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: the default VPC must hold a subnet"))
        }
        Some(cidr) => {
            let block = cidr.replace("0.0/16", "1.0/24");
            let (status, created) = query(
                router,
                "ec2",
                EC2_API_VERSION,
                "CreateSubnet",
                &[
                    ("VpcId", &vpc),
                    ("CidrBlock", &block),
                    ("AvailabilityZone", &format!("{REGION}a")),
                ],
            )
            .await;
            assert_eq!(status, 200, "case {case:?}: CreateSubnet answered {created}");
            element(&created, "subnetId")
        }
    };
    // "AWS creates a default security group for every VPC": the group an instance launched into
    // that VPC carries when its launch names none of its own.
    let (_, groups) = query(
        router,
        "ec2",
        EC2_API_VERSION,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", &vpc),
            ("Filter.2.Name", "group-name"),
            ("Filter.2.Value.1", "default"),
        ],
    )
    .await;
    let security_group = elements(&groups, "groupId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {vpc} must hold a default security group"));
    (subnet, security_group)
}

#[tokio::test]
async fn a_cfn_declared_asg_capacity_provider_yields_capacity_and_runs_a_task() {
    for row in ROWS {
        deploy_and_place(row).await;
    }
}

async fn deploy_and_place(row: &Row) {
    let router = build_router();
    let case = row.case;
    let cluster = row.cluster;
    let provider = row.provider;
    let stack = row.stack;
    let family = row.family;
    let (subnet, security_group) = network(&router, row).await;
    let body = template_for(row);
    let mut members = vec![
        ("StackName", stack.to_string()),
        ("TemplateBody", body),
        ("Capabilities.member.1", "CAPABILITY_IAM".to_string()),
        ("OnFailure", "DELETE".to_string()),
        ("Parameters.member.1.ParameterKey", "ClusterName".to_string()),
        ("Parameters.member.1.ParameterValue", cluster.to_string()),
        (
            "Parameters.member.2.ParameterKey",
            "ProviderName".to_string(),
        ),
        ("Parameters.member.2.ParameterValue", provider.to_string()),
        ("Parameters.member.3.ParameterKey", "SubnetId".to_string()),
        ("Parameters.member.3.ParameterValue", subnet.clone()),
        (
            "Parameters.member.4.ParameterKey",
            "SecurityGroupId".to_string(),
        ),
        (
            "Parameters.member.4.ParameterValue",
            security_group.clone(),
        ),
    ];
    if row.ami == Ami::ClientResolved {
        members.push(("Parameters.member.5.ParameterKey", "AmiId".to_string()));
        members.push((
            "Parameters.member.5.ParameterValue",
            published_image(&router, case).await,
        ));
    }
    let members: Vec<(&str, &str)> = members
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();

    let (status, created) = query(
        &router,
        "cloudformation",
        "2010-05-15",
        "CreateStack",
        &members,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status}: {created}"
    );

    let described = settled_stack(&router, stack).await;
    let reported_status = element(&described, "StackStatus");
    assert_eq!(
        reported_status, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to deploy, got {reported_status:?} in {described}"
    );

    // The capacity the stack provisioned: an ACTIVE, agent-connected container instance.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let instance_arn = loop {
        let (status, listed) = ecs(
            &router,
            "ListContainerInstances",
            json!({"cluster": cluster, "status": "ACTIVE"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListContainerInstances answered {status}: {listed}"
        );
        let arns = listed["containerInstanceArns"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(first) = arns.first().and_then(Value::as_str) {
            // The group holds exactly one instance, so the cluster holds exactly one
            // registration of it: a second would be capacity nothing launched.
            assert_eq!(
                arns.len(),
                1,
                "case {case:?}: expected one registered instance, got {listed}"
            );
            break first.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no ACTIVE, agent-connected container instance registered to \
             {cluster}, got {listed}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };

    let (status, described_instances) = ecs(
        &router,
        "DescribeContainerInstances",
        json!({"cluster": cluster, "containerInstances": [instance_arn.clone()]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeContainerInstances answered {status}: {described_instances}"
    );
    let reported = &described_instances["containerInstances"][0];
    assert_eq!(
        reported["agentConnected"].as_bool(),
        Some(true),
        "case {case:?}: expected a connected agent, got {described_instances}"
    );
    assert_eq!(
        reported["status"].as_str(),
        Some("ACTIVE"),
        "case {case:?}: expected status ACTIVE, got {described_instances}"
    );
    assert_eq!(
        reported["capacityProviderName"].as_str(),
        Some(provider),
        "case {case:?}: expected the instance to name {provider}, got {described_instances}"
    );
    // The registration is BACKED: the machine under it is an instance of the account that the
    // group the provider binds onto holds, which Amazon EC2 Auto Scaling reports itself.
    let ec2_instance_id = reported["ec2InstanceId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the registration must name its machine, got {described_instances}")
        })
        .to_string();
    let (_, held) = query(
        &router,
        "autoscaling",
        "2011-01-01",
        "DescribeAutoScalingGroups",
        &[],
    )
    .await;
    assert!(
        elements(&held, "InstanceId").contains(&ec2_instance_id),
        "case {case:?}: expected {ec2_instance_id} among the group's instances, got {held}"
    );
    // And that machine is IN SERVICE in its group and RUNNING in Amazon EC2: the capacity a
    // client waits on before it places anything is reported by every service that owns part of
    // it, not only by Amazon ECS.
    assert_eq!(
        elements(&held, "LifecycleState").first().map(String::as_str),
        Some("InService"),
        "case {case:?}: expected the group's instance in service, got {held}"
    );
    assert_eq!(
        elements(&held, "HealthStatus").first().map(String::as_str),
        Some("Healthy"),
        "case {case:?}: expected the group's instance healthy, got {held}"
    );
    let (_, machines) = query(
        &router,
        "ec2",
        EC2_API_VERSION,
        "DescribeInstances",
        &[("InstanceId.1", &ec2_instance_id)],
    )
    .await;
    assert_eq!(
        elements(&machines, "name").first().map(String::as_str),
        Some("running"),
        "case {case:?}: expected {ec2_instance_id} running, got {machines}"
    );
    let (_, checks) = query(
        &router,
        "ec2",
        EC2_API_VERSION,
        "DescribeInstanceStatus",
        &[("InstanceId.1", &ec2_instance_id)],
    )
    .await;
    // Each of the machine's two status checks reports its reachability `passed` and the check
    // itself `ok`, in the order the answer nests them (`instanceStatus`, then `systemStatus`).
    assert_eq!(
        elements(&checks, "status"),
        vec![
            "passed".to_string(),
            "ok".to_string(),
            "passed".to_string(),
            "ok".to_string()
        ],
        "case {case:?}: expected the machine's status checks to pass, got {checks}"
    );

    let mut container = json!({
        "name": "app",
        "image": "public.ecr.aws/docker/library/busybox:1.36",
        "memory": 128,
        "essential": true
    });
    if row.names_command {
        container["command"] = json!(["sh", "-c", "sleep 300"]);
    }
    let mut revision = json!({
        "family": family,
        "networkMode": "bridge",
        "containerDefinitions": [container]
    });
    if row.names_compatibilities {
        revision["requiresCompatibilities"] = json!(["EC2"]);
    }
    let (status, registered) = ecs(&router, "RegisterTaskDefinition", revision).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RegisterTaskDefinition answered {status}: {registered}"
    );

    let (status, run) = ecs(
        &router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": family,
            "count": 1,
            "capacityProviderStrategy": [{"capacityProvider": provider, "weight": 1}]
        }),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: RunTask answered {status}: {run}");
    assert!(
        run["failures"].as_array().is_none_or(|list| list.is_empty()),
        "case {case:?}: expected no failures from RunTask, got {run}"
    );
    let task_arn = run["tasks"][0]["taskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task from RunTask, got {run}"))
        .to_string();

    let deadline = Instant::now() + SETTLE_DEADLINE;
    let task = loop {
        let (status, described) = ecs(
            &router,
            "DescribeTasks",
            json!({"cluster": cluster, "tasks": [task_arn.clone()]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeTasks answered {status}: {described}"
        );
        let task = described["tasks"][0].clone();
        if task["lastStatus"].as_str() == Some("RUNNING") {
            break task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the placed task never reached RUNNING, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    assert_eq!(
        task["launchType"].as_str(),
        Some("EC2"),
        "case {case:?}: expected the EC2 launch type, got {task}"
    );
    assert_eq!(
        task["containerInstanceArn"].as_str(),
        Some(instance_arn.as_str()),
        "case {case:?}: expected the task to name {instance_arn}, got {task}"
    );

    // The teardown a declarative client ends with: the task is RELEASED, and the stack then
    // goes away — the association the provider holds is dropped for a task the caller has
    // stopped, without waiting for the stop itself to be carried out.
    let (status, stopped) = ecs(
        &router,
        "StopTask",
        json!({"cluster": cluster, "task": task_arn.clone(), "reason": "the deployment is done"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopTask answered {status}: {stopped}"
    );

    let (status, deleted) = query(
        &router,
        "cloudformation",
        "2010-05-15",
        "DeleteStack",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack answered {status}: {deleted}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = query(
            &router,
            "cloudformation",
            "2010-05-15",
            "DescribeStacks",
            &[("StackName", stack)],
        )
        .await;
        if status != 200 {
            break;
        }
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if reported == "DELETE_COMPLETE" {
            break;
        }
        if reported == "DELETE_FAILED" || Instant::now() >= deadline {
            panic!(
                "case {case:?}: expected the stack to tear down, last status {reported:?} in \
                 {body}"
            );
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}
