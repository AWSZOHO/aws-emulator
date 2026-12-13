// SPDX-License-Identifier: CC0-1.0

//! The `portName` a gateway connector routes ingress traffic to, driven end to end over the
//! shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: `GatewayConnector$portName` is "the name of the service port that the
//! gateway routes ingress traffic to", and a port of a service is named in exactly one place —
//! `PortMapping$name` of the task-definition revision the service deploys, "the name that you
//! use in the serviceConnectConfiguration and the vpcLatticeConfigurations of a service" — so
//! a connector naming something no `portMappings` entry of that revision carries addresses no
//! port at all and is refused `InvalidParameterException`, with the fixed text and the value
//! the request sent. The rule is the MEMBER's, so it holds wherever the member is submitted:
//! the create of a service and its update alike, and an update that moves the service onto
//! another revision is judged against the revision it leaves the service on.
//!
//! The rows span what the rule generalises over: a name no mapping carries, a name carried by
//! another revision but not this one, a name differing from a declared one by case, the empty
//! name, and — as the control — every name the revision does declare, across two containers
//! and a mapping that publishes a port RANGE rather than a single port (a mapping is addressed
//! by its name either way). A list of TWO connectors is refused for the length bound the model
//! declares, in the sentence Amazon ECS states that rule in, before any name in it is read.
//!
//! The docs the rows are read off:
//!
//! * `GatewayConnector`: "A gateway connector that attaches an Amazon ECS service to a gateway
//!   ingress path. The connector specifies the service port that receives gateway-managed
//!   ingress traffic."
//! * `GatewayConnector$portName`: "The name of the service port that the gateway routes
//!   ingress traffic to."
//! * `PortMapping$name`: "The name that's used for the port mapping. This parameter is the name
//!   that you use in the serviceConnectConfiguration and the vpcLatticeConfigurations of a
//!   service."
//! * `UpdateService$gatewayConnectors`: "The updated set of gateway connectors that connect the
//!   service to a gateway ingress path."
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the
//! state struct and a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cluster_with_capacity, list, ok, refusal, service, string};
use crate::express_gateway_services::infrastructure_role;

/// The cluster every service below runs in.
const CLUSTER: &str = "connectors";

/// The gateway the cluster is associated with, so a connector the emulator ACCEPTED is read
/// back through the ingress route it brings into being — `Service` carries no connector member
/// (`smithy_query(query="shape",shape="Service")`), and a route reports the
/// `serviceContainerPortName` it carries traffic to.
const GATEWAY: &str = "edge";

/// The modelled error a connector naming no declared port earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence that refusal carries for `port_name`: fixed text around the value the
/// request sent, which is the only thing about it a caller can correct.
fn not_found(port_name: &str) -> String {
    format!("portName '{port_name}' not found in task definition portMappings")
}

/// The whole sentence a `gatewayConnectors` list longer than the one connector a service may
/// hold earns: the rule stated in Amazon ECS's own words — `GatewayConnectorList` is "a list of
/// gateway connectors. A service can have at most one gateway connector" — rather than the
/// framework's generic length clause.
const ONLY_ONE_CONNECTOR: &str = "Only one gatewayConnector is supported";

/// The names the revision under test declares, across two containers: a single-port mapping,
/// a second one on the same container, and one that publishes a port RANGE.
const DECLARED: [&str; 3] = ["http", "grpc", "metrics"];

/// Register one revision whose containers declare [`DECLARED`], and answer its ARN.
async fn register_revision(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "containerDefinitions": [
                {
                    "name": "web",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "memory": 128,
                    "portMappings": [
                        { "name": DECLARED[0], "containerPort": 80, "protocol": "tcp" },
                        { "name": DECLARED[1], "containerPort": 50051, "protocol": "tcp" },
                    ],
                },
                {
                    "name": "sidecar",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "memory": 128,
                    "portMappings": [
                        {
                            "name": DECLARED[2],
                            "containerPortRange": "9000-9005",
                            "protocol": "tcp",
                        },
                    ],
                },
            ],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// Register a revision of `family` that declares ONE mapping, named `port_name` — the revision
/// a row moves a service onto, so a name can be one another revision declares and this one
/// does not.
async fn register_revision_naming(
    router: &MultiServiceRouter,
    family: &str,
    port_name: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "containerDefinitions": [{
                "name": "web",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
                "portMappings": [
                    { "name": port_name, "containerPort": 8080, "protocol": "tcp" },
                ],
            }],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// One gateway connector, naming the port it routes ingress traffic to.
fn connector(port_name: &str) -> Value {
    json!([{ "portName": port_name }])
}

/// The `serviceContainerPortName` of every ingress route the service `name` holds: what the
/// connector it stores carries traffic to, read back out of the emulator's own state.
async fn routed_ports(router: &MultiServiceRouter, name: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "ListGatewayRoutes",
        json!({ "cluster": CLUSTER, "service": name }),
        case,
    )
    .await;
    let mut ports: Vec<String> = list(&body, "gatewayRoutes", case)
        .iter()
        .map(|route| string(route, "serviceContainerPortName", case))
        .collect();
    ports.sort();
    ports
}

/// Create the service `name` on `definition`, with the connectors `connectors` when the row
/// declares any. `desiredCount` is zero, so no row needs capacity to place a task on.
fn create_request(name: &str, definition: &str, connectors: Option<Value>) -> Value {
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": name,
        "taskDefinition": definition,
        "desiredCount": 0,
        "launchType": "EC2",
    });
    if let Some(connectors) = connectors {
        request["gatewayConnectors"] = connectors;
    }
    request
}

#[tokio::test]
async fn a_connector_naming_no_declared_port_is_refused_by_the_create_and_the_update() {
    let case = "connector port names";
    let router = service();
    cluster_with_capacity(&router, CLUSTER, case).await;
    // The cluster is put behind a gateway, so a connector the emulator accepts holds an
    // ingress route that reports the port it carries traffic to.
    ok(
        &router,
        "CreateGateway",
        json!({
            "name": GATEWAY,
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": {} },
        }),
        case,
    )
    .await;
    ok(
        &router,
        "AssociateGatewayWithCluster",
        json!({ "gateway": GATEWAY, "cluster": CLUSTER }),
        case,
    )
    .await;
    let definition = register_revision(&router, "connector-ports", case).await;

    // The names no mapping of that revision carries. The rows differ along HOW the name
    // misses: a name nothing declares, one that differs from a declared name by case, one
    // declared by ANOTHER revision only, a name that is a leading fragment of a declared one,
    // and the empty name.
    let elsewhere = "ingress";
    register_revision_naming(&router, "connector-elsewhere", elsewhere, case).await;
    let missing = [
        ("a name nothing declares", "web"),
        ("a declared name in upper case", "HTTP"),
        ("a name only another revision declares", elsewhere),
        ("a leading fragment of a declared name", "htt"),
        ("the empty name", ""),
    ];

    // The CREATE refuses each of them, and stores no service: the member is the same member
    // and the revision is the same revision, so the rule cannot hold at one door only.
    for (index, (row, port_name)) in missing.iter().enumerate() {
        let name = format!("created-{index}");
        let (code, message) = refusal(
            &router,
            "CreateService",
            create_request(&name, &definition, Some(connector(port_name))),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, not_found(port_name).as_str()),
            "case {row:?}: expected the create to refuse the connector, got {code} with \
             {message:?}"
        );
        let listed = ok(
            &router,
            "ListServices",
            json!({ "cluster": CLUSTER }),
            row,
        )
        .await;
        assert!(
            !list(&listed, "serviceArns", row)
                .iter()
                .any(|arn| arn.as_str().is_some_and(|arn| arn.ends_with(&name))),
            "case {row:?}: expected the refused create to store no service, got {listed}"
        );
    }

    // A service created with the name the revision DOES declare: the control that shows the
    // refusals above are about the name and not about the member.
    ok(
        &router,
        "CreateService",
        create_request("held", &definition, Some(connector(DECLARED[0]))),
        case,
    )
    .await;
    assert_eq!(
        routed_ports(&router, "held", case).await,
        vec![DECLARED[0].to_string()],
        "case {case:?}: expected the accepted connector to hold an ingress route to the port \
         it names"
    );

    // A service may hold at most ONE connector, which the model states as the list's length
    // bound and Amazon ECS states as its own sentence: a list of two is refused for its
    // LENGTH, before any name in it is resolved, so a request whose entries are both
    // well-named earns that sentence and not a name refusal.
    for (row, request) in [
        (
            "two connectors at the create",
            create_request(
                "two",
                &definition,
                Some(json!([
                    { "portName": DECLARED[0] },
                    { "portName": DECLARED[1] },
                ])),
            ),
        ),
        (
            "two connectors at the update",
            json!({
                "cluster": CLUSTER,
                "service": "held",
                "gatewayConnectors": [
                    { "portName": DECLARED[0] },
                    { "portName": DECLARED[1] },
                ],
            }),
        ),
    ] {
        let operation = if row.ends_with("create") {
            "CreateService"
        } else {
            "UpdateService"
        };
        let (code, message) = refusal(&router, operation, request, row).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, ONLY_ONE_CONNECTOR),
            "case {row:?}: expected the one-connector rule in Amazon ECS's own words, got \
             {code} with {message:?}"
        );
    }

    // The UPDATE refuses each missing name too, and leaves the connector the service holds.
    for (row, port_name) in &missing {
        let (code, message) = refusal(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": "held",
                "gatewayConnectors": connector(port_name),
            }),
            row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, not_found(port_name).as_str()),
            "case {row:?}: expected the update to refuse the connector, got {code} with \
             {message:?}"
        );
    }
    let row = "after the refused updates";
    assert_eq!(
        routed_ports(&router, "held", row).await,
        vec![DECLARED[0].to_string()],
        "case {row:?}: expected the refused updates to leave the connector the service held"
    );

    // Every name the revision declares is accepted by the update, whichever container declares
    // it and whether the mapping publishes a single port or a port RANGE: a mapping is
    // addressed by its NAME.
    for port_name in DECLARED {
        let row = format!("the declared name {port_name:?}");
        ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": "held",
                "gatewayConnectors": connector(port_name),
            }),
            &row,
        )
        .await;
        assert_eq!(
            routed_ports(&router, "held", &row).await,
            vec![port_name.to_string()],
            "case {row:?}: expected the accepted connector's route to carry traffic to the \
             port it names"
        );
    }

    // And the revision the connector is judged against is the one the update LEAVES the
    // service on: moving the service onto a revision that declares another name refuses the
    // connector the service was holding, while the connector that revision does declare is
    // accepted in the same call.
    let row = "a revision that declares another name";
    let elsewhere_definition = register_revision_naming(
        &router,
        "connector-moved",
        elsewhere,
        row,
    )
    .await;
    let (code, message) = refusal(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": "held",
            "taskDefinition": elsewhere_definition,
            "gatewayConnectors": connector(DECLARED[1]),
        }),
        row,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, not_found(DECLARED[1]).as_str()),
        "case {row:?}: expected the connector to be judged against the revision the update \
         leaves the service on, got {code} with {message:?}"
    );
    let moved = ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": "held",
            "taskDefinition": elsewhere_definition,
            "gatewayConnectors": connector(elsewhere),
        }),
        row,
    )
    .await;
    assert_eq!(
        string(&moved["service"], "taskDefinition", row),
        elsewhere_definition,
        "case {row:?}: expected the service on the revision the update named, got {moved}"
    );
    assert_eq!(
        routed_ports(&router, "held", row).await,
        vec![elsewhere.to_string()],
        "case {row:?}: expected the name the new revision declares to be accepted and routed"
    );
}
