// SPDX-License-Identifier: CC0-1.0

//! The READ of one gateway route, driven end to end over HTTP, against the lifetime of the
//! relation that route IS.
//!
//! The rule under test: a gateway route is not a resource of its own but the relation between a
//! live service's gateway connector and a gateway its cluster is associated with
//! (`GatewayRoute`: "the association between a service and a gateway and the service-specific
//! infrastructure that the gateway manages"), so `DescribeGatewayRoute` — which "describes a
//! gateway route, including its status, the service it routes traffic to, and the
//! service-specific infrastructure … that the gateway manages for it" — answers the route for
//! as long as that relation holds, and answers the absence this read models an error for
//! (`ResourceNotFoundException`: "The specified resource wasn't found") for every well-formed
//! route ARN this account holds no route under, the ARN of a route whose relation has ENDED
//! included.
//!
//! The rows span the ways a relation ends, since the rule is about the relation rather than
//! about any one of them: the connector taken off the service
//! (`UpdateService$gatewayConnectors`: "The updated set of gateway connectors that connect the
//! service to a gateway ingress path"), the connector moved to another service port, the
//! connector narrowed to ingress paths this gateway is not on
//! (`GatewayConnectorFilters$accessTypes`), the gateway disassociated from the cluster
//! (`DisassociateGatewayFromCluster`, which removes the gateway routes of the cluster), and the
//! service itself deleted. Every row asserts BOTH ends of the rule: the ARNs whose relation has
//! gone are refused, and every other route of the account is still read by its own ARN.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door a
//! client uses, so a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, awsvpc_network_configuration, create_cluster, list, ok, poll_until, refusal, service,
    string,
};
use crate::express_gateway_services::infrastructure_role;

/// The cluster, gateway and revision family this suite builds.
const CLUSTER: &str = "route-relation-main";
const GATEWAY: &str = "route-relation-gateway";
const FAMILY: &str = "route-relation-family";

/// The services behind the gateway and the service port each one's connector routes ingress
/// traffic to (`GatewayConnector$portName`), named by a `portMappings` entry of the revision they
/// deploy. Two of them, so every row has a route that must SURVIVE what took the other away.
const SERVICES: [(&str, &str); 2] = [("relation-web", "http"), ("relation-api", "grpc")];

/// `GatewayRouteStatus` of a route that is there and carrying traffic.
const ACTIVE: &str = "ACTIVE";

/// The refusal class and sentence this read publishes for a well-formed route ARN that names no
/// route of the account.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const ROUTE_NOT_FOUND: &str = "Gateway route not found.";

/// The two `AccessType` values a gateway's ingress path carries: the value is derived from the
/// gateway's scheme, so this suite's `internet-facing` gateway is `PUBLIC` and a connector that
/// applies to `PRIVATE` paths only applies to none of its paths.
const PRIVATE: &str = "PRIVATE";

/// The state every row reads: the gateway in front of the cluster, and the two services whose
/// connectors hold the routes carried over it.
struct Environment {
    router: MultiServiceRouter,
    cluster: String,
    gateway: String,
    /// The ARN of each service of [`SERVICES`], in that order.
    services: Vec<String>,
}

impl Environment {
    /// The ARN of the service `SERVICES` names `name`.
    fn service_arn(&self, name: &str, case: &str) -> String {
        let index = SERVICES
            .iter()
            .position(|(service, _)| *service == name)
            .unwrap_or_else(|| panic!("case {case:?}: {name} is not a service of this suite"));
        self.services[index].clone()
    }
}

/// A cluster, a gateway associated with it, the revision the services deploy, and one service per
/// row of [`SERVICES`] — each declaring the gateway connector that puts the gateway into use.
///
/// `desiredCount` is zero, so nothing needs capacity to be placed on: a route is derived from the
/// service's CONFIGURATION rather than from its tasks.
async fn environment(case: &str) -> Environment {
    let router = service();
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
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": gateway, "cluster": cluster }),
        case,
    )
    .await;

    let mut container = crate::task_lifecycle::container("web", "public.ecr.aws/nginx/nginx:latest");
    container["portMappings"] = json!([
        { "name": "http", "containerPort": 80, "protocol": "tcp" },
        { "name": "grpc", "containerPort": 50051, "protocol": "tcp" },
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

    let mut services = Vec::new();
    for (name, port_name) in SERVICES {
        let created = ok(
            &router,
            "CreateService",
            json!({
                "cluster": cluster,
                "serviceName": name,
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "networkConfiguration": awsvpc_network_configuration(),
                "gatewayConnectors": [{ "portName": port_name }],
            }),
            case,
        )
        .await;
        services.push(string(&created["service"], "serviceArn", case));
    }

    Environment {
        router,
        cluster,
        gateway,
        services,
    }
}

/// Every route of the account, once each reports `ACTIVE` — the gateway creates a route's
/// infrastructure, so a route begins `CREATE_IN_PROGRESS` and reaches `ACTIVE` on the CLOCK, a
/// condition a case waits for rather than a span ([`poll_until`]).
async fn settled_routes(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let body = poll_until(
        case,
        "every gateway route to report ACTIVE",
        || ok(router, "ListGatewayRoutes", json!({}), case),
        |answered| {
            let routes = answered["gatewayRoutes"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            routes.len() == SERVICES.len()
                && routes
                    .iter()
                    .all(|route| route["status"].as_str() == Some(ACTIVE))
        },
    )
    .await;
    list(&body, "gatewayRoutes", case)
}

/// What `DescribeGatewayRoute` answers for `route_arn`: the HTTP status and the body, since which
/// of the two a row earns is what every row here is about.
async fn describe_route(router: &MultiServiceRouter, route_arn: &str) -> (u16, Value) {
    answered(
        router,
        "DescribeGatewayRoute",
        json!({ "gatewayRouteArn": route_arn }),
    )
    .await
}

/// Assert that `route_arn` is read back as the route the listing reported, naming the same
/// relation — the read and the listing report one stored record, so they cannot disagree.
async fn assert_read_back(router: &MultiServiceRouter, reported: &Value, case: &str) {
    let route_arn = string(reported, "gatewayRouteArn", case);
    let (status, body) = describe_route(router, &route_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the held route {route_arn} to be read by its ARN, got {status} \
         with {body}"
    );
    let read = &body["gatewayRoute"];
    for member in [
        "gatewayRouteArn",
        "serviceArn",
        "serviceContainerPortName",
        "status",
    ] {
        assert_eq!(
            read[member],
            reported[member],
            "case {case:?}: expected the read of {route_arn} to report the same {member} as the \
             listing, got {body}"
        );
    }
    assert_eq!(
        string(read, "status", case),
        ACTIVE,
        "case {case:?}: expected the held route {route_arn} to be {ACTIVE}, got {body}"
    );
}

/// Assert that `route_arn` names no route of the account any more: the read is refused with the
/// class and sentence this surface words that absence with, looked for until the clock has
/// materialised the removal the ended relation owes ([`poll_until`]).
async fn assert_gone(router: &MultiServiceRouter, route_arn: &str, case: &str) {
    poll_until(
        case,
        &format!("the read of {route_arn} to report the route gone"),
        || async {
            let (status, body) = describe_route(router, route_arn).await;
            json!({ "status": status, "body": body })
        },
        |answered| answered["status"] == json!(400),
    )
    .await;
    let (code, message) = refusal(
        router,
        "DescribeGatewayRoute",
        json!({ "gatewayRouteArn": route_arn }),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (RESOURCE_NOT_FOUND, ROUTE_NOT_FOUND),
        "case {case:?}: expected the ARN {route_arn:?} of an ended relation to name no route of \
         this account"
    );
}

/// How a row ends a relation: the call it makes, and the services whose routes that call takes
/// away.
type Ending = (
    &'static str,
    fn(&Environment) -> (&'static str, Value),
    &'static [&'static str],
);

/// The ways the relation a route IS comes to an end, each stated as the call a client makes.
/// The rows are the documented ways a connector or an association stops holding: the sources are
/// `UpdateService$gatewayConnectors`, `GatewayConnectorFilters$accessTypes`,
/// `DisassociateGatewayFromCluster` and `DeleteService`.
const ENDINGS: [Ending; 5] = [
    (
        "the connector taken off the service",
        |env| {
            (
                "UpdateService",
                json!({
                    "cluster": env.cluster,
                    "service": SERVICES[1].0,
                    "gatewayConnectors": [],
                }),
            )
        },
        &[SERVICES[1].0],
    ),
    (
        "the connector moved to another service port",
        |env| {
            (
                "UpdateService",
                json!({
                    "cluster": env.cluster,
                    "service": SERVICES[1].0,
                    "gatewayConnectors": [{ "portName": SERVICES[0].1 }],
                }),
            )
        },
        &[SERVICES[1].0],
    ),
    (
        "the connector narrowed to ingress paths this gateway is not on",
        |env| {
            (
                "UpdateService",
                json!({
                    "cluster": env.cluster,
                    "service": SERVICES[1].0,
                    "gatewayConnectors": [{
                        "portName": SERVICES[1].1,
                        "filters": { "accessTypes": [PRIVATE] },
                    }],
                }),
            )
        },
        &[SERVICES[1].0],
    ),
    (
        "the gateway disassociated from the cluster",
        |env| {
            (
                "DisassociateGatewayFromCluster",
                json!({ "gateway": env.gateway, "cluster": env.cluster }),
            )
        },
        &[SERVICES[0].0, SERVICES[1].0],
    ),
    (
        "the service deleted",
        |env| {
            (
                "DeleteService",
                json!({ "cluster": env.cluster, "service": SERVICES[1].0, "force": true }),
            )
        },
        &[SERVICES[1].0],
    ),
];

#[tokio::test]
async fn a_route_is_read_by_its_arn_while_the_relation_it_is_holds() {
    let case = "the read of a held gateway route";
    let env = environment(case).await;
    let routes = settled_routes(&env.router, case).await;

    for reported in &routes {
        assert_read_back(&env.router, reported, case).await;
    }

    // Each service's route is read back as the route of THAT service, on the port its connector
    // names: the relation the read reports is the one the state holds, not whichever route the
    // store happens to hold first.
    for (name, port_name) in SERVICES {
        let service_arn = env.service_arn(name, case);
        let reported = routes
            .iter()
            .find(|route| route["serviceArn"] == json!(service_arn))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a route of {service_arn}, got {routes:?}")
            });
        let route_arn = string(reported, "gatewayRouteArn", case);
        let (_, body) = describe_route(&env.router, &route_arn).await;
        assert_eq!(
            body["gatewayRoute"]["serviceContainerPortName"],
            json!(port_name),
            "case {case:?}: expected the route of {service_arn} to target {port_name}, got {body}"
        );
    }
}

#[tokio::test]
async fn a_route_read_is_refused_once_the_relation_it_is_has_ended() {
    for (ending, call, gone_services) in ENDINGS {
        let case = ending;
        let env = environment(case).await;
        let routes = settled_routes(&env.router, case).await;

        // Which of the routes the account holds the row's call takes away, and which it leaves:
        // both are read by ARN after the call, so a row proves the read follows the relation
        // rather than merely failing for everything or for nothing.
        let gone: Vec<String> = gone_services
            .iter()
            .map(|name| env.service_arn(name, case))
            .collect();
        let (going, staying): (Vec<Value>, Vec<Value>) = routes
            .iter()
            .cloned()
            .partition(|route| gone.iter().any(|service| route["serviceArn"] == json!(service)));
        assert_eq!(
            going.len(),
            gone.len(),
            "case {case:?}: expected one route per service the call detaches, got {routes:?}"
        );

        let (operation, body) = call(&env);
        ok(&env.router, operation, body, case).await;

        for route in &going {
            let route_arn = string(route, "gatewayRouteArn", case);
            assert_gone(&env.router, &route_arn, case).await;
        }
        for route in &staying {
            assert_read_back(&env.router, route, case).await;
        }
    }
}

#[tokio::test]
async fn a_relation_made_again_is_a_route_of_its_own() {
    let case = "a connector put back on its service";
    let env = environment(case).await;
    let routes = settled_routes(&env.router, case).await;
    let service_arn = env.service_arn(SERVICES[1].0, case);
    let first = routes
        .iter()
        .find(|route| route["serviceArn"] == json!(service_arn))
        .map(|route| string(route, "gatewayRouteArn", case))
        .unwrap_or_else(|| panic!("case {case:?}: expected a route of {service_arn}"));

    // The connector off, which ends the relation, and then back on, which is a NEW relation: the
    // route it holds is a resource of its own, so the ARN the ended one carried still names no
    // route while the new one is read by an ARN of its own.
    for connectors in [json!([]), json!([{ "portName": SERVICES[1].1 }])] {
        ok(
            &env.router,
            "UpdateService",
            json!({
                "cluster": env.cluster,
                "service": SERVICES[1].0,
                "gatewayConnectors": connectors,
            }),
            case,
        )
        .await;
    }

    assert_gone(&env.router, &first, case).await;
    let remade = settled_routes(&env.router, case).await;
    let second = remade
        .iter()
        .find(|route| route["serviceArn"] == json!(service_arn))
        .map(|route| string(route, "gatewayRouteArn", case))
        .unwrap_or_else(|| panic!("case {case:?}: expected the re-declared connector's route"));
    assert_ne!(
        second, first,
        "case {case:?}: expected the re-made relation to be a route of its own, got {second}"
    );
    let (status, body) = describe_route(&env.router, &second).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the re-made route {second} to be read by its ARN, got {status} \
         with {body}"
    );
    assert_eq!(
        body["gatewayRoute"]["serviceArn"],
        json!(service_arn),
        "case {case:?}: expected the re-made route to name {service_arn}, got {body}"
    );
}
