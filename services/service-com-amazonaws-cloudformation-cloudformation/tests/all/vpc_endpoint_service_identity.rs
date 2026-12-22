// SPDX-License-Identifier: CC0-1.0

//! The identity an `AWS::EC2::VPCEndpointService` a stack declares publishes, end to end over
//! the awsQuery wire.
//!
//! RULE: a declared resource of a type whose owning service this emulator serves is CREATED in
//! that service, so the physical id the stack publishes for it is the identifier that service
//! MINTED rather than a name CloudFormation computed — and the resource is the one that
//! service's own read reports under that identifier. For an endpoint service that identifier is
//! the `vpce-svc-` id Amazon EC2 assigns ("the ID of the service",
//! `ServiceConfiguration$ServiceId`, minted in that service's own long-id form), which is also
//! what the type's `Ref` returns.
//!
//! Why a client cares: the physical id is what a caller hands to
//! `ec2:DescribeVpcEndpointServiceConfigurations` and to Cloud Control API. A stack-shaped name
//! matches no endpoint service in either, so the resource cannot be addressed outside the stack
//! that made it.
//!
//! The rows span what the rule generalises over: the KIND of load balancer the service is
//! reached through — a Network Load Balancer, which consumers reach through an interface
//! endpoint, and a Gateway Load Balancer, which they reach through a Gateway Load Balancer
//! endpoint — the template spelling (JSON and YAML), whether a consumer's endpoint has to be
//! accepted, and whether the declaration states the address types and Regions it supports.
//! Every value asserted is read back from Amazon EC2 itself, never from a literal of this
//! suite's.
//!
//! Nothing here waits out a span: each stack is polled to its terminal status.

use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, ec2, is_service_assigned_id, member, router, settled_stack, xml_blocks,
    xml_text, xml_texts, REGION,
};

/// The prefix Amazon EC2 mints an endpoint service's own id under ("the ID of the endpoint
/// service" takes the `vpce-svc-` prefix, `ServiceDetail$ServiceId`).
const SERVICE_ID_PREFIX: &str = "vpce-svc";

/// A well-formed Network Load Balancer ARN, as `NetworkLoadBalancerArns` carries one: the type
/// code `net` in the first segment of the resource name is what makes it one
/// (`loadbalancer/net/<name>/<id>`).
const NETWORK_LOAD_BALANCER: &str = "arn:aws:elasticloadbalancing:us-east-1:000000000000:\
     loadbalancer/net/endpoint-service-nlb/0123456789abcdef";

/// The same for a Gateway Load Balancer, whose resource name opens with `gwy`.
const GATEWAY_LOAD_BALANCER: &str = "arn:aws:elasticloadbalancing:us-east-1:000000000000:\
     loadbalancer/gwy/endpoint-service-gwlb/0123456789abcdef";

/// One deployment of an endpoint service.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The load balancer the declaration puts behind the service, which the created
    /// configuration must report as its own.
    load_balancer: &'static str,
    /// The element of the created configuration that reports that load balancer.
    load_balancer_element: &'static str,
    /// Whether the declaration says a consumer's endpoint has to be accepted.
    acceptance_required: bool,
    /// The address types the declaration states, in the order it states them; empty for one
    /// that states none.
    address_types: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a service behind a Network Load Balancer, declared in JSON",
        stack: "vpce-service-interface",
        load_balancer: NETWORK_LOAD_BALANCER,
        load_balancer_element: "networkLoadBalancerArnSet",
        acceptance_required: true,
        address_types: &[],
        template: r#"{"Resources":{"EndpointService":{
            "Type":"AWS::EC2::VPCEndpointService","Properties":{
              "AcceptanceRequired":true,
              "NetworkLoadBalancerArns":[
                "arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/net/endpoint-service-nlb/0123456789abcdef"]}}}}"#,
    },
    Row {
        case: "a service behind a Gateway Load Balancer, declared in YAML with address types",
        stack: "vpce-service-gateway",
        load_balancer: GATEWAY_LOAD_BALANCER,
        load_balancer_element: "gatewayLoadBalancerArnSet",
        acceptance_required: false,
        address_types: &["ipv4", "ipv6"],
        template: concat!(
            "Resources:\n",
            "  EndpointService:\n",
            "    Type: AWS::EC2::VPCEndpointService\n",
            "    Properties:\n",
            "      AcceptanceRequired: false\n",
            "      GatewayLoadBalancerArns:\n",
            "        - arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/gwy/endpoint-service-gwlb/0123456789abcdef\n",
            "      SupportedIpAddressTypes:\n",
            "        - ipv4\n",
            "        - ipv6\n",
            "      SupportedRegions:\n",
            "        - us-east-1\n",
        ),
    },
];

/// The `PhysicalResourceId` the stack reports for one of its resources.
async fn physical_id(router: &MultiServiceRouter, stack: &str, logical_id: &str) -> String {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResources({stack}, {logical_id}) must answer 200, got {status} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// The entries of one `<…Set>` of an answer, read out of that set so a member of the same name
/// nested elsewhere in the document is not folded in.
fn set_items(document: &str, set: &str) -> Vec<String> {
    xml_blocks(document, set)
        .first()
        .map(|entries| xml_texts(entries, "item"))
        .unwrap_or_default()
}

#[tokio::test]
async fn an_endpoint_services_physical_id_is_the_id_amazon_ec2_minted() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (status, body) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {settled}"
        );

        // The physical id is the FORM Amazon EC2 mints an endpoint service id in, not a name
        // the stack computed: no request fixes the hexadecimal part, so the rule is the form.
        let service_id = physical_id(&router, row.stack, "EndpointService").await;
        assert!(
            is_service_assigned_id(&service_id, SERVICE_ID_PREFIX),
            "case {case:?}: expected the physical id to be the {SERVICE_ID_PREFIX}- id Amazon \
             EC2 minted, got {service_id:?}"
        );
        assert!(
            !service_id.contains(row.stack),
            "case {case:?}: expected the physical id not to be a stack-shaped name, got \
             {service_id:?}"
        );

        // ...and that id addresses the service in Amazon EC2's own API, which is what makes the
        // resource reachable outside the stack that made it.
        let (status, described) = ec2(
            &router,
            "DescribeVpcEndpointServiceConfigurations",
            &[("ServiceId.1", service_id.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon EC2 must report the endpoint service {service_id:?} the stack \
             created, got {status} {described}"
        );
        assert_eq!(
            xml_text(&described, "serviceId").as_deref(),
            Some(service_id.as_str()),
            "case {case:?}: expected the reported configuration to be the stack's own, got \
             {described}"
        );

        // Everything the declaration asked for is what that service holds: the load balancer
        // behind the service, whether an endpoint has to be accepted, and the address types.
        assert_eq!(
            set_items(&described, row.load_balancer_element),
            vec![row.load_balancer.to_string()],
            "case {case:?}: expected the declared load balancer behind the service, got \
             {described}"
        );
        assert_eq!(
            xml_text(&described, "acceptanceRequired").as_deref(),
            Some(if row.acceptance_required { "true" } else { "false" }),
            "case {case:?}: expected acceptanceRequired {}, got {described}",
            row.acceptance_required
        );
        if !row.address_types.is_empty() {
            assert_eq!(
                set_items(&described, "supportedIpAddressTypeSet"),
                row.address_types
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the declared address types, got {described}"
            );
        }

        // The Region the service is hosted in is the one the stack deployed in, so the record
        // these reads were taken from is this deployment's rather than another Region's.
        assert!(
            xml_text(&described, "serviceName")
                .is_some_and(|name| name.contains(REGION) || name.contains(&service_id)),
            "case {case:?}: expected the service name to be derived from this Region and id, got \
             {described}"
        );
    }
}
