// SPDX-License-Identifier: CC0-1.0

//! The CELLS of an endpoint service, driven over the wire the service actually speaks:
//! `ec2Query` — an `application/x-www-form-urlencoded` POST answered with XML (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! THE RULE: an endpoint service of a Region is served by CELLS, and the endpoint an Amazon Web
//! Services service creates in the account's VPC on its behalf connects to the cell serving that
//! one resource — named by the service's own name followed by `.c-` and the cell's number, which
//! is the `ServiceName` a recorded `DescribeVpcEndpoints` reports for such an endpoint (the
//! endpoint of a VPC-hosted AWS Transfer Family server is one). A cell is not a service of its
//! own: it IS that service, in one of the partitions serving it. So a name of that form resolves
//! to the service it names a cell of — the same resolution on the create of an endpoint to it and
//! on `DescribeVpcEndpointServices`' `ServiceNames`, which is what keeps the ONE catalogue one:
//! a cell of a service no Region offers names nothing, and so does a `.c-` tail that is no cell
//! number.
//!
//! The rows span what the rule generalises over: which published service the cell belongs to,
//! the cell number (the lowest, a long one), the endpoint type the service is reachable
//! through, and — for the refusals — each way such a name can name nothing (the service, the
//! cell number, the endpoint type).

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, indexed};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// One `action` call, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The VPC and the one subnet every endpoint below is created in.
async fn network(router: &MultiServiceRouter, block: &str) -> (String, String) {
    let body = ok(
        "the network",
        router,
        "CreateVpc",
        &[param("CidrBlock", &format!("{block}.0.0/16"))],
    )
    .await;
    let vpc_id = member("the network", &body, "vpcId");
    let body = ok(
        "the network",
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("{block}.1.0/24")),
            param("AvailabilityZone", "us-east-1a"),
        ],
    )
    .await;
    let subnet_id = member("the network", &body, "subnetId");
    (vpc_id, subnet_id)
}

/// One row: the cell an endpoint is created to, the service it serves, and the endpoint type
/// that service is reachable through.
struct Cell {
    case: &'static str,
    /// The `ServiceName` the create carries.
    service_name: &'static str,
    /// The service that cell serves, which is the name the catalogue reports.
    service: &'static str,
    endpoint_type: &'static str,
    /// Whether the endpoint takes an interface in the network's subnet.
    in_subnet: bool,
}

/// The services named here are the ones the Region's own catalogue publishes
/// (`AWS_ENDPOINT_SERVICES` in `src/state/prefix_lists_and_dedicated_hosts.rs`): the Transfer
/// Family server plane, a dotted label, and a service reachable through a gateway endpoint.
const CELLS: [Cell; 4] = [
    Cell {
        case: "the Transfer Family server plane, cell 1234",
        service_name: "com.amazonaws.us-east-1.transfer.server.c-1234",
        service: "com.amazonaws.us-east-1.transfer.server",
        endpoint_type: "Interface",
        in_subnet: true,
    },
    Cell {
        case: "the same plane, the lowest cell number",
        service_name: "com.amazonaws.us-east-1.transfer.server.c-0",
        service: "com.amazonaws.us-east-1.transfer.server",
        endpoint_type: "Interface",
        in_subnet: false,
    },
    Cell {
        case: "a dotted service label, a long cell number",
        service_name: "com.amazonaws.us-east-1.ecr.dkr.c-00000000000000001",
        service: "com.amazonaws.us-east-1.ecr.dkr",
        endpoint_type: "Interface",
        in_subnet: false,
    },
    Cell {
        case: "a cell of a service reached through a gateway endpoint",
        service_name: "com.amazonaws.us-east-1.s3.c-7",
        service: "com.amazonaws.us-east-1.s3",
        endpoint_type: "Gateway",
        in_subnet: false,
    },
];

/// An endpoint is created to a CELL of a published service exactly as to the service itself,
/// reports the cell it was created to, and `DescribeVpcEndpointServices` answers the cell's name
/// with the service that cell serves.
#[tokio::test]
async fn an_endpoint_is_created_to_a_cell_of_a_published_service() {
    let router = super::ec2_query::emulator().0;
    let (vpc_id, subnet_id) = network(&router, "10.92").await;

    for row in &CELLS {
        let case = row.case;
        let mut params = vec![
            param("VpcId", &vpc_id),
            param("ServiceName", row.service_name),
            param("VpcEndpointType", row.endpoint_type),
            // These rows are about the service NAME, so they ask for no private hosted zone: a
            // VPC you create has DNS hostnames off, which is what associating one needs.
            param("PrivateDnsEnabled", "false"),
        ];
        if row.in_subnet {
            params.push(param("SubnetId.1", &subnet_id));
        }

        let body = ok(case, &router, "CreateVpcEndpoint", &params).await;
        let endpoint_id = member(case, &body, "vpcEndpointId");
        assert_eq!(
            member(case, &body, "serviceName"),
            row.service_name,
            "case {case:?}: the endpoint names the cell it was created to, got {body}"
        );

        // The create ANSWERS the stored record, so the describe reports the same endpoint.
        let described = ok(
            case,
            &router,
            "DescribeVpcEndpoints",
            &[param("VpcEndpointId.1", &endpoint_id)],
        )
        .await;
        assert_eq!(
            element(&described, "serviceName").as_deref(),
            Some(row.service_name),
            "case {case:?}: the stored endpoint is the one that was created, got {described}"
        );

        // The ONE catalogue: the cell's name names the service that cell serves, which is the
        // name the catalogue reports it under.
        let catalogue = ok(
            case,
            &router,
            "DescribeVpcEndpointServices",
            &indexed("ServiceName", &[row.service_name]),
        )
        .await;
        let catalogued_names = elements(&catalogue, "serviceName");
        assert!(
            !catalogued_names.is_empty() && catalogued_names.iter().all(|name| name == row.service),
            "case {case:?}: the catalogue answers the cell with {:?}, got {catalogue}",
            row.service
        );
    }
}

/// A name of the cell form that names no service of the Region is refused with
/// `InvalidServiceName` — by the create and by the catalogue alike — and so is a `.c-` tail that
/// is no cell number.
#[tokio::test]
async fn a_cell_of_no_service_names_nothing() {
    let router = super::ec2_query::emulator().0;
    let (vpc_id, _subnet_id) = network(&router, "10.93").await;

    // Rows: a cell of a service no Region publishes, and three `.c-` tails that are no cell
    // number — so the name is read as a service label of its own, which nothing publishes.
    for value in [
        "com.amazonaws.us-east-1.nosuchservice.c-1",
        "com.amazonaws.us-east-1.transfer.server.c-",
        "com.amazonaws.us-east-1.transfer.server.c-12ab",
        "com.amazonaws.us-east-1.transfer.server.c1234",
    ] {
        let (status, body) = call(
            &router,
            "CreateVpcEndpoint",
            &[
                param("VpcId", &vpc_id),
                param("ServiceName", value),
                param("VpcEndpointType", "Interface"),
                param("PrivateDnsEnabled", "false"),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {value:?}: expected HTTP 400 from CreateVpcEndpoint, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidServiceName",
            "case {value:?}: expected InvalidServiceName from the create, got {body}"
        );

        let (status, catalogue) = call(
            &router,
            "DescribeVpcEndpointServices",
            &indexed("ServiceName", &[value]),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {value:?}: expected HTTP 400 from the catalogue, got {status} with {catalogue}"
        );
        assert_eq!(
            error_code(&catalogue),
            "InvalidServiceName",
            "case {value:?}: expected InvalidServiceName from the catalogue, got {catalogue}"
        );
        assert!(
            catalogue.contains(value),
            "case {value:?}: the refusal names the value at fault, got {catalogue}"
        );
    }
}

/// A cell is reachable through the endpoint TYPES its own service is reachable through: an
/// endpoint of any other type to a cell is refused exactly as one to the service itself is.
#[tokio::test]
async fn a_cell_is_reachable_through_its_services_endpoint_types() {
    let router = super::ec2_query::emulator().0;
    let (vpc_id, _subnet_id) = network(&router, "10.94").await;

    // (case, the cell, the type its service is NOT reachable through)
    for (case, service_name, endpoint_type) in [
        (
            "a gateway endpoint to a cell of an interface-only service",
            "com.amazonaws.us-east-1.transfer.server.c-1234",
            "Gateway",
        ),
        (
            "an interface endpoint to a cell of a gateway-only service",
            "com.amazonaws.us-east-1.dynamodb.c-9",
            "Interface",
        ),
    ] {
        let (status, body) = call(
            &router,
            "CreateVpcEndpoint",
            &[
                param("VpcId", &vpc_id),
                param("ServiceName", service_name),
                param("VpcEndpointType", endpoint_type),
                param("PrivateDnsEnabled", "false"),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameter",
            "case {case:?}: expected InvalidParameter, got {body}"
        );
        assert!(
            body.contains(endpoint_type),
            "case {case:?}: the refusal names the type that was asked for, got {body}"
        );
    }
}
