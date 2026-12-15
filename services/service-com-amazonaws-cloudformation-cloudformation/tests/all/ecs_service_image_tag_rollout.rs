// SPDX-License-Identifier: CC0-1.0

//! A stack UPDATE that starts a new deployment of the `AWS::ECS::Service` it declares, end to
//! end over the awsQuery wire — the stack's own calls, Amazon ECS's `awsJson1_1` reads and
//! Elastic Load Balancing's target health, all against one engine.
//!
//! RULE under test: **a stack operation is complete only once the service that owns each
//! resource has CARRIED OUT the change, so a resource whose owning service is still applying it
//! holds the stack in progress.** For an `AWS::ECS::Service` that is the service's own
//! deployment: "when you update any of these parameters, Amazon ECS starts new tasks with the
//! new configuration" (`UpdateService`, over the task definition, the network configuration,
//! the platform version and the load balancers among others), and that deployment REPLACES the
//! task set it inherited rather than taking over as the call answers. While it is doing so the
//! service reports the deployment being replaced as one of its own — `Deployment$status`
//! `ACTIVE` is "a service deployment that still has running tasks, but are in the process of
//! being replaced with a new `PRIMARY` deployment", and one "that has been completely replaced"
//! is `INACTIVE` and reported no longer.
//!
//! So a client that waits for the stack to settle and THEN reads the service finds the release
//! live: the tasks running share none with the ones that ran before the update, the service
//! reports the revision the template now declares, and the unchanged target group reports a
//! healthy target for the new task. Nothing here polls the task set after the stack has
//! settled: that the rollout is through by then is the whole of what the rule says.
//!
//! The rows differ along WHICH member of the declaration the update changes, which is what the
//! rule generalises over: a container image tag, which registers a new task-definition revision
//! and moves the service onto it, and the service's own platform version, which starts a
//! deployment of the revision it already runs ("this parameter triggers a new service
//! deployment").
//!
//! Every wait here ends on its CONDITION — a stack status, a healthy target — and each deadline
//! is generous, so a row asserts that something HAPPENS rather than how fast this host runs.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::ecs;
use crate::dynamodb_table_resources::failure_reasons;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, elbv2, output_value, router, settled_stack, xml_text,
};

/// How long a case waits for the load balancer's verdict on the service's target, and how often
/// it looks again. The wait ends on the CONDITION; the deadline only turns a verdict that never
/// arrives into a failure instead of a hang.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// One row: what the update changes, the stack and cluster it deploys under, and the two values
/// of the parameter it changes.
struct Row {
    case: &'static str,
    stack: &'static str,
    cluster: &'static str,
    /// The image tag the container runs, before and after.
    image_tags: (&'static str, &'static str),
    /// The platform version the service runs on, before and after.
    platform_versions: (&'static str, &'static str),
    /// Whether the family's revision 2 is the one the service must end up reporting: a changed
    /// image registers one, while a changed platform version leaves the revision alone.
    second_revision: bool,
}

/// The rows: one per member of the declaration whose change starts a deployment.
const ROWS: &[Row] = &[
    Row {
        case: "a changed container image tag, which registers a new task-definition revision",
        stack: "ecs-rollout-image",
        cluster: "ecs-rollout-image-cluster",
        image_tags: ("latest", "1.30-alpine"),
        platform_versions: ("LATEST", "LATEST"),
        second_revision: true,
    },
    Row {
        case: "a changed platform version on the service itself",
        stack: "ecs-rollout-platform",
        cluster: "ecs-rollout-platform-cluster",
        image_tags: ("1.29", "1.29"),
        platform_versions: ("LATEST", "1.4.0"),
        second_revision: false,
    },
];

/// The family every row's task definition belongs to, and the container it declares.
const FAMILY: &str = "ecs-rollout-family";
const CONTAINER: &str = "app";

/// The template a row deploys: a public network, a Fargate service behind an Application Load
/// Balancer, and the two parameters a row changes. The cluster is named after the row so the
/// rows do not share one.
fn template(row: &Row) -> String {
    format!(
        r#"Parameters:
  ImageTag:
    Type: String
  PlatformVersion:
    Type: String
Resources:
  Vpc:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: 10.0.0.0/16
  Igw:
    Type: AWS::EC2::InternetGateway
  IgwAttachment:
    Type: AWS::EC2::VPCGatewayAttachment
    Properties:
      VpcId: !Ref Vpc
      InternetGatewayId: !Ref Igw
  SubnetA:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.0.1.0/24
      AvailabilityZone: us-east-1a
  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.0.2.0/24
      AvailabilityZone: us-east-1b
  RouteTable:
    Type: AWS::EC2::RouteTable
    Properties:
      VpcId: !Ref Vpc
  DefaultRoute:
    Type: AWS::EC2::Route
    DependsOn: IgwAttachment
    Properties:
      RouteTableId: !Ref RouteTable
      DestinationCidrBlock: 0.0.0.0/0
      GatewayId: !Ref Igw
  SubnetARoutes:
    Type: AWS::EC2::SubnetRouteTableAssociation
    Properties:
      SubnetId: !Ref SubnetA
      RouteTableId: !Ref RouteTable
  SubnetBRoutes:
    Type: AWS::EC2::SubnetRouteTableAssociation
    Properties:
      SubnetId: !Ref SubnetB
      RouteTableId: !Ref RouteTable
  ServiceSecurityGroup:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the tasks behind the load balancer
      VpcId: !Ref Vpc
      SecurityGroupIngress:
        - IpProtocol: tcp
          FromPort: 80
          ToPort: 80
          CidrIp: 0.0.0.0/0
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {cluster}
  TaskDef:
    Type: AWS::ECS::TaskDefinition
    Properties:
      Family: {FAMILY}
      RequiresCompatibilities:
        - FARGATE
      NetworkMode: awsvpc
      Cpu: '256'
      Memory: '512'
      ContainerDefinitions:
        - Name: {CONTAINER}
          Image: !Sub 'public.ecr.aws/docker/library/nginx:${{ImageTag}}'
          Essential: true
          PortMappings:
            - ContainerPort: 80
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref ServiceSecurityGroup
  Tg:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Port: 80
      Protocol: HTTP
      TargetType: ip
      VpcId: !Ref Vpc
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: 80
      Protocol: HTTP
      DefaultActions:
        - Type: forward
          TargetGroupArn: !Ref Tg
  Service:
    Type: AWS::ECS::Service
    DependsOn: Listener
    Properties:
      Cluster: !Ref Cluster
      TaskDefinition: !Ref TaskDef
      DesiredCount: 1
      LaunchType: FARGATE
      PlatformVersion: !Ref PlatformVersion
      LoadBalancers:
        - ContainerName: {CONTAINER}
          ContainerPort: 80
          TargetGroupArn: !Ref Tg
      NetworkConfiguration:
        AwsvpcConfiguration:
          Subnets:
            - !Ref SubnetA
          SecurityGroups:
            - !Ref ServiceSecurityGroup
          AssignPublicIp: ENABLED
Outputs:
  ServiceName:
    Value: !GetAtt Service.Name
  TargetGroupArn:
    Value: !Ref Tg
"#,
        cluster = row.cluster,
    )
}

/// The `Parameters.member.N.*` pairs one deploy of a row carries.
fn supplied(image_tag: &str, platform_version: &str) -> Vec<(String, String)> {
    let mut members = acknowledging_iam(&[]);
    for (position, (key, value)) in [
        ("ImageTag", image_tag),
        ("PlatformVersion", platform_version),
    ]
    .into_iter()
    .enumerate()
    {
        let slot = position + 1;
        members.push((
            format!("Parameters.member.{slot}.ParameterKey"),
            key.to_string(),
        ));
        members.push((
            format!("Parameters.member.{slot}.ParameterValue"),
            value.to_string(),
        ));
    }
    members
}

/// How many targets of `target_group` the load balancer reports `healthy`
/// (`TargetHealth$State`).
async fn healthy_targets(router: &MultiServiceRouter, target_group: &str) -> usize {
    let (status, body) = elbv2(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn".to_string(), target_group.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeTargetHealth, got {status} with {body}"
    );
    body.matches("<State>healthy</State>").count()
}

/// That target group once the load balancer has returned a healthy status for at least one of
/// its targets, looked for until it has.
async fn awaited_healthy_target(router: &MultiServiceRouter, case: &str, target_group: &str) {
    let deadline = Instant::now() + DEADLINE;
    let mut healthy = healthy_targets(router, target_group).await;
    while healthy == 0 && Instant::now() < deadline {
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        healthy = healthy_targets(router, target_group).await;
    }
    assert!(
        healthy >= 1,
        "case {case:?}: expected the target group to report a healthy target, got {healthy}"
    );
}

/// The ARNs of the tasks the service wants RUNNING, as a client reads them.
async fn running_tasks(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    service: &str,
) -> Vec<String> {
    let (status, listed) = ecs(
        router,
        "ListTasks",
        &json!({"cluster": cluster, "serviceName": service, "desiredStatus": "RUNNING"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListTasks, got {status} with {listed}"
    );
    listed["taskArns"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `taskDefinition` Amazon ECS reports for the stack's service.
async fn held_task_definition(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    service: &str,
) -> String {
    let (status, described) = ecs(
        router,
        "DescribeServices",
        &json!({"cluster": cluster, "services": [service]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeServices, got {status} with {described}"
    );
    described["services"][0]["taskDefinition"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// RULE: an `UpdateStack` that starts a new deployment of the service it declares is not
/// complete until Amazon ECS has replaced the task set that deployment inherited — so the tasks
/// the service runs once the stack has settled share none with the ones it ran before, and the
/// same unchanged target group reports a healthy target for them.
#[tokio::test]
async fn a_stack_update_that_redeploys_a_service_settles_once_the_rollout_has() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let body = template(row);

        let (status, answered) = create_stack(
            &router,
            row.stack,
            &body,
            &supplied(row.image_tags.0, row.platform_versions.0)[..],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {answered}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        let reported = xml_text(&described, "StackStatus");
        assert_eq!(
            reported.as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to create, got {reported:?} because {:?}",
            failure_reasons(&router, row.stack).await
        );
        let service = output_value(&described, "ServiceName").unwrap_or_default();
        let target_group = output_value(&described, "TargetGroupArn").unwrap_or_default();

        awaited_healthy_target(&router, case, &target_group).await;
        let before = running_tasks(&router, case, row.cluster, &service).await;
        assert!(
            !before.is_empty(),
            "case {case:?}: expected the deployed service to be running a task, got none"
        );

        // The SAME template, with the parameter the row changes stating another value.
        let mut members = vec![
            ("StackName".to_string(), row.stack.to_string()),
            ("TemplateBody".to_string(), body.clone()),
        ];
        members.extend(supplied(row.image_tags.1, row.platform_versions.1));
        let (status, answered) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {answered}"
        );
        let updated = settled_stack(&router, case, row.stack).await;
        let reported = xml_text(&updated, "StackStatus");
        assert_eq!(
            reported.as_deref(),
            Some("UPDATE_COMPLETE"),
            "case {case:?}: expected the update to complete, got {reported:?} because {:?}",
            failure_reasons(&router, row.stack).await
        );

        // Read ONCE, with no further waiting: the stack reporting the update complete is the
        // claim that the rollout is through.
        let after = running_tasks(&router, case, row.cluster, &service).await;
        assert!(
            !after.is_empty(),
            "case {case:?}: expected the redeployed service to be running a task, got none"
        );
        assert!(
            after.iter().all(|arn| !before.contains(arn)),
            "case {case:?}: expected the update to replace the task set the service was running; \
             before {before:?}, after {after:?}"
        );
        let held = held_task_definition(&router, case, row.cluster, &service).await;
        let expected_revision = if row.second_revision { 2 } else { 1 };
        assert!(
            held.ends_with(&format!("{FAMILY}:{expected_revision}")),
            "case {case:?}: expected the service to report revision {expected_revision} of \
             {FAMILY}, got {held:?}"
        );

        // ...and the SAME target group, unchanged by the update, carries the new task.
        awaited_healthy_target(&router, case, &target_group).await;
    }
}
