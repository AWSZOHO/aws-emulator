// SPDX-License-Identifier: CC0-1.0

//! The infrastructure a gateway ROUTE reports, and the ONE set of resources every gateway read
//! names — driven end to end over HTTP, across the three services that own those resources.
//!
//! The rule under test: the load balancer, listener and security group a gateway manages are
//! identified by the records the services that OWN them hold, so every Amazon ECS read that
//! names that infrastructure — the gateway's own resource read (`DescribeGatewayResources`) and
//! the read of each route carried over it (`DescribeGatewayRoute`) — names the SAME resources,
//! and each identifier resolves in the service that answers for it.
//!
//! * `DescribeGatewayRoute` "describes a gateway route, including its status, the service it
//!   routes traffic to, and the service-specific infrastructure … that the gateway manages for
//!   it", and `GatewayRouteAlbResources` is "the Application Load Balancer resources that a
//!   gateway manages for a route".
//! * `DescribeGatewayResources` "returns the infrastructure that a gateway has created and
//!   manages, so that you can follow the traffic path from top-level shared resources, such as
//!   load balancers, to the service-specific resources represented as gateway routes" — the two
//!   reads are the two ends of one traffic path, so they cannot name different load balancers.
//! * "Responses include only the Amazon Resource Names (ARNs) of gateway-managed
//!   infrastructure. For the current state of a resource, describe it with the corresponding
//!   Amazon Web Services service (Elastic Load Balancing, Amazon EC2, …)": every ARN reported is
//!   asserted against the service that holds that resource.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so a response that is not computed from persisted state cannot pass.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, refusal,
    seed_awsvpc_subnets, string,
};
use crate::express_gateway_services::infrastructure_role;
use crate::load_balancer_target_groups::{elb_call, first_text};

/// The cluster, gateway, revision family and services this suite builds.
const CLUSTER: &str = "route-resources-main";
const GATEWAY: &str = "route-resources-gateway";
const FAMILY: &str = "route-resources-family";

/// The services behind the gateway and the service port each one's connector routes ingress
/// traffic to (`GatewayConnector$portName`), named by a `portMappings` entry of the revision
/// they deploy. Two of them, because the services behind a host-based SHARED load balancer share
/// it: both routes must name the one load balancer the gateway manages.
const SERVICES: [(&str, &str); 2] = [("route-resources-web", "http"), ("route-resources-api", "grpc")];

/// The refusal classes and sentences this read publishes.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const INVALID_ROUTE_ARN: &str = "The gateway route ARN is invalid";
const ROUTE_NOT_FOUND: &str = "Gateway route not found.";

/// A router carrying Amazon ECS beside the two services that OWN the resources a gateway
/// manages, over one shared engine: Elastic Load Balancing v2, which holds the load balancer and
/// its listener, and Amazon EC2, which holds the network they run in and the security group
/// attached to them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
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

/// A cluster, a gateway associated with it, the revision the services deploy, and one service
/// per row of [`SERVICES`] — each declaring the gateway connector that puts the gateway into
/// use. Answers the gateway's ARN.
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

    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container["portMappings"] = json!([
        { "name": SERVICES[0].1, "containerPort": 80, "protocol": "tcp" },
        { "name": SERVICES[1].1, "containerPort": 50051, "protocol": "tcp" },
    ]);
    ok(
        &router,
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
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": gateway, "cluster": cluster }),
        case,
    )
    .await;
    for (name, port_name) in SERVICES {
        ok(
            &router,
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
    (router, gateway)
}

/// What `DescribeGatewayRoute` answers for `route_arn`.
async fn describe_route(router: &MultiServiceRouter, route_arn: &str, case: &str) -> Value {
    ok(
        router,
        "DescribeGatewayRoute",
        json!({ "gatewayRouteArn": route_arn }),
        case,
    )
    .await
}

/// The `hostSharedAlb` groups a route read reports, asserting the union carries that variant —
/// the one member `GatewayRouteResources` declares, and the type every gateway of this service
/// is of.
fn route_groups(answer: &Value, case: &str) -> Vec<Value> {
    list(&answer["gatewayRoute"]["resources"], "hostSharedAlb", case)
}

/// The gateway's own resource groups, once it has allocated the load balancer its routes are
/// carried over — looked for until it has, since that work is the CLOCK's ([`poll_until`]).
async fn settled_gateway_groups(
    router: &MultiServiceRouter,
    gateway: &str,
    case: &str,
) -> Vec<Value> {
    let answer = poll_until(
        case,
        "the gateway to report the load balancer it manages",
        || {
            ok(
                router,
                "DescribeGatewayResources",
                json!({ "gateway": gateway }),
                case,
            )
        },
        |answered| {
            !answered["gatewayResources"]["resources"]["hostSharedAlb"]
                .as_array()
                .map(Vec::is_empty)
                .unwrap_or(true)
        },
    )
    .await;
    list(
        &answer["gatewayResources"]["resources"],
        "hostSharedAlb",
        case,
    )
}

/// The routes of `gateway`, as the listing that reports them reports them: each route's ARN
/// beside the service it routes traffic to and the port it targets.
async fn routes_of(router: &MultiServiceRouter, gateway: &str, case: &str) -> Vec<Value> {
    let body = ok(
        router,
        "ListGatewayRoutes",
        json!({ "gateway": gateway }),
        case,
    )
    .await;
    let mut routes = list(&body, "gatewayRoutes", case);
    routes.sort_by_key(|route| string(route, "gatewayRouteArn", case));
    routes
}

#[tokio::test]
async fn every_route_of_a_gateway_names_the_infrastructure_the_gateway_manages() {
    let case = "the resources a gateway route reports";
    let (router, gateway) = environment(case).await;

    // The gateway's own report of what it manages: the one shared load balancer its routes are
    // carried over.
    let gateway_groups = settled_gateway_groups(&router, &gateway, case).await;
    assert_eq!(
        gateway_groups.len(),
        1,
        "case {case:?}: expected the one shared load balancer of a host-based gateway, got \
         {gateway_groups:?}"
    );
    let load_balancer = string(&gateway_groups[0], "loadBalancerArn", case);
    let listener = string(&gateway_groups[0], "listenerArn", case);
    let security_group = string(&gateway_groups[0], "securityGroup", case);

    // EVERY route the gateway carries, whichever service holds it and whichever port it targets,
    // reports that same load balancer, listener and security group: the rows span the services
    // behind one gateway and the ports they are reached on.
    let routes = routes_of(&router, &gateway, case).await;
    assert_eq!(
        routes.len(),
        SERVICES.len(),
        "case {case:?}: expected one route per service of the cluster, got {routes:?}"
    );
    for route in &routes {
        let route_arn = string(route, "gatewayRouteArn", case);
        let answered = describe_route(&router, &route_arn, case).await;
        let reported = &answered["gatewayRoute"];
        // The relation the route IS, as its own read reports it beside the listing.
        for member in [
            "gatewayRouteArn",
            "serviceArn",
            "serviceContainerPortName",
            "status",
        ] {
            assert_eq!(
                string(reported, member, case),
                string(route, member, case),
                "case {case:?}: expected the route read and the route listing to agree about \
                 {member} of {route_arn}, got {answered}"
            );
        }

        let groups = route_groups(&answered, case);
        assert_eq!(
            groups.len(),
            1,
            "case {case:?}: expected the route to be carried over the gateway's one load \
             balancer, got {answered}"
        );
        assert_eq!(
            (
                string(&groups[0], "loadBalancerArn", case),
                string(&groups[0], "listenerArn", case),
            ),
            (load_balancer.clone(), listener.clone()),
            "case {case:?}: expected the route {route_arn} to name the load balancer and \
             listener the gateway manages, got {answered}"
        );

        // "The ARNs of the security group" the gateway attaches to that load balancer, and of
        // the rules on it: the group is the one the gateway read reports by id, so the two
        // identify ONE group, and each rule ARN is one Amazon EC2 answers for.
        let groups_of_the_load_balancer = list(&groups[0], "loadBalancerSecurityGroups", case);
        assert_eq!(
            groups_of_the_load_balancer.len(),
            1,
            "case {case:?}: expected the one group the gateway manages for its load balancer, \
             got {answered}"
        );
        let group_arn = string(&groups_of_the_load_balancer[0], "arn", case);
        assert!(
            group_arn.ends_with(&format!("security-group/{security_group}")),
            "case {case:?}: expected the route's security-group ARN to name the group {security_group} \
             the gateway read reports, got {group_arn}"
        );
        let group_xml = crate::ecs_wire::ec2(
            &router,
            "DescribeSecurityGroups",
            &[("GroupId.1", security_group.as_str())],
            case,
        )
        .await;
        assert_eq!(
            crate::ecs_wire::xml_element(&group_xml, "groupId").as_deref(),
            Some(security_group.as_str()),
            "case {case:?}: expected Amazon EC2 to hold the security group {security_group}, got \
             {group_xml}"
        );
        let held_rules = crate::ecs_wire::ec2(
            &router,
            "DescribeSecurityGroupRules",
            &[
                ("Filter.1.Name", "group-id"),
                ("Filter.1.Value.1", security_group.as_str()),
            ],
            case,
        )
        .await;
        let held_rule_arns = crate::ecs_wire::xml_elements(&held_rules, "securityGroupRuleArn");
        let mut reported_rule_arns: Vec<String> =
            list(&groups_of_the_load_balancer[0], "ruleArns", case)
                .iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect();
        reported_rule_arns.sort();
        assert!(
            !reported_rule_arns.is_empty(),
            "case {case:?}: expected the gateway's own inbound rule on {security_group}, got \
             {answered}"
        );
        for reported_rule in &reported_rule_arns {
            assert!(
                held_rule_arns.contains(reported_rule),
                "case {case:?}: expected Amazon EC2 to hold the rule {reported_rule}, it holds \
                 {held_rule_arns:?}"
            );
        }
    }

    // And the load balancer and listener both reads name are the ones Elastic Load Balancing
    // itself answers for.
    let described = elb_call(
        &router,
        "DescribeLoadBalancers",
        &[("LoadBalancerArns.member.1", load_balancer.as_str())],
    )
    .await;
    assert_eq!(
        first_text(&described.1, "LoadBalancerArn").as_deref(),
        Some(load_balancer.as_str()),
        "case {case:?}: expected Elastic Load Balancing to hold {load_balancer}, got {}",
        described.1
    );
    let listeners = elb_call(
        &router,
        "DescribeListeners",
        &[("ListenerArns.member.1", listener.as_str())],
    )
    .await;
    assert_eq!(
        first_text(&listeners.1, "LoadBalancerArn").as_deref(),
        Some(load_balancer.as_str()),
        "case {case:?}: expected the listener {listener} to be the one on {load_balancer}, got {}",
        listeners.1
    );
}

#[tokio::test]
async fn a_route_read_refuses_a_value_that_addresses_no_route() {
    let case = "the requests a route read refuses";
    let (router, gateway) = environment(case).await;
    settled_gateway_groups(&router, &gateway, case).await;
    let routes = routes_of(&router, &gateway, case).await;
    let held = string(&routes[0], "gatewayRouteArn", case);

    // A value that is in NO form a gateway route's ARN takes addresses no route in any account:
    // the rows span a bare name, another resource type of this service, another service's
    // namespace, and a route ARN cut short of the segments one carries.
    let truncated = held.rsplit_once('/').map(|(head, _)| head.to_string());
    for identifier in [
        "not-a-route".to_string(),
        format!("arn:aws:ecs:us-west-2:000000000000:gateway/{GATEWAY}/00000001"),
        format!("arn:aws:ecs:us-west-2:000000000000:cluster/{CLUSTER}"),
        "arn:aws:elasticloadbalancing:us-west-2:000000000000:gateway-route/a/b/c".to_string(),
        truncated.unwrap_or_default(),
        format!("{held}/extra"),
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayRoute",
            json!({ "gatewayRouteArn": identifier }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, INVALID_ROUTE_ARN),
            "case {case:?}: expected the value {identifier:?} to address no gateway route"
        );
    }

    // And a WELL-FORMED route ARN this account holds no route under is the absence this read
    // models an error for, rather than a malformed identifier — including one that names another
    // Region's or another account's route, which this account holds none of either.
    let absent = held
        .rsplit_once('/')
        .map(|(head, _)| format!("{head}/00000000-0000-4000-8000-000000000000"));
    for identifier in [
        absent.unwrap_or_default(),
        format!("arn:aws:ecs:us-west-2:000000000000:gateway-route/{GATEWAY}/00000001/00000002"),
        held.replacen("us-west-2", "eu-west-1", 1),
        held.replacen("000000000000", "123456789012", 1),
    ] {
        let (code, message) = refusal(
            &router,
            "DescribeGatewayRoute",
            json!({ "gatewayRouteArn": identifier }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (RESOURCE_NOT_FOUND, ROUTE_NOT_FOUND),
            "case {case:?}: expected the ARN {identifier:?} to name no route of this account"
        );
    }
}
