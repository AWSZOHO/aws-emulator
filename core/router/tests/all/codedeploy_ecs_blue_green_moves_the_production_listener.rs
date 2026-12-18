// SPDX-License-Identifier: CC0-1.0

//! A CodeDeploy BLUE/GREEN deployment of an Amazon ECS service installs a replacement task
//! set and MOVES the production listener onto its target group — both where the move ENDS and
//! what a client reads of the route while one increment's window is still open.
//!
//! RULE: a service whose `deploymentController.type` is `CODE_DEPLOY` is one Amazon ECS runs
//! the original application task set of itself — "CodeDeploy installs an updated version of
//! the application as a new replacement task set and reroutes production traffic from the
//! original application task set to the replacement task set. The original task set is
//! terminated after a successful deployment" (`CreateDeployment`) — so such a service's
//! `runningCount` reaches its `desiredCount` with no `CreateTaskSet` call, and a deployment
//! of it then creates the replacement task set behind the OTHER target group of its
//! deployment group's pair, waits for that task set to reach a steady state, and rewrites the
//! `prodTrafficRoute` listeners to forward there — in the increments its deployment
//! configuration describes, with the replacement promoted to `PRIMARY` by the increment that
//! completes the move, the original task set deleted afterwards and the deployment reaching
//! the terminal status of what it did. For every configuration that describes MORE than one
//! increment — a `TimeBasedCanary`, whose `canaryPercentage` moves first and whose remainder
//! moves `canaryInterval` minutes later, or a `TimeBasedLinear`, which moves
//! `linearPercentage` "at the start of each increment" — each increment but the last leaves
//! the route SPLIT, that increment's own share on the replacement group and the rest on the
//! original, with the original task set still the one serving production traffic and the
//! deployment still in progress for the whole of the window its configuration asked for.
//!
//! Four crates have to agree for that to hold, which is why this suite lives here: Amazon
//! EC2 owns the network the tasks are placed in, Amazon ECS owns the service, its task sets
//! and their tasks, Elastic Load Balancing v2 holds the listener the traffic route IS, and
//! CodeDeploy drives the deployment. Everything is driven through the real operations over
//! ONE shared engine, so what is asserted is what each service persisted.
//!
//! The rows differ along what the rule generalises over: the deployment configuration's own
//! traffic routing (one that moves the whole route at once, a canary of this account's own, a
//! predefined canary built-in and a linear shift), the share its first increment moves, how
//! many tasks the service runs, and the ORDER the deployment group lists its pair of target
//! groups in, which must not decide which way the traffic moves. Each row stands up its own
//! network, cluster, revisions, target groups, listener and service on an emulator of its
//! own, out of the one scaffold below, so the rows share nothing and run beside each other.
//! The rows that read a window open on an increment state an interval far longer than any
//! test run, so the stage they observe is read inside a window that is still open rather than
//! raced against a span passing.
//!
//! Every route is read through BOTH readers a client reads one on: the listener's own
//! `DefaultActions`, and the DEFAULT RULE `DescribeRules` reports for the listener, whose
//! actions ARE those default actions ([`Reader`]). The two are compared only where the route
//! is settled — before the deployment, inside an increment's open window, and after the
//! deployment reached its terminal status — never across an instant an increment falls due
//! at.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder, element readers and keyed-list pairing this test crate keeps for
// awsQuery suites (`all/query_wire.rs`: "Nothing new should write another one — call this
// module").
use crate::query_wire::{
    block_of, element, elements, form_encode, members_of, nested_members_of, opt_element, pairs_of,
};

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The API versions an ec2Query and an awsQuery request carry.
const EC2_API_VERSION: &str = "2016-11-15";
const ELB_VERSION: &str = "2015-12-01";

/// The ECS cluster, task-definition family and container every row runs.
const CLUSTER: &str = "bluegreen";
const FAMILY: &str = "bluegreenfamily";
const CONTAINER: &str = "app";
const CONTAINER_PORT: i64 = 80;

/// The network every row runs in.
const VPC_CIDR: &str = "10.80.0.0/16";
const SUBNET_CIDRS: [(&str, &str); 2] = [
    ("10.80.1.0/24", "us-east-1a"),
    ("10.80.2.0/24", "us-east-1b"),
];

/// How long the clock-owed moves below are waited for, and how often they are looked at.
/// Generous on purpose: the deadline is only here so a failure is a failure rather than a
/// hang, and every wait looks for its CONDITION rather than for a span to pass — including
/// the one configured interval the canary row below walks out.
const DEADLINE: Duration = Duration::from_secs(240);
const POLL: Duration = Duration::from_millis(50);

/// `TaskSet$status`: "PRIMARY: The task set is serving production traffic", and "ACTIVE: The
/// task set isn't serving production traffic".
const PRIMARY: &str = "PRIMARY";
const ACTIVE: &str = "ACTIVE";

/// The terminal `DeploymentStatus` a deployment that did what it described reaches, and the
/// one it reports while it is still carrying its deployment out
/// (`smithy_query(query="shape",shape="DeploymentStatus")`).
const SUCCEEDED: &str = "Succeeded";
const IN_PROGRESS: &str = "InProgress";

/// The whole of a production route, as the percentage its shares are read as; see
/// [`production_shares`].
const WHOLE_ROUTE: i64 = 100;

/// The `Priority` a listener's DEFAULT RULE reports, which is what names it rather than a
/// number: it is the rule that runs when no other rule's conditions are met.
const DEFAULT_PRIORITY: &str = "default";

/// One row: the resources it stands up, the deployment configuration its deployment runs
/// under, and how many tasks its service runs.
struct Row {
    case: &'static str,
    /// The names this row's own resources take, so a failure names the row it came from.
    service_name: &'static str,
    application: &'static str,
    group: &'static str,
    blue_group: &'static str,
    green_group: &'static str,
    load_balancer: &'static str,
    listener_port: &'static str,
    /// The `deploymentConfigName` the deployment names.
    deployment_config: &'static str,
    /// The configuration to create first, where the row deploys under one of this account's
    /// own rather than a predefined built-in: its `TrafficRoutingType`, the percentage one
    /// increment moves, and the interval in minutes between two increments.
    own_config: Option<(&'static str, i64, i64)>,
    desired: i64,
    /// Whether the deployment group lists the pair's REPLACEMENT group first.
    ///
    /// Which group each task set serves through is decided by what the production listeners
    /// forward to, never by the order the group happens to list the pair in, so a row that
    /// lists it the other way round must move the traffic the same way.
    replacement_listed_first: bool,
}

/// The canary configuration the incremental end-state row deploys under: 10% of the route,
/// then the rest one `canaryInterval` later, so the deployment really walks two increments
/// and completes only on the second.
///
/// A configuration of this account's own rather than a `CodeDeployDefault.ECSCanary*`
/// built-in: every shipped one states five minutes or more, and `canaryInterval` is "the
/// number of minutes between the first and second traffic shifts" the caller asked for, so
/// the shortest interval that still holds a window open is the one the row states itself.
const CANARY_CONFIG: &str = "ecs-canary-10-percent-every-1-minute";

/// The rows that read where a deployment ENDS: the whole route on the replacement group, the
/// replacement promoted, the original terminated and the deployment succeeded.
const END_ROWS: [Row; 2] = [
    Row {
        case: "the recorded shape: one task, the whole route moved at once",
        service_name: "atonce",
        application: "bluegreen-atonce-app",
        group: "bluegreen-atonce-dg",
        blue_group: "bg-atonce-blue",
        green_group: "bg-atonce-green",
        load_balancer: "bg-atonce-alb",
        listener_port: "80",
        deployment_config: "CodeDeployDefault.ECSAllAtOnce",
        own_config: None,
        desired: 1,
        replacement_listed_first: false,
    },
    Row {
        case: "two tasks, a canary's two increments, and the pair listed replacement-first",
        service_name: "canary",
        application: "bluegreen-canary-app",
        group: "bluegreen-canary-dg",
        blue_group: "bg-canary-blue",
        green_group: "bg-canary-green",
        load_balancer: "bg-canary-alb",
        listener_port: "8080",
        deployment_config: CANARY_CONFIG,
        own_config: Some(("TimeBasedCanary", 10, 1)),
        desired: 2,
        replacement_listed_first: true,
    },
];

/// One row that reads the WINDOW an increment holds open: the row's resources and
/// configuration, and the share of the production route that configuration's first increment
/// moves.
struct StageRow {
    row: Row,
    /// The share of the route the first increment of [`Row::deployment_config`] moves.
    first_stage: i64,
}

const STAGE_ROWS: [StageRow; 3] = [
    // A predefined configuration of CodeDeploy's own published catalogue for the Amazon ECS
    // compute platform — `CodeDeployDefault.ECSCanary10Percent15Minutes`, which "shifts 10
    // percent of traffic in the first increment" and "the remaining 90 percent … 15 minutes
    // later" — rather than one this row creates, so the row also pins that a client naming a
    // shipped canary gets a canary.
    StageRow {
        row: Row {
            case: "a predefined ECS canary built-in: a tenth of the route in its first stage",
            service_name: "stagedpredefined",
            application: "staged-predefined-app",
            group: "staged-predefined-dg",
            blue_group: "stg-predefined-blue",
            green_group: "stg-predefined-green",
            load_balancer: "stg-predefined-alb",
            listener_port: "80",
            deployment_config: "CodeDeployDefault.ECSCanary10Percent15Minutes",
            own_config: None,
            desired: 1,
            replacement_listed_first: false,
        },
        first_stage: 10,
    },
    StageRow {
        row: Row {
            case: "a canary of this account's own: nearly half the route in its first stage",
            service_name: "stagedcanary",
            application: "staged-canary-app",
            group: "staged-canary-dg",
            blue_group: "stg-canary-blue",
            green_group: "stg-canary-green",
            load_balancer: "stg-canary-alb",
            listener_port: "8080",
            deployment_config: "ecs-canary-45-percent-every-20-minutes",
            own_config: Some(("TimeBasedCanary", 45, 20)),
            desired: 2,
            replacement_listed_first: false,
        },
        first_stage: 45,
    },
    StageRow {
        row: Row {
            case: "a linear shift of this account's own: a quarter of the route per stage",
            service_name: "stagedlinear",
            application: "staged-linear-app",
            group: "staged-linear-dg",
            blue_group: "stg-linear-blue",
            green_group: "stg-linear-green",
            load_balancer: "stg-linear-alb",
            listener_port: "80",
            deployment_config: "ecs-linear-25-percent-every-20-minutes",
            own_config: Some(("TimeBasedLinear", 25, 20)),
            desired: 1,
            replacement_listed_first: true,
        },
        first_stage: 25,
    },
];

/// One emulator carrying Amazon EC2, Elastic Load Balancing v2, Amazon ECS and CodeDeploy
/// over ONE shared engine, exactly as the production router builds them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_codedeploy_codedeploy_20141006::EmulatedService::new(engine),
    );
    router
}

/// One form body: the action, the version and the parameters.
fn form(action: &str, version: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// Send one form-encoded request to the service `signing_name` addresses.
async fn send(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Drive one ec2Query action that must succeed, and answer its body.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = send(router, "ec2", form(action, EC2_API_VERSION, params)).await;
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with body {body}"
    );
    body
}

/// Drive one awsQuery action against the ELBv2 model that must succeed, and answer its body.
async fn elbv2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = send(
        router,
        "elasticloadbalancingv2",
        form(action, ELB_VERSION, params),
    )
    .await;
    assert_eq!(
        status, 200,
        "ELBv2 {action} must succeed, got {status} with body {body}"
    );
    body
}

/// One awsJson1_1 call to `operation` of the service `target_prefix`/`signing_name` name,
/// answered with its status and parsed body.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDBLUEGREEN/20260101/{REGION}\
                 /{signing_name}/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that must succeed.
async fn ecs_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = json_call(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        &body,
    )
    .await;
    assert_eq!(status, 200, "ECS {operation} answered {status} with {parsed}");
    parsed
}

/// One CodeDeploy call that must succeed.
async fn codedeploy_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) =
        json_call(router, "codedeploy", "CodeDeploy_20141006", operation, &body).await;
    assert_eq!(
        status, 200,
        "CodeDeploy {operation} answered {status} with {parsed}"
    );
    parsed
}

/// The network every row runs in: a VPC with an internet gateway and a route table that
/// sends `0.0.0.0/0` to it associated with both of its public subnets, and one
/// self-referencing security group the tasks and the load balancers all sit in.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    group: String,
}

/// Create that network through Amazon EC2 itself, so every id used below is one EC2 minted.
async fn seed_network(router: &MultiServiceRouter) -> Network {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let gateway = element(
        &ec2(router, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    )
    .await;
    let mut subnets = Vec::new();
    for (cidr, zone) in SUBNET_CIDRS {
        subnets.push(element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", zone),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    let route_table = element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())]).await,
        "routeTableId",
    );
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", route_table.as_str()),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", gateway.as_str()),
        ],
    )
    .await;
    for subnet in &subnets {
        ec2(
            router,
            "AssociateRouteTable",
            &[
                ("RouteTableId", route_table.as_str()),
                ("SubnetId", subnet.as_str()),
            ],
        )
        .await;
    }
    let group = element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", "bluegreen-group"),
                ("GroupDescription", "the tasks and the load balancers"),
                ("VpcId", vpc.as_str()),
            ],
        )
        .await,
        "groupId",
    );
    // The one rule this suite authorizes: the group takes ITSELF as a source on every port,
    // which is what lets a load balancer's check of a target in it arrive.
    ec2(
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", group.as_str()),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "0"),
            ("IpPermissions.1.ToPort", "65535"),
            ("IpPermissions.1.Groups.1.GroupId", group.as_str()),
        ],
    )
    .await;
    Network {
        vpc,
        subnets,
        group,
    }
}

/// Create the cluster and the TWO revisions of the one family: the one the service is created
/// with, and the one the deployment's AppSpec replaces it by.
async fn seed_ecs(router: &MultiServiceRouter) -> (String, String) {
    ecs_ok(router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;
    let mut revisions = Vec::new();
    for image in [
        "public.ecr.aws/docker/library/busybox:1.36",
        "public.ecr.aws/docker/library/busybox:1.37",
    ] {
        let registered = ecs_ok(
            router,
            "RegisterTaskDefinition",
            json!({
                "family": FAMILY,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": image,
                    "portMappings": [{ "containerPort": CONTAINER_PORT, "protocol": "tcp" }],
                }],
            }),
        )
        .await;
        revisions.push(
            registered["taskDefinition"]["taskDefinitionArn"]
                .as_str()
                .unwrap_or_else(|| panic!("no taskDefinitionArn in {registered}"))
                .to_string(),
        );
    }
    (revisions[0].clone(), revisions[1].clone())
}

/// Create one `ip` target group in `network`'s VPC and answer its ARN.
async fn target_group(router: &MultiServiceRouter, network: &Network, name: &str) -> String {
    let created = elbv2(
        router,
        "CreateTargetGroup",
        &[
            ("Name", name),
            ("Protocol", "HTTP"),
            ("Port", &CONTAINER_PORT.to_string()),
            ("TargetType", "ip"),
            ("VpcId", network.vpc.as_str()),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", "/"),
        ],
    )
    .await;
    opt_element(&created, "TargetGroupArn")
        .unwrap_or_else(|| panic!("no TargetGroupArn for {name} in {created}"))
}

/// Create the load balancer and the ONE listener that carries this row's production traffic,
/// forwarding to `blue`, and answer the listener's ARN.
async fn production_listener(
    router: &MultiServiceRouter,
    network: &Network,
    row: &Row,
    blue: &str,
) -> String {
    let created = elbv2(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", row.load_balancer),
            ("Subnets.member.1", network.subnets[0].as_str()),
            ("Subnets.member.2", network.subnets[1].as_str()),
            ("SecurityGroups.member.1", network.group.as_str()),
        ],
    )
    .await;
    let load_balancer = element(&created, "LoadBalancerArn");
    let listener = elbv2(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer.as_str()),
            ("Protocol", "HTTP"),
            ("Port", row.listener_port),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", blue),
        ],
    )
    .await;
    element(&listener, "ListenerArn")
}

/// Which of the two readers of ONE production route an assertion reads it through.
///
/// A listener's own `DefaultActions` are one; the DEFAULT RULE `DescribeRules` reports for
/// that listener is the other, and its actions ARE those default actions — "Indicates whether
/// this is the default rule" (`Rule$IsDefault`), reported at the priority
/// [`DEFAULT_PRIORITY`] because it is the rule that runs when no other rule's conditions are
/// met. A client staging a release reads the route on either, so each settled route below is
/// read on both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    Listener,
    DefaultRule,
}

/// The block of forward actions the production route of the listener `arn` IS, read through
/// `reader`, beside the whole answer it was read out of.
async fn production_actions(
    router: &MultiServiceRouter,
    arn: &str,
    reader: Reader,
) -> (String, Option<String>) {
    match reader {
        Reader::Listener => {
            let described =
                elbv2(router, "DescribeListeners", &[("ListenerArns.member.1", arn)]).await;
            let actions = block_of(&described, "DefaultActions").map(str::to_string);
            (described, actions)
        }
        Reader::DefaultRule => {
            let described = elbv2(router, "DescribeRules", &[("ListenerArn", arn)]).await;
            let (rule, more_than_one) = {
                let mut defaults = nested_members_of(&described)
                    .into_iter()
                    .filter(|rule| opt_element(rule, "IsDefault").as_deref() == Some("true"));
                (defaults.next().map(str::to_string), defaults.next().is_some())
            };
            assert!(
                !more_than_one,
                "a listener has ONE default rule, got {described}"
            );
            let actions = rule.as_deref().and_then(|rule| {
                assert_eq!(
                    opt_element(rule, "Priority").as_deref(),
                    Some(DEFAULT_PRIORITY),
                    "the default rule reports the priority {DEFAULT_PRIORITY:?}, got {rule}"
                );
                block_of(rule, "Actions").map(str::to_string)
            });
            (described, actions)
        }
    }
}

/// The share of the production route — as a percentage of the whole — the listener `arn`
/// forwards to each target group now, read through `reader`; the empty map for a listener
/// this store holds none of.
///
/// `TargetGroupTuple$Weight` is not itself a percentage: a forward action's groups split the
/// route in proportion to their weights, so the share one group takes is its weight over the
/// total of the action's weights — which is why a route reported as one group at weight 1 and
/// a route reported as one group at weight 100 are the SAME route, the whole of it on that
/// group. The share is what one stage of a shift can be compared against the next by. An
/// action that names a target group directly, carrying no weights at all, forwards the whole
/// route to it.
async fn production_shares(
    router: &MultiServiceRouter,
    arn: &str,
    reader: Reader,
) -> BTreeMap<String, i64> {
    let (answer, actions) = production_actions(router, arn, reader).await;
    let Some(actions) = actions else {
        return BTreeMap::new();
    };
    let mut weights: BTreeMap<String, i64> = pairs_of(&actions, "TargetGroupArn", "Weight")
        .into_iter()
        .map(|(group, weight)| {
            let parsed = weight.parse::<i64>().unwrap_or_else(|_| {
                panic!("the weight {weight:?} of {group} is a number, in {answer}")
            });
            (group, parsed)
        })
        .collect();
    if weights.is_empty() {
        weights = elements(&actions, "TargetGroupArn")
            .into_iter()
            .map(|group| (group, 1))
            .collect();
    }
    let total: i64 = weights.values().sum();
    assert!(
        total > 0,
        "a production route forwards to a target group, got {answer}"
    );
    weights
        .into_iter()
        .map(|(group, weight)| (group, weight * WHOLE_ROUTE / total))
        .collect()
}

/// The route both readers must agree on, asserted where the route is SETTLED: a reading taken
/// across the instant an increment falls due at would compare two different routes.
async fn settled_route(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    expected: &BTreeMap<String, i64>,
) {
    for reader in [Reader::Listener, Reader::DefaultRule] {
        let read = production_shares(router, arn, reader).await;
        assert_eq!(
            &read, expected,
            "case {case:?}: expected the production route {expected:?} read through \
             {reader:?}, got {read:?}"
        );
    }
}

/// Every target id the group `arn` holds a registration for.
async fn registered(router: &MultiServiceRouter, arn: &str) -> BTreeSet<String> {
    let body = elbv2(router, "DescribeTargetHealth", &[("TargetGroupArn", arn)]).await;
    members_of(&body)
        .into_iter()
        .filter_map(|description| {
            elements(description, "Id")
                .into_iter()
                .next()
                .filter(|id| !id.is_empty())
        })
        .collect()
}

/// The one service of this row, as `DescribeServices` reports it.
async fn described_service(router: &MultiServiceRouter, row: &Row) -> Value {
    let described = ecs_ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [row.service_name] }),
    )
    .await;
    described["services"][0].clone()
}

/// What one task set of the service reports: the three members the move is read through.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TaskSetView {
    status: String,
    revision: String,
    running: i64,
}

/// The task sets the service holds, keyed by id.
async fn task_sets(router: &MultiServiceRouter, row: &Row) -> BTreeMap<String, TaskSetView> {
    described_service(router, row).await["taskSets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|task_set| {
            Some((
                task_set["id"].as_str()?.to_string(),
                TaskSetView {
                    status: task_set["status"].as_str().unwrap_or_default().to_string(),
                    revision: task_set["taskDefinition"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    running: task_set["runningCount"].as_i64().unwrap_or_default(),
                },
            ))
        })
        .collect()
}

/// The `status` CodeDeploy reports for the deployment `id`.
async fn deployment_status(router: &MultiServiceRouter, id: &str) -> String {
    let read = codedeploy_ok(router, "GetDeployment", json!({ "deploymentId": id })).await;
    read["deploymentInfo"]["status"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Look again until `look` holds, answering what it held of.
async fn poll_until<T, F, Fut>(case: &str, what: &str, mut look: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(settled) = look().await {
            return settled;
        }
        assert!(Instant::now() < deadline, "case {case:?}: expected {what}");
        tokio::time::sleep(POLL).await;
    }
}

/// What one row stood up and then asked CodeDeploy for: the state both drivers below read
/// their assertions out of.
struct Deployed {
    blue: String,
    green: String,
    listener: String,
    original_task_set: String,
    original_targets: BTreeSet<String>,
    original_revision: String,
    replacement_revision: String,
    deployment_id: String,
}

/// Stand up ONE row's network, cluster, revisions, pair of target groups, production
/// listener and `CODE_DEPLOY` service, wait for the blue side to RUN, and create the
/// application, the deployment group naming the pair and the listener, and the deployment
/// itself.
///
/// The scaffold both drivers share: a deployment can only be read where there is one, and
/// every row reaches this same point — the difference between the drivers is what they then
/// read, not what they stood up.
async fn deploy(router: &MultiServiceRouter, row: &Row) -> Deployed {
    let case = row.case;
    let network = seed_network(router).await;
    let (original_revision, replacement_revision) = seed_ecs(router).await;
    let blue = target_group(router, &network, row.blue_group).await;
    let green = target_group(router, &network, row.green_group).await;
    let listener = production_listener(router, &network, row, &blue).await;
    settled_route(
        router,
        case,
        &listener,
        &BTreeMap::from([(blue.clone(), WHOLE_ROUTE)]),
    )
    .await;

    // The blue side: its tasks are Amazon ECS's to run, and its deployments CodeDeploy's to
    // drive.
    let created = ecs_ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": row.service_name,
            "taskDefinition": original_revision,
            "desiredCount": row.desired,
            "launchType": "FARGATE",
            "deploymentController": { "type": "CODE_DEPLOY" },
            "loadBalancers": [{
                "targetGroupArn": blue,
                "containerName": CONTAINER,
                "containerPort": CONTAINER_PORT,
            }],
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": network.subnets,
                    "securityGroups": [network.group],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
    )
    .await;
    let original_task_set = created["service"]["taskSets"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the original task set, got {created}"))
        .to_string();

    // Before any increment can start, the blue side has to RUN: the service converges on the
    // count it was created with, out of the task set Amazon ECS created for it, and every
    // task of it is a target of the group the service's binding named.
    let converged = poll_until(case, "runningCount to reach the desired count", || async {
        let service = described_service(router, row).await;
        (service["runningCount"].as_i64() == Some(row.desired)
            && service["pendingCount"].as_i64() == Some(0))
        .then_some(service)
    })
    .await;
    assert_eq!(
        converged["taskSets"][0]["status"].as_str(),
        Some(PRIMARY),
        "case {case:?}: the original task set serves production traffic, got {converged}"
    );
    let original_targets = registered(router, &blue).await;
    assert_eq!(
        original_targets.len(),
        usize::try_from(row.desired).expect("the count fits"),
        "case {case:?}: every running task of the original task set is a target of its group, \
         got {original_targets:?}"
    );

    // The application, the configuration the row deploys under where that is one of this
    // account's own rather than a predefined built-in, and the deployment group: the service
    // it targets, and the pair of target groups and the listener its traffic moves between.
    codedeploy_ok(
        router,
        "CreateApplication",
        json!({ "applicationName": row.application, "computePlatform": "ECS" }),
    )
    .await;
    if let Some((routing, percentage, interval)) = row.own_config {
        let traffic_routing = if routing == "TimeBasedCanary" {
            json!({
                "type": routing,
                "timeBasedCanary": {
                    "canaryPercentage": percentage,
                    "canaryInterval": interval,
                },
            })
        } else {
            json!({
                "type": routing,
                "timeBasedLinear": {
                    "linearPercentage": percentage,
                    "linearInterval": interval,
                },
            })
        };
        codedeploy_ok(
            router,
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": row.deployment_config,
                "computePlatform": "ECS",
                "trafficRoutingConfig": traffic_routing,
            }),
        )
        .await;
    }
    // The pair the group names, in the order this row lists it: the group each task set
    // serves through follows the production route, not this order.
    let pair = if row.replacement_listed_first {
        json!([{ "name": row.green_group }, { "name": row.blue_group }])
    } else {
        json!([{ "name": row.blue_group }, { "name": row.green_group }])
    };
    codedeploy_ok(
        router,
        "CreateDeploymentGroup",
        json!({
            "applicationName": row.application,
            "deploymentGroupName": row.group,
            "serviceRoleArn": format!("arn:aws:iam::123456789012:role/{}", row.group),
            "deploymentStyle": {
                "deploymentType": "BLUE_GREEN",
                "deploymentOption": "WITH_TRAFFIC_CONTROL",
            },
            "blueGreenDeploymentConfiguration": {
                "terminateBlueInstancesOnDeploymentSuccess": {
                    "action": "TERMINATE",
                    "terminationWaitTimeInMinutes": 0,
                },
                // A blue/green configuration a deployment group may carry has to
                // say when the replacement task set starts taking the production
                // traffic; continuing straight away is the option that leaves each
                // row here about the move itself.
                "deploymentReadyOption": {
                    "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                    "waitTimeInMinutes": 0,
                },
            },
            "ecsServices": [{ "clusterName": CLUSTER, "serviceName": row.service_name }],
            "loadBalancerInfo": {
                "targetGroupPairInfoList": [{
                    "targetGroups": pair,
                    "prodTrafficRoute": { "listenerArns": [listener] },
                }],
            },
        }),
    )
    .await;

    // The deployment itself: its revision IS the AppSpec, and what that declares is the
    // replacement task set.
    let app_spec = format!(
        "version: 0.0\n\
         Resources:\n\
         \x20 - TargetService:\n\
         \x20     Type: AWS::ECS::Service\n\
         \x20     Properties:\n\
         \x20       TaskDefinition: {replacement_revision}\n\
         \x20       LoadBalancerInfo:\n\
         \x20         ContainerName: {CONTAINER}\n\
         \x20         ContainerPort: {CONTAINER_PORT}\n"
    );
    let deployment = codedeploy_ok(
        router,
        "CreateDeployment",
        json!({
            "applicationName": row.application,
            "deploymentGroupName": row.group,
            "deploymentConfigName": row.deployment_config,
            "revision": {
                "revisionType": "AppSpecContent",
                "appSpecContent": { "content": app_spec },
            },
        }),
    )
    .await;
    let deployment_id = deployment["deploymentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no deploymentId in {deployment}"))
        .to_string();

    Deployed {
        blue,
        green,
        listener,
        original_task_set,
        original_targets,
        original_revision,
        replacement_revision,
        deployment_id,
    }
}

#[tokio::test]
async fn a_code_deploy_ecs_deployment_moves_the_whole_production_route_at_once() {
    deploy_and_move_the_route(&END_ROWS[0]).await;
}

#[tokio::test]
async fn a_code_deploy_ecs_deployment_moves_the_production_route_in_its_canarys_increments() {
    deploy_and_move_the_route(&END_ROWS[1]).await;
}

#[tokio::test]
async fn a_predefined_ecs_canary_leaves_its_first_increments_share_on_the_replacement() {
    stage_the_production_route(&STAGE_ROWS[0]).await;
}

#[tokio::test]
async fn an_own_ecs_canary_leaves_its_canary_percentage_on_the_replacement() {
    stage_the_production_route(&STAGE_ROWS[1]).await;
}

#[tokio::test]
async fn an_own_ecs_linear_shift_leaves_its_linear_percentage_on_the_replacement() {
    stage_the_production_route(&STAGE_ROWS[2]).await;
}

/// Run ONE end-state row: where the deployment ENDS, on an emulator of its own.
async fn deploy_and_move_the_route(row: &Row) {
    let case = row.case;
    let router = emulator();
    let deployed = deploy(&router, row).await;
    let (blue, green, listener) = (&deployed.blue, &deployed.green, &deployed.listener);
    let whole_route_on_green: BTreeMap<String, i64> =
        BTreeMap::from([(green.clone(), WHOLE_ROUTE)]);

    // The replacement task set is installed in the service, running the revision the AppSpec
    // named and not yet serving production traffic.
    let replacement = poll_until(case, "the replacement task set to be installed", || async {
        task_sets(&router, row)
            .await
            .into_iter()
            .find(|(id, held)| {
                id != &deployed.original_task_set && held.revision == deployed.replacement_revision
            })
            .map(|(id, _)| id)
    })
    .await;

    // The move completes once every increment the configuration schedules has been carried
    // out: the listener then forwards to the replacement group alone. WHAT each increment
    // before that leaves on each group is what the staged rows read, and what ONE increment
    // leaves on each group is asserted on the write itself in the `state::ecs_blue_green`
    // unit tests.
    poll_until(case, "the production route to move to the replacement", || async {
        (production_shares(&router, listener, Reader::Listener).await == whole_route_on_green)
            .then_some(())
    })
    .await;
    let replacement_targets = registered(&router, green).await;
    assert_eq!(
        replacement_targets.len(),
        usize::try_from(row.desired).expect("the count fits"),
        "case {case:?}: every running task of the replacement task set is a target of its \
         group, got {replacement_targets:?}"
    );
    assert!(
        replacement_targets.is_disjoint(&deployed.original_targets),
        "case {case:?}: the replacement task set runs its own tasks, got \
         {replacement_targets:?} beside {:?}",
        deployed.original_targets
    );

    // The replacement task set is the one serving production traffic, the original one is
    // taken away, and the service is back to the count it wants.
    let settled = poll_until(case, "the original task set to be terminated", || async {
        let held = task_sets(&router, row).await;
        (held.len() == 1 && held.contains_key(&replacement)).then_some(held)
    })
    .await;
    let held = settled
        .get(&replacement)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the replacement task set"));
    assert_eq!(
        (held.status.as_str(), held.revision.as_str()),
        (PRIMARY, deployed.replacement_revision.as_str()),
        "case {case:?}: the replacement task set serves production traffic, running the \
         revision the AppSpec named"
    );
    assert_eq!(
        held.running, row.desired,
        "case {case:?}: the replacement task set holds the service's desired count"
    );
    let service = poll_until(
        case,
        "the service to hold only the replacement's tasks",
        || async {
            let service = described_service(&router, row).await;
            (service["runningCount"].as_i64() == Some(row.desired)).then_some(service)
        },
    )
    .await;
    assert_eq!(
        service["taskDefinition"].as_str(),
        Some(deployed.replacement_revision.as_str()),
        "case {case:?}: the service reports the revision its primary task set runs, got \
         {service}"
    );

    // And the deployment that did all of it reports the outcome of what it did.
    let finished = poll_until(case, "the deployment to reach a terminal status", || async {
        let read = codedeploy_ok(
            &router,
            "GetDeployment",
            json!({ "deploymentId": deployed.deployment_id }),
        )
        .await;
        read["deploymentInfo"]["completeTime"]
            .is_null()
            .then_some(())
            .map_or(Some(read), |()| None)
    })
    .await;
    assert_eq!(
        finished["deploymentInfo"]["status"].as_str(),
        Some(SUCCEEDED),
        "case {case:?}: expected a deployment that succeeded, got {finished}"
    );
    // The deployment is over, so the route it moved is settled: BOTH readers of it report the
    // whole of it on the replacement group, and nothing is left on the original one.
    settled_route(&router, case, listener, &whole_route_on_green).await;
    assert!(
        !production_shares(&router, listener, Reader::DefaultRule)
            .await
            .contains_key(blue),
        "case {case:?}: the original target group carries none of the route once the \
         deployment succeeded"
    );
}

/// Run ONE staged row: what a client reads WHILE one increment's window is open, on an
/// emulator of its own.
async fn stage_the_production_route(staged: &StageRow) {
    let row = &staged.row;
    let case = row.case;
    let router = emulator();
    let deployed = deploy(&router, row).await;
    let (blue, green, listener) = (&deployed.blue, &deployed.green, &deployed.listener);
    let whole_route_on_blue: BTreeMap<String, i64> = BTreeMap::from([(blue.clone(), WHOLE_ROUTE)]);

    // The first increment of the schedule: the route leaves the original group alone for the
    // first time, which is the stage these rows read.
    let staged_route = poll_until(
        case,
        "the first increment to move its share of the route",
        || async {
            let route = production_shares(&router, listener, Reader::Listener).await;
            (route != whole_route_on_blue).then_some(route)
        },
    )
    .await;
    let expected: BTreeMap<String, i64> = BTreeMap::from([
        (blue.clone(), WHOLE_ROUTE - staged.first_stage),
        (green.clone(), staged.first_stage),
    ]);
    assert_eq!(
        staged_route, expected,
        "case {case:?}: expected the route split {expected:?} by the first increment, got \
         {staged_route:?}"
    );

    // Inside that window the replacement task set runs the service's tasks and holds its own
    // targets, while the task set serving production traffic is still the ORIGINAL one: a
    // stage splits the route rather than cutting over.
    let held = task_sets(&router, row).await;
    let original = held
        .get(&deployed.original_task_set)
        .unwrap_or_else(|| panic!("case {case:?}: the original task set is gone: {held:?}"));
    assert_eq!(
        (original.status.as_str(), original.revision.as_str()),
        (PRIMARY, deployed.original_revision.as_str()),
        "case {case:?}: the original task set still serves production traffic, got {held:?}"
    );
    let replacement = held
        .iter()
        .find(|(id, view)| {
            *id != &deployed.original_task_set && view.revision == deployed.replacement_revision
        })
        .map(|(_, view)| view)
        .unwrap_or_else(|| panic!("case {case:?}: no replacement task set in {held:?}"));
    assert_eq!(
        (replacement.status.as_str(), replacement.running),
        (ACTIVE, row.desired),
        "case {case:?}: the replacement task set runs the service's count without serving \
         production traffic, got {replacement:?}"
    );
    let green_targets = registered(&router, green).await;
    assert_eq!(
        green_targets.len(),
        usize::try_from(row.desired).expect("the count fits"),
        "case {case:?}: expected {} target(s) of the replacement group, got {green_targets:?}",
        row.desired
    );
    assert!(
        green_targets.is_disjoint(&deployed.original_targets),
        "case {case:?}: the replacement task set runs its own tasks, got {green_targets:?} \
         beside {:?}",
        deployed.original_targets
    );
    assert_eq!(
        registered(&router, blue).await,
        deployed.original_targets,
        "case {case:?}: the original task set keeps serving its share of the route, so its \
         targets stay registered"
    );

    // The deployment is NOT done: the remainder of the route moves only once the interval its
    // configuration states has elapsed, which no part of this run waits for.
    let status = deployment_status(&router, &deployed.deployment_id).await;
    assert_eq!(
        status, IN_PROGRESS,
        "case {case:?}: a deployment with an increment still to come is in progress, got \
         {status:?}"
    );
    // So the split is settled for the whole of that window: reading it again — through either
    // reader — leaves it where the first increment put it.
    settled_route(&router, case, listener, &staged_route).await;
}
