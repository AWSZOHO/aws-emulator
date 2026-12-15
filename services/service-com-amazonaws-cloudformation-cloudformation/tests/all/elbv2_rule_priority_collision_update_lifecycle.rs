// SPDX-License-Identifier: CC0-1.0

//! The WHOLE lifecycle of a listener rule moved onto a taken priority and then onto a free one,
//! read at the address the load balancer published.
//!
//! RULE under test: **a listener's rule priorities are one namespace per listener — "a listener
//! can't have multiple rules with the same priority" — so a stack update that asks to place a
//! rule at a priority another rule of that listener already holds is refused, fails that
//! resource and rolls the whole stack back to the configuration it had (the rule keeps its ARN,
//! its priority and its action, and the other rule keeps its own), while the very same move onto
//! a priority NO rule holds is applied; either way the load balancer goes on answering, at the
//! address it published, out of the rules the stack settled on.**
//!
//! Why it matters: a client gates its deployment on the stack reaching a TERMINAL status and
//! then on the live answer. An update accepted where AWS refuses it leaves a routing conflict
//! deployed; one that is neither refused nor rolled back parks the stack `*_IN_PROGRESS`, so the
//! gate never returns; and a load balancer that answers nothing at the address it published
//! leaves the client unable to tell a rejected move from an applied one.
//!
//! What this suite adds beside `elbv2_rule_priority_collision.rs` (two rules declared at one
//! priority in ONE template, the CREATE half) and `elbv2_rule_priority_collision_update.rs` (one
//! update per stack): the SEQUENCE — a refused move, its rollback, and then a second update of
//! the SAME stack onto a free priority, which must be applied rather than refused because the
//! stack is coming out of a rollback — and the data-plane read taken over a REAL CONNECTION
//! DIALLED at the published address, as a client that was handed `DNSName` makes it, rather than
//! through the in-process router.
//!
//! The rows differ along what the rule generalises over: the priority the refused move TARGETS —
//! a value in the middle of the range and each published bound of `RulePriority` (range 1..50000,
//! `smithy_query(query="operation",operation="CreateRule")`) — and the free priority the second
//! move lands on, below and above the rule that blocked the first one.

use std::time::{Duration, Instant};

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::elbv2_resource_provisioning::{output, outputs_of, NETWORK};
use crate::refused_resource_sdk_exception::parts;
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, elbv2, list_members, member, resource_event_reason, router,
    xml_text,
};

/// How long a case looks for a condition before it reports that nothing will ever settle it.
///
/// Generous on purpose: every wait below is a poll for the CONDITION (a stack status that is no
/// longer `*_IN_PROGRESS`, a body the published address answers), and this is only the backstop
/// that turns a hang into a readable failure.
const DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between two looks.
const SPACING: Duration = Duration::from_millis(50);

/// How long a dial and a read on it may take before the address counts as not answering. Well
/// above any answer this plane composes; it is only there so a port nothing listens on fails
/// instead of blocking the case.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// How many answers in a row the published address must give before a case takes a body as the
/// load balancer's own configuration: one read could come out of any rule order, a run cannot.
const CONSECUTIVE: usize = 5;

/// The `HandlerErrorCode` the rule's provider classifies a priority another rule already holds
/// under: the place the declaration asks for is one that is taken.
const EXPECTED_CLASS: &str = "AlreadyExists";

/// The body the first rule is CREATED rendering.
const CREATED_BODY: &str = "a1";

/// The body every update asks the first rule to render instead.
const UPDATED_BODY: &str = "a2";

/// The body the second rule renders, which is what the shared path serves whenever that rule is
/// the one its listener evaluates there first.
const SECOND_BODY: &str = "b1";

/// The path both rules of a row match, so the two really compete and the priority decides which
/// of them answers.
const PATH: &str = "/a";

/// One row: where the two rules start, the taken priority the first update asks for, and the
/// free priority the second one lands on.
struct Row {
    case: &'static str,
    stack: &'static str,
    first_priority: i64,
    /// The second rule's priority, which is also the priority the refused move asks for.
    second_priority: i64,
    /// The priority the following update moves the first rule to, which no rule holds.
    free_priority: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a move onto the sibling's priority, then onto a free one below it",
        stack: "rule-cycle-mid",
        first_priority: 10,
        second_priority: 20,
        free_priority: 15,
    },
    // The lowest priority a rule may evaluate at (`RulePriority` range 1..50000), held by the
    // sibling; the free priority the second move lands on is ABOVE it, so the sibling then wins.
    Row {
        case: "a move onto the lowest priority a rule may take, then onto a free one above it",
        stack: "rule-cycle-low",
        first_priority: 10,
        second_priority: 1,
        free_priority: 7,
    },
    // …and the highest.
    Row {
        case: "a move onto the highest priority a rule may take, then onto a free one below it",
        stack: "rule-cycle-high",
        first_priority: 10,
        second_priority: 50_000,
        free_priority: 49_999,
    },
];

impl Row {
    /// The body the published address serves while the first rule sits at `priority`: the rules
    /// are evaluated from the lowest priority value upwards, so the lower of the two answers.
    fn served_with(&self, priority: i64, body: &'static str) -> &'static str {
        if priority < self.second_priority {
            body
        } else {
            SECOND_BODY
        }
    }
}

/// The template of one row: the network, an internet-facing Application Load Balancer reached
/// through a security group open on the listener's port, an HTTP:80 listener answering a fixed
/// 404 by default, and the two rules of that listener matching the same path.
///
/// The internet gateway a public load balancer needs and its attachment to the VPC come with
/// [`NETWORK`] (as `Igw` and `IgwAttachment`); the route table, the default route and the
/// security group below are this template's own.
fn template_of(stack: &str, first_priority: i64, first_body: &str, second_priority: i64) -> String {
    let mut template = String::from("Resources:\n");
    template.push_str(NETWORK);
    template.push_str(&format!(
        concat!(
            "  RouteTable:\n",
            "    Type: AWS::EC2::RouteTable\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "  DefaultRoute:\n",
            "    Type: AWS::EC2::Route\n",
            "    DependsOn: IgwAttachment\n",
            "    Properties:\n",
            "      RouteTableId: !Ref RouteTable\n",
            "      DestinationCidrBlock: 0.0.0.0/0\n",
            "      GatewayId: !Ref Igw\n",
            "  Sg:\n",
            "    Type: AWS::EC2::SecurityGroup\n",
            "    Properties:\n",
            "      GroupDescription: the group the load balancer is placed in\n",
            "      VpcId: !Ref Vpc\n",
            "      SecurityGroupIngress:\n",
            "        - IpProtocol: tcp\n",
            "          FromPort: 80\n",
            "          ToPort: 80\n",
            "          CidrIp: 0.0.0.0/0\n",
            "  Alb:\n",
            "    Type: AWS::ElasticLoadBalancingV2::LoadBalancer\n",
            "    Properties:\n",
            "      Name: {stack}-alb\n",
            "      Type: application\n",
            "      Scheme: internet-facing\n",
            "      Subnets:\n",
            "        - !Ref SubnetA\n",
            "        - !Ref SubnetB\n",
            "      SecurityGroups:\n",
            "        - !Ref Sg\n",
            "  Listener:\n",
            "    Type: AWS::ElasticLoadBalancingV2::Listener\n",
            "    Properties:\n",
            "      LoadBalancerArn: !Ref Alb\n",
            "      Port: 80\n",
            "      Protocol: HTTP\n",
            "      DefaultActions:\n",
            "        - Type: fixed-response\n",
            "          FixedResponseConfig:\n",
            "            StatusCode: '404'\n",
            "            ContentType: text/plain\n",
            "            MessageBody: none\n",
        ),
        stack = stack,
    ));
    template.push_str(&rule_of("RuleA", first_priority, first_body));
    template.push_str(&rule_of("RuleB", second_priority, SECOND_BODY));
    template.push_str(concat!(
        "Outputs:\n",
        "  AlbDns:\n",
        "    Value: !GetAtt Alb.DNSName\n",
        "  ListenerArn:\n",
        "    Value: !Ref Listener\n",
        "  RuleAArn:\n",
        "    Value: !Ref RuleA\n",
        "  RuleBArn:\n",
        "    Value: !Ref RuleB\n",
    ));
    template
}

/// One rule declaration: the same path as its sibling, a fixed response of its own.
fn rule_of(logical_id: &str, priority: i64, body: &str) -> String {
    format!(
        concat!(
            "  {logical_id}:\n",
            "    Type: AWS::ElasticLoadBalancingV2::ListenerRule\n",
            "    Properties:\n",
            "      ListenerArn: !Ref Listener\n",
            "      Priority: {priority}\n",
            "      Conditions:\n",
            "        - Field: path-pattern\n",
            "          Values:\n",
            "            - {path}\n",
            "      Actions:\n",
            "        - Type: fixed-response\n",
            "          FixedResponseConfig:\n",
            "            StatusCode: '200'\n",
            "            ContentType: text/plain\n",
            "            MessageBody: {body}\n",
        ),
        logical_id = logical_id,
        priority = priority,
        path = PATH,
        body = body,
    )
}

/// Read a stack until it reports a status that is no longer in progress, and answer that read's
/// body.
///
/// The wait is for the CONDITION: the loop looks again until the status has settled, and
/// [`DEADLINE`] is only the point at which a status that never settles is reported as such.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let started = Instant::now();
    loop {
        let (status_code, body) = describe_stack(router, stack).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: DescribeStacks({stack}) must answer 200, got {status_code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: the stack never left {reported:?} — a client that gates on a terminal \
             status waits forever"
        );
        tokio::time::sleep(SPACING).await;
    }
}

/// Dial the address the load balancer published and exchange one request on it, exactly as a
/// client that was handed `DNSName` does: a connection of its own, no credential, no body.
///
/// Only the PORT is taken from the published authority: the core binds the sockets it opens on
/// the interface `EMULATOR_BIND_ADDRESS` names, `127.0.0.1` by default, so the dial is to this
/// machine's loopback. That the published value is an addressable `host:port` at all is asserted
/// by the case itself before any of these reads is taken. Answers the status and the body, or
/// `None` when the address did not answer.
async fn dialled(published: &str) -> Option<(u16, String)> {
    let port = published
        .rsplit(':')
        .next()
        .and_then(|port| port.parse::<u16>().ok())?;
    let connected = tokio::time::timeout(
        EXCHANGE_TIMEOUT,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await;
    let Ok(Ok(mut stream)) = connected else {
        return None;
    };
    let request = format!("GET {PATH} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_TIMEOUT, stream.read_to_end(&mut answer))
        .await
        .ok()?
        .ok()?;
    let raw = String::from_utf8_lossy(&answer).into_owned();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())?;
    let body = raw.split_once("\r\n\r\n").map(|(_head, body)| body)?;
    Some((status, body.to_string()))
}

/// What a run of reads taken at the published address saw: how many answers in a row carried the
/// expected body (up to [`CONSECUTIVE`]), and the last answer as the client saw it.
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    consecutive: usize,
    last: Option<(u16, String)>,
}

impl Observed {
    /// The run a settled load balancer owes: every read answers the body its rules render.
    fn run_of(body: &str) -> Self {
        Observed {
            consecutive: CONSECUTIVE,
            last: Some((200, body.to_string())),
        }
    }
}

/// Poll the published address until it answers 200 with `expected` [`CONSECUTIVE`] times in a
/// row, and answer what was seen.
///
/// The wait is for the CONDITION — the body the listener's rules render — with [`DEADLINE`] as
/// the backstop, so an address that never serves it is reported rather than waited on. The RUN
/// is what makes the body the load balancer's configuration rather than one lucky read: a plane
/// answering out of a rule order it does not hold would serve the other rule's body in between.
async fn serves(published: &str, expected: &str) -> Observed {
    let started = Instant::now();
    let mut consecutive = 0usize;
    loop {
        let last = dialled(published).await;
        if last.as_ref().is_some_and(|(status_code, body)| {
            *status_code == 200 && body == expected
        }) {
            consecutive += 1;
            if consecutive >= CONSECUTIVE {
                return Observed { consecutive, last };
            }
        } else {
            consecutive = 0;
        }
        if started.elapsed() >= DEADLINE {
            return Observed { consecutive, last };
        }
        tokio::time::sleep(SPACING).await;
    }
}

/// Every rule the listener holds, as the (`RuleArn`, `Priority`, `MessageBody`) triples
/// `DescribeRules` reports — each read INSIDE the `Rules` entry that carries it, so values
/// belonging to two different rules cannot be paired.
async fn rules_of(
    router: &MultiServiceRouter,
    case: &str,
    listener_arn: &str,
) -> Vec<(String, String, String)> {
    let (status_code, described) =
        elbv2(router, "DescribeRules", &[member("ListenerArn", listener_arn)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeRules on {listener_arn:?} must answer 200, got {status_code} \
         {described}"
    );
    list_members(&described, "Rules")
        .iter()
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

/// Update the stack to the template that places the first rule at `priority` rendering
/// [`UPDATED_BODY`], and answer the status the stack settled at.
async fn update_to(router: &MultiServiceRouter, row: &Row, priority: i64) -> String {
    let case = row.case;
    let (status_code, body) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", row.stack),
            member(
                "TemplateBody",
                &template_of(row.stack, priority, UPDATED_BODY, row.second_priority),
            ),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: UpdateStack must answer 200, got {status_code} {body}"
    );
    let described = settled(router, case, row.stack).await;
    xml_text(&described, "StackStatus").unwrap_or_default()
}

/// RULE: see the module docs — the refused move rolls the stack back to the configuration it had
/// and the published address keeps serving it; the following move onto a free priority is
/// applied and the published address serves that.
#[tokio::test]
async fn a_refused_rule_move_rolls_back_and_the_next_free_move_is_applied() {
    for row in ROWS {
        let case = row.case;
        // One router — so one engine — per row: a row's estate is its own, and the names its
        // template declares are account-unique in the service that holds them.
        let router = router();
        let created = template_of(
            row.stack,
            row.first_priority,
            CREATED_BODY,
            row.second_priority,
        );
        let (status_code, body) = create_stack(&router, row.stack, &created, &[]).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
        );
        let described = settled(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {described}"
        );
        let values = outputs_of(case, &described);
        let published = output(case, &values, "AlbDns");
        let listener_arn = output(case, &values, "ListenerArn");
        let first_arn = output(case, &values, "RuleAArn");
        let second_arn = output(case, &values, "RuleBArn");
        // The value a client is handed has to be an authority it can ADDRESS: a host, and the
        // port the socket answers on, which is the port every read below dials.
        let (published_host, published_port) = published.rsplit_once(':').unwrap_or_else(|| {
            panic!("case {case:?}: expected an address with a port, got {published:?}")
        });
        assert!(
            !published_host.is_empty() && published_port.parse::<u16>().is_ok_and(|port| port != 0),
            "case {case:?}: expected the address the load balancer's own socket answers on, got \
             {published:?}"
        );

        // The deployed configuration, as a client that was handed the published address reads
        // it: the rule with the lower priority value answers at the path both of them match.
        let deployed = row.served_with(row.first_priority, CREATED_BODY);
        assert_eq!(
            serves(&published, deployed).await,
            Observed::run_of(deployed),
            "case {case:?}: expected {published:?} to answer {deployed:?} at {PATH:?} on every \
             read once the stack completed"
        );

        // The refused move: the first rule asks for the priority its sibling holds.
        let reported_status = update_to(&router, row, row.second_priority).await;
        let (_, events) = call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            reported_status,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to roll back on the refused move, got \
             {reported_status:?}; its events: {events}"
        );
        // The refusal, as the resource that ran into it reports it: the class a client branches
        // on. The refusing service's own prose is its to word and is not asserted here.
        let reason = resource_event_reason(
            &router,
            row.stack,
            "RuleA",
            resource_status::UPDATE_FAILED,
        )
        .await;
        let (_quoted, class) = parts(case, &reason);
        assert_eq!(
            class, EXPECTED_CLASS,
            "case {case:?}: expected the {EXPECTED_CLASS} class for a priority a rule already \
             holds, got {class:?} in {reason:?}"
        );

        // The rollback is total: the same rule, at the priority and with the action it was
        // created with, beside a sibling the update never named.
        let rules = rules_of(&router, case, &listener_arn).await;
        assert_eq!(
            reported(case, &rules, &first_arn),
            (row.first_priority.to_string(), CREATED_BODY.to_string()),
            "case {case:?}: expected the refused move to leave the rule as it was, got {rules:?}"
        );
        assert_eq!(
            reported(case, &rules, &second_arn).0,
            row.second_priority.to_string(),
            "case {case:?}: the rule the update did not name keeps its priority, got {rules:?}"
        );
        assert_eq!(
            serves(&published, deployed).await,
            Observed::run_of(deployed),
            "case {case:?}: expected {published:?} to go on answering {deployed:?} after the \
             rollback"
        );

        // …and the same move onto a priority NO rule holds is applied, on the stack that has
        // just rolled back.
        let reported_status = update_to(&router, row, row.free_priority).await;
        let (_, events) = call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            reported_status,
            status::UPDATE_COMPLETE,
            "case {case:?}: nothing holds {}, so the move must be applied, got \
             {reported_status:?}; its events: {events}",
            row.free_priority
        );
        let rules = rules_of(&router, case, &listener_arn).await;
        assert_eq!(
            reported(case, &rules, &first_arn),
            (row.free_priority.to_string(), UPDATED_BODY.to_string()),
            "case {case:?}: expected the applied move to re-point the SAME rule, got {rules:?}"
        );
        let applied = row.served_with(row.free_priority, UPDATED_BODY);
        assert_eq!(
            serves(&published, applied).await,
            Observed::run_of(applied),
            "case {case:?}: expected {published:?} to answer {applied:?} once the move was \
             applied"
        );
    }
}
