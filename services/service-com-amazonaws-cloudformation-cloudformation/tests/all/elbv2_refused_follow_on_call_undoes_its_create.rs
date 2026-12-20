// SPDX-License-Identifier: CC0-1.0

//! What a stack leaves behind in Elastic Load Balancing when the create of one of its
//! declared load-balancing resources is refused AFTER that service has already made it.
//!
//! RULE: each of these creates is MORE than one call of the owning service — the create
//! itself, and then the calls that put the declared attributes and targets in place, which are
//! members of no create (`ModifyLoadBalancerAttributes`, `ModifyTargetGroupAttributes`,
//! `ModifyListenerAttributes`, `RegisterTargets`) — so a resource whose follow-on call Elastic
//! Load Balancing refuses is TAKEN AWAY again before the refusal is reported: the resource
//! fails before any physical id is recorded, so no rollback would ever reach it, and one left
//! standing would hold the subnets, security groups and gateway the same stack is rolling back
//! and fail their deletes too.
//!
//! The rows differ along what the rule generalises over: WHICH follow-on call is refused and so
//! which resource type it is (a load balancer's attributes, a target group's, a listener's),
//! and which CLASS of refusal that call answers (a destination bucket whose policy grants the
//! delivery nothing, a bucket Amazon S3 holds none of, a prefix that opens with the segment the
//! delivery's own layout owns, a value outside an attribute's documented range).
//!
//! Each row asks for the failed state to be KEPT (`OnFailure=DO_NOTHING`), so what Elastic Load
//! Balancing still holds afterwards is exactly what the create arm left there — nothing a
//! rollback removed on its behalf. The sibling suite
//! ([`crate::elbv2_access_log_grant_decides_the_deploy`]) drives the whole sequence a
//! client sees instead: the same refusal under the default on-failure behaviour, and the
//! identical template whose bucket policy admits the delivery.

use crate::harness::quoted_and_class;
use crate::stack_lifecycle::{
    call, create_stack, elbv2, member, router, settled_stack, xml_blocks, xml_text, xml_texts,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

/// The network every template of these two suites places its load balancer in: a VPC, two
/// subnets of it in two Availability Zones, and the internet gateway a PUBLIC placement needs
/// attached to the VPC — Elastic Load Balancing refuses an internet-facing load balancer in a
/// VPC with none — beside the security group the load balancer is placed in.
pub(crate) const NETWORK: &str = concat!(
    "  Vpc:\n",
    "    Type: AWS::EC2::VPC\n",
    "    Properties:\n",
    "      CidrBlock: 10.9.0.0/16\n",
    "  Igw:\n",
    "    Type: AWS::EC2::InternetGateway\n",
    "  IgwAttachment:\n",
    "    Type: AWS::EC2::VPCGatewayAttachment\n",
    "    Properties:\n",
    "      VpcId: !Ref Vpc\n",
    "      InternetGatewayId: !Ref Igw\n",
    "  SubnetA:\n",
    "    Type: AWS::EC2::Subnet\n",
    "    Properties:\n",
    "      VpcId: !Ref Vpc\n",
    "      CidrBlock: 10.9.1.0/24\n",
    "      AvailabilityZone: us-east-1a\n",
    "  SubnetB:\n",
    "    Type: AWS::EC2::Subnet\n",
    "    Properties:\n",
    "      VpcId: !Ref Vpc\n",
    "      CidrBlock: 10.9.2.0/24\n",
    "      AvailabilityZone: us-east-1b\n",
    "  AlbSecurityGroup:\n",
    "    Type: AWS::EC2::SecurityGroup\n",
    "    Properties:\n",
    "      GroupDescription: the group the load balancer is placed in\n",
    "      VpcId: !Ref Vpc\n",
    "      SecurityGroupIngress:\n",
    "        - IpProtocol: tcp\n",
    "          FromPort: 80\n",
    "          ToPort: 80\n",
    "          CidrIp: 0.0.0.0/0\n",
);

/// The three attributes that say whether a load balancer's access logs are delivered and
/// where, from `LoadBalancerAttribute$Key`'s own catalog.
pub(crate) const ENABLED_ATTRIBUTE: &str = "access_logs.s3.enabled";
pub(crate) const BUCKET_ATTRIBUTE: &str = "access_logs.s3.bucket";
pub(crate) const PREFIX_ATTRIBUTE: &str = "access_logs.s3.prefix";

/// The attribute a target group row drives the rule through, with the range the model's own
/// documentation states for it ("the amount of time ... The range is 0-3600 seconds").
const DEREGISTRATION_DELAY: &str = "deregistration_delay.timeout_seconds";

/// The attribute a listener row drives the rule through, with the range the model's own
/// documentation states for it ("The valid range is 60-6000 seconds").
const TCP_IDLE_TIMEOUT: &str = "tcp.idle_timeout.seconds";

/// The resource a row's declaration brings up in Elastic Load Balancing, and the follow-on
/// call of its create that the row has that service refuse.
enum Shape {
    /// An internet-facing Application Load Balancer whose access-log attributes send its logs
    /// to `bucket` under `prefix` — the write `ModifyLoadBalancerAttributes` carries.
    AccessLogs {
        /// Whether the template declares a bucket of that name at all.
        declares_the_bucket: bool,
        bucket: &'static str,
        prefix: &'static str,
    },
    /// An Application Load Balancer beside a target group whose declared attribute collection
    /// carries `value` for `key` — the write `ModifyTargetGroupAttributes` carries.
    TargetGroupAttribute {
        key: &'static str,
        value: &'static str,
    },
    /// An internal Network Load Balancer, a target group and the listener on it whose declared
    /// attribute collection carries `value` for `key` — the write `ModifyListenerAttributes`
    /// carries.
    ListenerAttribute {
        key: &'static str,
        value: &'static str,
    },
}

/// What a row then asks Elastic Load Balancing for, and must not be answered with.
pub(crate) enum Absent<'a> {
    /// No load balancer under that name.
    LoadBalancerNamed(&'a str),
    /// No target group under that name.
    TargetGroupNamed(&'a str),
    /// No listener at all on the load balancer of that name, which the create DID make.
    ListenersOf(&'a str),
}

/// One row: what it deploys, which logical resource the refusal fails, what that refusal says
/// and what Elastic Load Balancing must hold none of afterwards.
struct Row {
    case: &'static str,
    stack: &'static str,
    shape: Shape,
    /// The logical id whose create the follow-on call failed.
    failed: &'static str,
    /// A fragment of the sentence that service answered, which the envelope quotes.
    says: &'static str,
    absent: Absent<'static>,
}

const ROWS: &[Row] = &[
    Row {
        case: "an access-log destination whose bucket policy grants the delivery nothing",
        stack: "elb-undo-ungranted",
        shape: Shape::AccessLogs {
            declares_the_bucket: true,
            bucket: "elb-undo-ungranted-logs",
            prefix: "",
        },
        failed: "Alb",
        says: "Access Denied for bucket: elb-undo-ungranted-logs",
        absent: Absent::LoadBalancerNamed("elb-undo-ungranted-alb"),
    },
    Row {
        case: "an access-log destination naming a bucket Amazon S3 holds none of",
        stack: "elb-undo-absent",
        shape: Shape::AccessLogs {
            declares_the_bucket: false,
            bucket: "elb-undo-absent-logs",
            prefix: "",
        },
        failed: "Alb",
        says: "S3Bucket: elb-undo-absent-logs does not exist",
        absent: Absent::LoadBalancerNamed("elb-undo-absent-alb"),
    },
    Row {
        case: "an access-log prefix opening with the segment the delivery's layout owns",
        stack: "elb-undo-prefix",
        shape: Shape::AccessLogs {
            declares_the_bucket: true,
            bucket: "elb-undo-prefix-logs",
            prefix: "AWSLogs/mine",
        },
        failed: "Alb",
        says: "cannot start with 'AWSLogs'",
        absent: Absent::LoadBalancerNamed("elb-undo-prefix-alb"),
    },
    Row {
        case: "a target group attribute outside the range its documentation states",
        stack: "elb-undo-group",
        shape: Shape::TargetGroupAttribute {
            key: DEREGISTRATION_DELAY,
            value: "99999",
        },
        failed: "Targets",
        says: "'deregistration_delay.timeout_seconds' value '99999'",
        absent: Absent::TargetGroupNamed("elb-undo-group-tg"),
    },
    Row {
        case: "a listener attribute outside the range its documentation states",
        stack: "elb-undo-listener",
        shape: Shape::ListenerAttribute {
            key: TCP_IDLE_TIMEOUT,
            value: "10",
        },
        failed: "Listener",
        says: "'tcp.idle_timeout.seconds' value '10'",
        absent: Absent::ListenersOf("elb-undo-listener-nlb"),
    },
];

/// The template one row deploys.
fn template_of(row: &Row) -> String {
    match &row.shape {
        Shape::AccessLogs {
            declares_the_bucket,
            bucket,
            prefix,
        } => {
            let declaration = if *declares_the_bucket {
                format!(
                    "  LogsBucket:
    Type: AWS::S3::Bucket
    Properties:
      BucketName: {bucket}
"
                )
            } else {
                String::new()
            };
            format!(
                "Resources:
{declaration}{NETWORK}  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Name: {stack}-alb
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref AlbSecurityGroup
      LoadBalancerAttributes:
        - Key: {ENABLED_ATTRIBUTE}
          Value: \"true\"
        - Key: {BUCKET_ATTRIBUTE}
          Value: {bucket}
        - Key: {PREFIX_ATTRIBUTE}
          Value: \"{prefix}\"
",
                stack = row.stack
            )
        }
        Shape::TargetGroupAttribute { key, value } => format!(
            "Resources:
{NETWORK}  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Name: {stack}-alb
      Type: application
      Scheme: internal
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref AlbSecurityGroup
  Targets:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Name: {stack}-tg
      Port: 80
      Protocol: HTTP
      TargetType: ip
      VpcId: !Ref Vpc
      TargetGroupAttributes:
        - Key: {key}
          Value: \"{value}\"
",
            stack = row.stack
        ),
        Shape::ListenerAttribute { key, value } => format!(
            "Resources:
{NETWORK}  Nlb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Name: {stack}-nlb
      Type: network
      Scheme: internal
      Subnets:
        - !Ref SubnetA
  Targets:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Name: {stack}-tg
      Port: 5000
      Protocol: TCP
      TargetType: ip
      VpcId: !Ref Vpc
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Nlb
      Port: 5000
      Protocol: TCP
      DefaultActions:
        - Type: forward
          TargetGroupArn: !Ref Targets
      ListenerAttributes:
        - Key: {key}
          Value: \"{value}\"
",
            stack = row.stack
        ),
    }
}

/// Every resource row of the stack's event stream that reports a FAILURE, as
/// `<logical id> <status>: <reason>` — what a row quotes when a deployment did not reach what
/// it must.
pub(crate) async fn reported_failures(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    xml_blocks(&body, "member")
        .into_iter()
        .filter_map(|block| {
            let reported = xml_text(&block, "ResourceStatus").unwrap_or_default();
            if !reported.contains("FAILED") {
                return None;
            }
            Some(format!(
                "{} {reported}: {}",
                xml_text(&block, "LogicalResourceId").unwrap_or_default(),
                xml_text(&block, "ResourceStatusReason").unwrap_or_default()
            ))
        })
        .collect()
}

/// The `ResourceStatusReason` the stack's event stream carries for `logical_id` reaching
/// `reached`, or the empty string where it recorded none.
pub(crate) async fn reason_for(
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
    reached: &str,
) -> String {
    let (_, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    xml_blocks(&body, "member")
        .into_iter()
        .find(|block| {
            xml_text(block, "LogicalResourceId").as_deref() == Some(logical_id)
                && xml_text(block, "ResourceStatus").as_deref() == Some(reached)
        })
        .and_then(|block| xml_text(&block, "ResourceStatusReason"))
        .unwrap_or_default()
}

/// The ARN Elastic Load Balancing holds the load balancer `name` under, or `None` where it
/// holds no load balancer of that name.
pub(crate) async fn load_balancer_arn(
    router: &MultiServiceRouter,
    name: &str,
) -> Option<String> {
    let (code, body) = elbv2(
        router,
        "DescribeLoadBalancers",
        &[member("Names.member.1", name)],
    )
    .await;
    if code != 200 {
        return None;
    }
    xml_text(&body, "LoadBalancerArn")
}

/// Hold Elastic Load Balancing to holding none of what the refused create had made.
pub(crate) async fn assert_absent(
    router: &MultiServiceRouter,
    case: &str,
    absent: &Absent<'_>,
) {
    match absent {
        Absent::LoadBalancerNamed(name) => {
            let (code, body) = elbv2(
                router,
                "DescribeLoadBalancers",
                &[member("Names.member.1", name)],
            )
            .await;
            assert_eq!(
                code, 400,
                "case {case:?}: Elastic Load Balancing must hold no load balancer {name:?}, got \
                 {code} with {body}"
            );
            assert!(
                body.contains("LoadBalancerNotFound"),
                "case {case:?}: expected LoadBalancerNotFound for {name:?}, got {body}"
            );
        }
        Absent::TargetGroupNamed(name) => {
            let (code, body) = elbv2(
                router,
                "DescribeTargetGroups",
                &[member("Names.member.1", name)],
            )
            .await;
            assert_eq!(
                code, 400,
                "case {case:?}: Elastic Load Balancing must hold no target group {name:?}, got \
                 {code} with {body}"
            );
            assert!(
                body.contains("TargetGroupNotFound"),
                "case {case:?}: expected TargetGroupNotFound for {name:?}, got {body}"
            );
        }
        Absent::ListenersOf(name) => {
            let arn = load_balancer_arn(router, name).await.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the load balancer {name:?} the create DID make must still be \
                     held by Elastic Load Balancing"
                )
            });
            let (code, body) = elbv2(
                router,
                "DescribeListeners",
                &[member("LoadBalancerArn", &arn)],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeListeners({arn}) must answer 200, got {code} with {body}"
            );
            let held = xml_texts(&body, "ListenerArn");
            assert!(
                held.is_empty(),
                "case {case:?}: the load balancer must carry no listener, got {held:?}"
            );
        }
    }
}

/// RULE: a create whose follow-on call Elastic Load Balancing refused leaves nothing of itself
/// in that service — asserted with the failed state KEPT, so nothing a rollback removed can
/// stand in for the arm having removed it.
#[tokio::test(flavor = "multi_thread")]
async fn a_create_refused_after_it_was_made_leaves_nothing_in_the_owning_service() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so the buckets, networks and load balancers of one row are
        // never what another row's deployment found.
        let router = router();
        let (code, body) = create_stack(
            &router,
            row.stack,
            &template_of(row),
            // The failed state is KEPT — "DO_NOTHING — Do nothing" — so no rollback removes
            // anything, and what that service still holds is the create arm's own doing.
            &[member("OnFailure", "DO_NOTHING")],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} with {body}"
        );

        let described = settled_stack(&router, case, row.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_FAILED,
            "case {case:?}: expected the refused create to settle on {}, got {reached:?}; the \
             failures it reported: {:?}",
            status::CREATE_FAILED,
            reported_failures(&router, row.stack).await
        );

        let reason = reason_for(
            &router,
            row.stack,
            row.failed,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert!(
            quoted.contains(row.says),
            "case {case:?}: expected the reason on {} to quote {:?}, got {quoted:?}",
            row.failed,
            row.says
        );
        assert!(
            !class.is_empty(),
            "case {case:?}: the envelope must name a HandlerErrorCode, got {reason:?}"
        );

        assert_absent(&router, case, &row.absent).await;
    }
}
