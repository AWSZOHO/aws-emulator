// SPDX-License-Identifier: CC0-1.0

//! The INFRASTRUCTURE a gateway manages, as `DescribeGatewayResources` reports it — driven end
//! to end over HTTP, across the three services that own the resources involved.
//!
//! The rule under test: a gateway manages infrastructure exactly while a service of an
//! associated cluster uses it, and `DescribeGatewayResources` reports the ARNs of what it
//! manages, grouped by gateway type.
//!
//! * `CreateGateway`: "The load balancers and other infrastructure that a gateway manages aren't
//!   created until a service in an associated cluster begins using the gateway" — a service uses
//!   a gateway exactly while it holds a gateway route on it — and
//!   `DisassociateGatewayFromCluster`: "No infrastructure changes are made until the affected
//!   services are updated", so what the gateway manages goes when the routes over it do.
//! * `DescribeGatewayResources` "returns the infrastructure that a gateway has created and
//!   manages … Responses include only the Amazon Resource Names (ARNs) of gateway-managed
//!   infrastructure. For the current state of a resource, describe it with the corresponding
//!   Amazon Web Services service (Elastic Load Balancing, Amazon EC2, or Amazon Web Services
//!   Certificate Manager)." So every ARN it reports has to name a resource the service that OWNS
//!   it answers for, which is what the cross-service assertions below check: the load balancer
//!   and its listener through Elastic Load Balancing's own `DescribeLoadBalancers` and
//!   `DescribeListeners`, and the security group through Amazon EC2's own
//!   `DescribeSecurityGroups`.
//! * The request's own members: `maxResults` — "The maximum number of results that the operation
//!   returns in a single page. The maximum value is 20 and the default is 10" — and `nextToken`,
//!   "the nextToken value returned from a previous paginated request", which only this read's own
//!   tokens are.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so nothing reaches into the state struct and a response that is not computed
//! from persisted state cannot pass.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, refusal,
    seed_awsvpc_subnets, string,
};
use crate::express_gateway_services::infrastructure_role;
use crate::load_balancer_target_groups::{elb_call, first_text};

/// The cluster, gateway, task-definition family and service every case of this suite builds.
const CLUSTER: &str = "resources-main";
const GATEWAY: &str = "resources-gateway";
const FAMILY: &str = "resources-family";
const SERVICE: &str = "resources-web";

/// The service port the connector routes ingress traffic to (`GatewayConnector$portName`: "the
/// name of the service port that the gateway routes ingress traffic to"), named by a
/// `portMappings` entry of the revision the service deploys.
const PORT_NAME: &str = "http";

/// The port a SECOND service of the same cluster routes ingress traffic to, so a case can put
/// two services behind the one gateway.
const SECOND_PORT_NAME: &str = "grpc";

/// That second service's name.
const SECOND_SERVICE: &str = "resources-api";

/// The one port and the one protocol a gateway's load balancer listener serves —
/// `HostSharedAlbConfiguration$port`: "The port that the load balancer listener uses is 443. The
/// gateway supports only HTTPS at port 443", and `$protocol`: "The protocol for the load balancer
/// listener is `HTTPS`. No other protocol is supported."
const LISTENER_PORT: &str = "443";
const LISTENER_PROTOCOL: &str = "HTTPS";

/// The sentences and classes this read refuses with.
const PAGE_SIZE_OUT_OF_RANGE: &str = "maxResults must be between 1 and 20";
const INVALID_NEXT_TOKEN: &str = "Invalid nextToken";
const INVALID_IDENTIFIER: &str = "The gateway identifier is invalid";
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";
const CLIENT_EXCEPTION: &str = "ClientException";
const INVALID_PARAMETER: &str = "InvalidParameterException";
const ACCESS_DENIED: &str = "AccessDeniedException";

/// A router carrying Amazon ECS beside the two services that OWN the resources a gateway
/// manages, over one shared engine: Elastic Load Balancing v2, which holds the load balancers
/// and listeners, and Amazon EC2, which holds the network they run in and the security groups
/// attached to them.
///
/// Both are mounted because this suite checks the ARNs Amazon ECS reports against the services
/// that answer for those resources, through their own APIs — a suite that asserted only what
/// Amazon ECS said would be asserting nothing about whether the resources exist.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // The subnets the service's own `awsvpc` placement names ([`awsvpc_network_configuration`]);
    // the gateway's load balancers run in the account's DEFAULT VPC, which Amazon EC2
    // materialises itself.
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(engine));
    router
}

/// Register the revision the service of this suite deploys. Its container publishes the port the
/// connector routes ingress traffic to.
async fn register_family(router: &MultiServiceRouter, case: &str) {
    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container["portMappings"] = json!([
        { "name": PORT_NAME, "containerPort": 80, "protocol": "tcp" },
        { "name": SECOND_PORT_NAME, "containerPort": 50051, "protocol": "tcp" },
    ]);
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
}

/// A cluster, a gateway, the revision and the association — everything but the SERVICE whose
/// connector is what brings the gateway into use.
async fn environment(case: &str) -> (MultiServiceRouter, String) {
    let router = emulator();
    let cluster = create_cluster(&router, CLUSTER, case).await;
    let created = ok(
        &router,
        "CreateGateway",
        json!({
            "name": GATEWAY,
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "scheme": "internet-facing" } },
        }),
        case,
    )
    .await;
    let gateway = string(&created, "gatewayArn", case);
    register_family(&router, case).await;
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": gateway, "cluster": cluster }),
        case,
    )
    .await;
    (router, gateway)
}

/// Create the service whose gateway connector puts the gateway into use.
async fn create_service(router: &MultiServiceRouter, case: &str) {
    create_service_named(router, SERVICE, PORT_NAME, case).await;
}

/// Create one service of the cluster with a connector on `port_name`.
async fn create_service_named(
    router: &MultiServiceRouter,
    name: &str,
    port_name: &str,
    case: &str,
) {
    ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "networkConfiguration": awsvpc_network_configuration(),
            "gatewayConnectors": [{ "portName": port_name }],
        }),
        case,
    )
    .await;
}

/// What `DescribeGatewayResources` answers for `gateway`, with the members the request names.
async fn describe_resources(
    router: &MultiServiceRouter,
    gateway: &str,
    extra: Value,
    case: &str,
) -> Value {
    let mut request = json!({ "gateway": gateway });
    crate::ecs_wire::with_members(&mut request, extra);
    ok(router, "DescribeGatewayResources", request, case).await
}

/// The `hostSharedAlb` groups a `DescribeGatewayResources` answer carries, asserting the union
/// carries that variant: it is the one member `GatewayInfrastructureResources` declares, and a
/// gateway of this service is of that type.
fn host_shared_alb(answer: &Value, gateway: &str, case: &str) -> Vec<Value> {
    let resources = &answer["gatewayResources"];
    assert_eq!(
        string(resources, "gatewayArn", case),
        gateway,
        "case {case:?}: expected the resources of {gateway}, got {answer}"
    );
    list(&resources["resources"], "hostSharedAlb", case)
}

/// The gateway's resources once it has allocated a load balancer, looked for until it has: the
/// load balancer is created while the first route of the gateway is, which the CLOCK carries out
/// — so a case waits for the CONDITION rather than for a span ([`poll_until`]).
async fn settled_resources(router: &MultiServiceRouter, gateway: &str, case: &str) -> Vec<Value> {
    let answer = poll_until(
        case,
        "the gateway to report the load balancer it manages",
        || describe_resources(router, gateway, json!({}), case),
        |answered| {
            !answered["gatewayResources"]["resources"]["hostSharedAlb"]
                .as_array()
                .map(Vec::is_empty)
                .unwrap_or(true)
        },
    )
    .await;
    host_shared_alb(&answer, gateway, case)
}

/// The route ARNs `ListGatewayRoutes` reports for `gateway`, sorted — the set the resources the
/// gateway manages are asserted to carry.
async fn route_arns(router: &MultiServiceRouter, gateway: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "ListGatewayRoutes",
        json!({ "gateway": gateway }),
        case,
    )
    .await;
    let mut arns: Vec<String> = list(&body, "gatewayRoutes", case)
        .iter()
        .map(|route| string(route, "gatewayRouteArn", case))
        .collect();
    arns.sort();
    arns
}

/// What `DescribeGateway` reports as the number of load balancers the gateway has allocated
/// (`DescribeGatewayAlbConfiguration$currentAlbCount`).
async fn current_alb_count(router: &MultiServiceRouter, gateway: &str, case: &str) -> i64 {
    let body = ok(router, "DescribeGateway", json!({ "gateway": gateway }), case).await;
    body["gateway"]["configuration"]["hostSharedAlb"]["currentAlbCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a currentAlbCount, got {body}"))
}

#[tokio::test]
async fn a_gateway_reports_the_infrastructure_it_manages_once_a_service_uses_it() {
    let case = "the infrastructure a gateway manages";
    let (router, gateway) = environment(case).await;

    // A gateway no service uses manages nothing: the read answers for the gateway and reports no
    // load balancer under its type, rather than refusing or reporting one that is not there.
    let before = describe_resources(&router, &gateway, json!({}), case).await;
    assert!(
        host_shared_alb(&before, &gateway, case).is_empty(),
        "case {case:?}: expected a gateway no service uses to manage nothing, got {before}"
    );
    assert!(
        before["nextToken"].is_null(),
        "case {case:?}: expected no nextToken on the last page, got {before}"
    );
    assert_eq!(
        current_alb_count(&router, &gateway, case).await,
        0,
        "case {case:?}: expected a gateway no service uses to have allocated no load balancer"
    );

    // A service of the associated cluster declares a connector, so it begins using the gateway:
    // the gateway allocates the load balancer its ingress traffic arrives on.
    create_service(&router, case).await;
    let groups = settled_resources(&router, &gateway, case).await;
    assert_eq!(
        groups.len(),
        1,
        "case {case:?}: expected the one shared load balancer of a host-based gateway, got \
         {groups:?}"
    );
    let group = &groups[0];
    assert_eq!(
        current_alb_count(&router, &gateway, case).await,
        1,
        "case {case:?}: expected currentAlbCount to count the load balancer the gateway \
         allocated, got {group}"
    );

    // "The Amazon Resource Names (ARNs) of the gateway routes that use this load balancer for
    // ingress": the routes of the gateway, as the listing that reports them reports them.
    let mut reported: Vec<String> = list(group, "gatewayRouteArns", case)
        .iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a route ARN, got {group}"))
                .to_string()
        })
        .collect();
    reported.sort();
    let routes = route_arns(&router, &gateway, case).await;
    assert!(
        !routes.is_empty() && reported == routes,
        "case {case:?}: expected the load balancer to carry the gateway's own routes {routes:?}, \
         got {reported:?}"
    );

    // Every ARN it reports names a resource the service that OWNS it answers for.
    let load_balancer = string(group, "loadBalancerArn", case);
    let described = elb_call(
        &router,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", load_balancer.as_str())],
    )
    .await;
    assert_eq!(described.0, 200, "case {case:?}: expected Elastic Load Balancing to hold the load balancer {load_balancer}, got {described:?}");
    assert_eq!(
        first_text(&described.1, "LoadBalancerArn").as_deref(),
        Some(load_balancer.as_str()),
        "case {case:?}: expected DescribeLoadBalancers to report {load_balancer}, got {}",
        described.1
    );

    let listener = string(group, "listenerArn", case);
    let listeners = elb_call(
        &router,
        "DescribeListeners",
        &[("ListenerArns.member.1", listener.as_str())],
    )
    .await;
    assert_eq!(
        listeners.0, 200,
        "case {case:?}: expected Elastic Load Balancing to hold the listener {listener}, got {listeners:?}"
    );
    for (member, expected) in [
        ("ListenerArn", listener.as_str()),
        ("LoadBalancerArn", load_balancer.as_str()),
        ("Port", LISTENER_PORT),
        ("Protocol", LISTENER_PROTOCOL),
    ] {
        assert_eq!(
            first_text(&listeners.1, member).as_deref(),
            Some(expected),
            "case {case:?}: expected the gateway's listener to report {member} {expected}, got {}",
            listeners.1
        );
    }

    // "The ID of the security group attached to the load balancer", which Amazon EC2 holds.
    let security_group = string(group, "securityGroup", case);
    let groups_xml = crate::ecs_wire::ec2(
        &router,
        "DescribeSecurityGroups",
        &[("GroupId.1", security_group.as_str())],
        case,
    )
    .await;
    assert_eq!(
        crate::ecs_wire::xml_element(&groups_xml, "groupId").as_deref(),
        Some(security_group.as_str()),
        "case {case:?}: expected Amazon EC2 to hold the security group {security_group}, got \
         {groups_xml}"
    );

    // Both documented forms of the `gateway` member name the same gateway, so both answer the
    // same infrastructure.
    let by_name = describe_resources(&router, GATEWAY, json!({}), case).await;
    assert_eq!(
        host_shared_alb(&by_name, &gateway, case),
        groups,
        "case {case:?}: expected the gateway's name and its ARN to answer alike, got {by_name}"
    );

    // A SECOND service of the cluster uses the same gateway: the services behind a host-based
    // shared gateway share its load balancer, so the gateway allocates no second one and the
    // load balancer it has carries the routes of both.
    create_service_named(&router, SECOND_SERVICE, SECOND_PORT_NAME, case).await;
    let shared = poll_until(
        case,
        "the shared load balancer to carry the routes of both services",
        || describe_resources(&router, &gateway, json!({}), case),
        |answered| {
            answered["gatewayResources"]["resources"]["hostSharedAlb"][0]["gatewayRouteArns"]
                .as_array()
                .map(|arns| arns.len() == 2)
                .unwrap_or(false)
        },
    )
    .await;
    let shared_groups = host_shared_alb(&shared, &gateway, case);
    assert_eq!(
        shared_groups.len(),
        1,
        "case {case:?}: expected the two services to share one load balancer, got {shared}"
    );
    assert_eq!(
        string(&shared_groups[0], "loadBalancerArn", case),
        load_balancer,
        "case {case:?}: expected the shared load balancer to be the one already allocated, got \
         {shared}"
    );
    let mut shared_routes: Vec<String> = list(&shared_groups[0], "gatewayRouteArns", case)
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect();
    shared_routes.sort();
    assert_eq!(
        shared_routes,
        route_arns(&router, &gateway, case).await,
        "case {case:?}: expected the shared load balancer to carry every route of the gateway, \
         got {shared}"
    );
    assert_eq!(
        current_alb_count(&router, &gateway, case).await,
        1,
        "case {case:?}: expected a second service to share the allocated load balancer rather \
         than add one"
    );

    // And a page that holds every group reports no token to continue from.
    let paged = describe_resources(&router, &gateway, json!({ "maxResults": 1 }), case).await;
    assert_eq!(
        host_shared_alb(&paged, &gateway, case).len(),
        1,
        "case {case:?}: expected a page of one group, got {paged}"
    );
    assert!(
        paged["nextToken"].is_null(),
        "case {case:?}: expected no nextToken once every group has been reported, got {paged}"
    );
}

#[tokio::test]
async fn the_infrastructure_goes_when_nothing_uses_the_gateway_any_more() {
    let case = "what takes a gateway's infrastructure away";
    let (router, gateway) = environment(case).await;
    create_service(&router, case).await;
    let groups = settled_resources(&router, &gateway, case).await;
    let load_balancer = string(&groups[0], "loadBalancerArn", case);

    // "The updated set of gateway connectors that connect the service to a gateway ingress path":
    // an update carrying none detaches the service, so nothing uses the gateway any more and the
    // infrastructure it managed for that service goes with the route.
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "gatewayConnectors": [],
        }),
        case,
    )
    .await;
    let after = poll_until(
        case,
        "the gateway to report no infrastructure",
        || describe_resources(&router, &gateway, json!({}), case),
        |answered| {
            answered["gatewayResources"]["resources"]["hostSharedAlb"]
                .as_array()
                .map(Vec::is_empty)
                .unwrap_or(false)
        },
    )
    .await;
    assert!(
        host_shared_alb(&after, &gateway, case).is_empty(),
        "case {case:?}: expected the released infrastructure to be gone, got {after}"
    );
    assert_eq!(
        current_alb_count(&router, &gateway, case).await,
        0,
        "case {case:?}: expected currentAlbCount to fall with the released load balancer"
    );

    // And it is gone from the service that HELD it, not merely from what Amazon ECS reports.
    let described = elb_call(
        &router,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", load_balancer.as_str())],
    )
    .await;
    assert_eq!(
        described.0, 400,
        "case {case:?}: expected Elastic Load Balancing to hold {load_balancer} no longer, got \
         {described:?}"
    );
}

#[tokio::test]
async fn a_request_this_read_cannot_act_on_is_refused() {
    let case = "the requests this read refuses";
    let (router, gateway) = environment(case).await;
    create_service(&router, case).await;
    settled_resources(&router, &gateway, case).await;

    // A page size outside the range the member documents names no page this read serves, at
    // either end of it; the bounds themselves are served.
    for size in [0, -1, 21, 1000] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayResources",
            json!({ "gateway": gateway, "maxResults": size }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, PAGE_SIZE_OUT_OF_RANGE),
            "case {case:?}: expected a page size of {size} to be refused as the client action it \
             is"
        );
    }
    for size in [1, 10, 20] {
        let answered = describe_resources(&router, &gateway, json!({ "maxResults": size }), case)
            .await;
        assert!(
            !host_shared_alb(&answered, &gateway, case).is_empty(),
            "case {case:?}: expected a page size of {size} to be served, got {answered}"
        );
    }

    // A `nextToken` this read never minted names no page at all, whatever a caller assembled it
    // from — including the gateway's own identifiers.
    for token in [
        "not-a-token",
        "",
        GATEWAY,
        gateway.as_str(),
        "0123456789abcdef",
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayResources",
            json!({ "gateway": gateway, "nextToken": token }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, INVALID_NEXT_TOKEN),
            "case {case:?}: expected the token {token:?} to name no page of this read"
        );
    }

    // A value that is in NEITHER form the member documents identifies no gateway in any account.
    for identifier in [
        "not a gateway name",
        "arn:aws:ecs:us-west-2:000000000000:cluster/resources-main",
        "arn:aws:ecs:us-west-2:000000000000:gateway/resources-gateway",
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayResources",
            json!({ "gateway": identifier }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, INVALID_IDENTIFIER),
            "case {case:?}: expected the identifier {identifier:?} to be refused as invalid"
        );
    }

    // And a well-formed reference this account resolves no gateway of its own for is refused
    // with the one sentence this surface publishes for a gateway it will not act on — which says
    // no more to a caller that may not see a gateway than to one naming a gateway that is not
    // there.
    for identifier in [
        "resources-absent".to_string(),
        format!("arn:aws:ecs:us-west-2:000000000000:gateway/resources-absent/{}", "0".repeat(8)),
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayResources",
            json!({ "gateway": identifier }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, REFERENCE_DENIED),
            "case {case:?}: expected the reference {identifier:?} to be refused as a gateway this \
             account resolves nothing for"
        );
    }
}
