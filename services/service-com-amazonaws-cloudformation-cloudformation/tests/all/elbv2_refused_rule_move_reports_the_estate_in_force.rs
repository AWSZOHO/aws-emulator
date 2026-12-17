// SPDX-License-Identifier: CC0-1.0

//! What a stack REPORTS once an operation on it has settled: after a create, after an update
//! a resource REFUSED, and after one it applied.
//!
//! RULE under test: **a stack reports the configuration IN FORCE — every output its template
//! declares is reported WITH the value that configuration resolves it to, and an update a
//! resource refused installs nothing, so the stack that rolled back reports the outputs, the
//! resources and the live answer its last COMPLETED operation left, while the next update,
//! which nothing refuses, is applied in place and reported instead.**
//!
//! Why it matters: a client reads a deployment's results out of `Outputs` — "the key name and
//! the value of a stack's output", one entry per output the template declares — and then drives
//! the estate at the identifiers it read. An output reported with a key and NO value makes that
//! read fail on the member it was taken for, and a rolled-back stack that reports a different
//! identifier (or none) makes a refused change indistinguishable from an applied one. The rule
//! covers both reads together because they are what a client does after EVERY settled
//! operation, including the one that failed.
//!
//! What this suite adds beside its siblings: `elbv2_rule_priority_collision_update_lifecycle`
//! drives the same refusal and rollback and reads the outputs of the CREATE alone;
//! `elbv2_stack_replacement_and_deletion_protection` drives the replacement legs. Neither reads
//! the stack's `Outputs` BACK at the statuses the later operations settle in — which is the
//! read a client takes to learn whether the refused change left its handles where they were —
//! and neither deploys the estate outside the Region these suites otherwise use. Both are rows
//! here.
//!
//! The rows differ along what the rule generalises over: the REGION the estate is deployed in
//! (a stack lives in the Region it was created in, and the load balancer, listener and rules it
//! declares are read back there), and the priority the refused move asks for — one in the
//! middle of the range and the lowest a rule may hold (`RulePriority` range 1..50000,
//! `smithy_query(query="operation",operation="CreateRule")`) — beside the free priority the
//! following move lands on, below and above the rule that blocked the first one.

use std::time::{Duration, Instant};

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::elbv2_resource_provisioning::{output, outputs_of};
use crate::elbv2_stack_replacement_and_deletion_protection::kept_alive;
use crate::harness::{
    call_in, failed_resource_reason, member, quoted_and_class, router, settled_stack, xml_text,
};
use crate::stack_lifecycle::{elbv2_in, list_members};

/// How long a case looks for a condition — the answers the published address gives — before it
/// reports that nothing will ever satisfy it. Generous on purpose: it is only the backstop that
/// turns a hang into a readable failure, and every wait below is on the CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between two looks.
const LOOK: Duration = Duration::from_millis(50);

/// How many answers in a row the published address must give before a case takes a body as the
/// configuration in force: one read could come out of any rule order, a run cannot.
const AGREEING: usize = 5;

/// The `HandlerErrorCode` a resource handler classifies a place another resource already holds
/// under — one of CloudFormation's own closed set, and the clause a client branches on whatever
/// sentence the owning service worded its refusal with.
const TAKEN_PLACE_CLASS: &str = "AlreadyExists";

/// The bodies the two rules render: what the moved rule is created with, what every update asks
/// it to render instead, and the sibling's own.
const CREATED_BODY: &str = "a1";
const UPDATED_BODY: &str = "a2";
const SIBLING_BODY: &str = "b1";

/// The priority the moved rule is created at, and the path BOTH rules match — so the two really
/// compete and the priority decides which of them answers.
const CREATED_PRIORITY: i64 = 10;
const PATH: &str = "/a";

/// The outputs every row's template declares, which the stack must therefore report — each with
/// a value — at every status an operation on it settles in.
const DECLARED_OUTPUTS: [&str; 5] = [
    "AlbDns",
    "ListenerArn",
    "TargetGroupArn",
    "RuleAArn",
    "RuleBArn",
];

/// One row: the Region the estate is deployed in, the stack's name, the priority its sibling
/// rule holds (which is the priority the refused move asks for), and the free priority the
/// following move lands on.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    sibling_priority: i64,
    free_priority: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a move onto the sibling's priority, then onto a free one below it",
        region: "us-east-1",
        stack: "reported-estate-mid",
        sibling_priority: 20,
        free_priority: 15,
    },
    // The lowest priority a rule may evaluate at, held by the sibling, in another Region: the
    // free priority the second move lands on is ABOVE it, so the sibling then answers the path.
    Row {
        case: "a move onto the lowest priority a rule may hold, then onto a free one above it, \
               in another Region",
        region: "us-west-2",
        stack: "reported-estate-low",
        sibling_priority: 1,
        free_priority: 7,
    },
];

impl Row {
    /// The body the published address serves at the shared path while the moved rule evaluates
    /// at `priority` rendering `body`: the rules are evaluated from the lowest priority value
    /// upwards, so the lower of the two answers.
    fn served_with(&self, priority: i64, body: &'static str) -> &'static str {
        match priority < self.sibling_priority {
            true => body,
            false => SIBLING_BODY,
        }
    }
}

/// The template of one row: the network the load balancer is placed in — its own VPC, two
/// subnets in two of that Region's Availability Zones, the internet gateway a public placement
/// needs with its attachment, a route table carrying the default route and a security group open
/// on the listener's port — an internet-facing Application Load Balancer, a target group, an
/// HTTP:80 listener answering a fixed 404 by default, and the two rules that compete for
/// [`PATH`].
fn template_of(row: &Row, first_priority: i64, first_body: &str) -> String {
    let stack = row.stack;
    let region = row.region;
    format!(
        "Resources:
  Vpc:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: 10.7.0.0/16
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
      CidrBlock: 10.7.1.0/24
      AvailabilityZone: {region}a
  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: 10.7.2.0/24
      AvailabilityZone: {region}b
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
  Sg:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the group the load balancer is placed in
      VpcId: !Ref Vpc
      SecurityGroupIngress:
        - IpProtocol: tcp
          FromPort: 80
          ToPort: 80
          CidrIp: 0.0.0.0/0
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Name: {stack}-alb
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref Sg
  Targets:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Name: {stack}-tg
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
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: '404'
            ContentType: text/plain
            MessageBody: no rule matched
{moved}{sibling}Outputs:
  AlbDns:
    Value: !GetAtt Alb.DNSName
  ListenerArn:
    Value: !Ref Listener
  TargetGroupArn:
    Value: !Ref Targets
  RuleAArn:
    Value: !Ref RuleA
  RuleBArn:
    Value: !Ref RuleB
",
        moved = rule_of("RuleA", first_priority, first_body),
        sibling = rule_of("RuleB", row.sibling_priority, SIBLING_BODY),
    )
}

/// One rule declaration: the same path as its sibling, a fixed response of its own.
fn rule_of(logical_id: &str, priority: i64, body: &str) -> String {
    format!(
        "  {logical_id}:
    Type: AWS::ElasticLoadBalancingV2::ListenerRule
    Properties:
      ListenerArn: !Ref Listener
      Priority: {priority}
      Conditions:
        - Field: path-pattern
          Values:
            - {PATH}
      Actions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: '200'
            ContentType: text/plain
            MessageBody: {body}
"
    )
}

/// Submit `action` with the template that places the moved rule at `priority` rendering `body`,
/// wait for the stack to settle, and answer (the settled `StackStatus`, every output it reports
/// with its value).
///
/// The outputs come back from the SAME read that reported the status, so what a client learns
/// about the deployment's results is what that deployment settled as — and reading them at all
/// is what holds every declared output to carrying a value.
async fn settled_with_outputs(
    router: &MultiServiceRouter,
    row: &Row,
    action: &str,
    priority: i64,
    body: &str,
) -> (String, Vec<(String, String)>) {
    let case = row.case;
    let (code, answered) = call_in(
        router,
        row.region,
        action,
        &[
            member("StackName", row.stack),
            member("TemplateBody", &template_of(row, priority, body)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: {action} must answer 200, got {code} {answered}"
    );
    let described = settled_stack(case, router, row.region, row.stack).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    let values = outputs_of(case, &described);
    let reported_keys: Vec<&str> = values.iter().map(|(key, _)| key.as_str()).collect();
    for declared in DECLARED_OUTPUTS {
        assert!(
            reported_keys.contains(&declared),
            "case {case:?}: a stack reports one entry per output its template declares, each \
             with its value; {declared:?} is missing from {values:?} at {reported:?}"
        );
    }
    (reported, values)
}

/// Every NON-DEFAULT rule the listener holds, as the (`RuleArn`, `Priority`, `MessageBody`)
/// triples `DescribeRules` reports — each read INSIDE the `Rules` entry that carries it, so
/// values belonging to two different rules cannot be paired.
///
/// The listener's own default rule is left out: it is the listener's `DefaultActions`, not a
/// rule the template declared, and what the rollback is read against is the rules the stack
/// owns.
async fn non_default_rules(
    router: &MultiServiceRouter,
    row: &Row,
    listener_arn: &str,
) -> Vec<(String, String, String)> {
    let case = row.case;
    let (code, described) = elbv2_in(
        router,
        row.region,
        "DescribeRules",
        &[member("ListenerArn", listener_arn)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeRules on {listener_arn:?} must answer 200, got {code} {described}"
    );
    list_members(&described, "Rules")
        .iter()
        .filter(|rule| xml_text(rule, "IsDefault").as_deref() != Some("true"))
        .map(|rule| {
            (
                xml_text(rule, "RuleArn").unwrap_or_default(),
                xml_text(rule, "Priority").unwrap_or_default(),
                xml_text(rule, "MessageBody").unwrap_or_default(),
            )
        })
        .collect()
}

/// The priority and the body the listener reports for the rule carrying `rule_arn`.
fn reported(case: &str, rules: &[(String, String, String)], rule_arn: &str) -> (String, String) {
    rules
        .iter()
        .find(|(arn, _, _)| arn == rule_arn)
        .map(|(_, priority, body)| (priority.clone(), body.clone()))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the listener to still hold {rule_arn:?}, got {rules:?}")
        })
}

/// Assert the published address answers `body` [`AGREEING`] times IN A ROW over ONE connection,
/// the way a client with a session reads it — looked for again until it does, since a load
/// balancer comes up over a span the clock owes and a change takes effect at the next request.
///
/// The run over one KEPT connection is what makes the body the load balancer's configuration
/// rather than one lucky read: a plane answering out of a rule order it does not hold would
/// serve the other rule's body in between, and one that frames an answer so the next request
/// cannot be read would answer the first alone.
async fn serves(case: &str, published: &str, body: &str) {
    let expected: Vec<(u16, String)> = vec![(200, body.to_string()); AGREEING];
    let started = Instant::now();
    loop {
        let answered = kept_alive(published, PATH, AGREEING).await;
        if answered == expected {
            return;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: expected http://{published}{PATH} to answer 200 {body:?} on each of \
             {AGREEING} requests over one connection, got {answered:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: see the module docs — every settled operation reports the configuration in force, and
/// a refused update leaves the one its last completed operation installed.
#[tokio::test]
async fn a_settled_stack_reports_the_outputs_rules_and_answers_in_force() {
    for row in ROWS {
        let case = row.case;
        // One router — so one engine — per row: a row's estate is its own, and the names its
        // template declares are account-unique in the service that holds them.
        let router = router();

        // The create: the stack settles, reports every output it declares, and the address it
        // published answers out of the two rules — the lower priority value first.
        let (reported_status, created) = settled_with_outputs(
            &router,
            row,
            "CreateStack",
            CREATED_PRIORITY,
            CREATED_BODY,
        )
        .await;
        assert_eq!(
            reported_status,
            status::CREATE_COMPLETE,
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {created:?}"
        );
        let published = output(case, &created, "AlbDns");
        // The value a client is handed for the load balancer is one it DIALS as it stands, so
        // it has to name a socket of this emulator's own — the reading a customer of this
        // emulator holds such a value to
        // (`service_common::data_plane_addressing::authority_names_a_bound_socket`), and the
        // one every read below takes the connection to.
        assert!(
            service_common::data_plane_addressing::authority_names_a_bound_socket(&published),
            "case {case:?}: the address the stack published for its load balancer must be one \
             this emulator is reached at, got {published:?}"
        );
        let listener_arn = output(case, &created, "ListenerArn");
        let target_group_arn = output(case, &created, "TargetGroupArn");
        let first_arn = output(case, &created, "RuleAArn");
        let second_arn = output(case, &created, "RuleBArn");
        let deployed = row.served_with(CREATED_PRIORITY, CREATED_BODY);
        serves(case, &published, deployed).await;

        // The refused move: the first rule asks for the priority its sibling holds. The stack
        // rolls back, and the rule that asked reports the class a place already taken is.
        let (reported_status, rolled_back) = settled_with_outputs(
            &router,
            row,
            "UpdateStack",
            row.sibling_priority,
            UPDATED_BODY,
        )
        .await;
        assert_eq!(
            reported_status,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to roll the refused move back, got \
             {reported_status:?} with {rolled_back:?}"
        );
        let reason = failed_resource_reason(
            case,
            &router,
            row.region,
            row.stack,
            "RuleA",
            resource_status::UPDATE_FAILED,
        )
        .await;
        let (_quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, TAKEN_PLACE_CLASS,
            "case {case:?}: expected the refused move to be classified {TAKEN_PLACE_CLASS}, got \
             {class:?} in {reason:?}"
        );

        // The rolled-back stack reports the handles its last completed operation published —
        // the same rule, the same listener, the same target group and the same address — rather
        // than the ones the refused update would have left.
        assert_eq!(
            rolled_back, created,
            "case {case:?}: a refused update installs nothing, so the stack reports the outputs \
             its create published"
        );

        // ...and the estate behind them is the one that create left: the two rules the template
        // declares, each under the ARN it was created with, at the priority and with the action
        // it was created with — and the address goes on answering out of them.
        let rules = non_default_rules(&router, row, &listener_arn).await;
        assert_eq!(
            rules.len(),
            2,
            "case {case:?}: the listener holds exactly the two rules the template declares, got \
             {rules:?}"
        );
        assert_eq!(
            reported(case, &rules, &first_arn),
            (CREATED_PRIORITY.to_string(), CREATED_BODY.to_string()),
            "case {case:?}: expected the refused move to leave the rule as it was, got {rules:?}"
        );
        assert_eq!(
            reported(case, &rules, &second_arn).0,
            row.sibling_priority.to_string(),
            "case {case:?}: the rule the update did not name keeps its priority, got {rules:?}"
        );
        serves(case, &published, deployed).await;

        // The same move onto a priority NO rule holds is applied in place, on the stack that has
        // just rolled back: the same rule, re-pointed, reported under the same handles.
        let (reported_status, applied) = settled_with_outputs(
            &router,
            row,
            "UpdateStack",
            row.free_priority,
            UPDATED_BODY,
        )
        .await;
        assert_eq!(
            reported_status,
            status::UPDATE_COMPLETE,
            "case {case:?}: nothing holds {}, so the move must be applied, got {applied:?}",
            row.free_priority
        );
        assert_eq!(
            output(case, &applied, "RuleAArn"),
            first_arn,
            "case {case:?}: an applied move re-points the rule that exists, so the stack reports \
             the same rule"
        );
        assert_eq!(
            output(case, &applied, "TargetGroupArn"),
            target_group_arn,
            "case {case:?}: the update named no change to the target group, so the stack reports \
             the one it had"
        );
        let rules = non_default_rules(&router, row, &listener_arn).await;
        assert_eq!(
            reported(case, &rules, &first_arn),
            (row.free_priority.to_string(), UPDATED_BODY.to_string()),
            "case {case:?}: expected the applied move to re-point the SAME rule, got {rules:?}"
        );
        serves(
            case,
            &published,
            row.served_with(row.free_priority, UPDATED_BODY),
        )
        .await;
    }
}
