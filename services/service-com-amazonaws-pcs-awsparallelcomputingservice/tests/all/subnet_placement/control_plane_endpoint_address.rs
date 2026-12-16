// SPDX-License-Identifier: CC0-1.0

//! The address a cluster publishes its scheduler endpoints on, over the subnet its
//! control-plane interface was placed in.
//!
//! RULE under test: `Endpoint$privateIpAddress` is `@required` and documented "For clusters
//! that use IPv4, this is the endpoint's private IP address. Example: `10.1.2.3`" — the
//! address of the Elastic Network Interface PCS creates in the subnet the request named ("the
//! list of subnet IDs where PCS creates an Elastic Network Interface (ENI) to enable
//! communication between managed controllers and PCS resources",
//! `NetworkingRequest$subnetIds`). So the address lies INSIDE the IPv4 range the owner of that
//! subnet reports for it, and it is one the subnet can ASSIGN: never one of the five "AWS
//! reserves ... in each subnet CIDR block" — the first four addresses and the last (Amazon VPC
//! User Guide, "Subnet CIDR blocks"). Every daemon of one cluster answers on that one
//! interface, so they share the address; two clusters placed in one subnet report two
//! addresses; and a read never moves one.
//!
//! The rows span what the rule generalises over: the subnet's prefix length (a /28, a /24 and
//! a /20), where in the VPC's range the subnet sits, and how many clusters share one subnet. A
//! cluster whose create named no subnet at all has no reported range to be addressed out of,
//! so the last test pins what is published then: still an address an interface could hold.
//!
//! This suite lives beside `tests/all/subnet_placement.rs` because the subnet's range is EC2's
//! fact, so it is driven on the harness that mounts Amazon EC2 beside PCS on one engine.

use serde_json::{json, Value};

use crate::cluster_lifecycle::{call, emulator};
use crate::subnet_placement::{create_cluster, create_subnet, create_vpc, emulator_with_ec2};

/// How many addresses at the START of a subnet's block carry no interface, and how many at its
/// end: "AWS reserves five IP addresses in each subnet CIDR block" — the network address, the
/// VPC router, the Amazon DNS address, one reserved for future use, and the broadcast address
/// (Amazon VPC User Guide, "Subnet CIDR blocks").
const RESERVED_LEADING_ADDRESSES: u32 = 4;

/// The VPC the rows below carve their subnets out of, wide enough for every prefix length they
/// name.
const VPC_CIDR: &str = "10.77.0.0/16";

/// The `SLURMCTLD` endpoint of the cluster `identifier` names, read back once the create has
/// settled — which is when a cluster publishes its endpoints at all.
async fn controller_endpoint(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> Value {
    let (status, read) = call(
        router,
        "GetCluster",
        &json!({"clusterIdentifier": identifier}),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: GetCluster got {status} with {read}");
    read["cluster"]["endpoints"]
        .as_array()
        .and_then(|endpoints| endpoints.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: expected a published endpoint, got {read}"))
}

/// The address `endpoint` reports, as the IPv4 address it has to be.
fn reported_address(case: &str, endpoint: &Value) -> std::net::Ipv4Addr {
    endpoint["privateIpAddress"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected an IPv4 privateIpAddress, got {endpoint} ({error})")
        })
}

/// Whether `address` is one `cidr_block` can assign to an interface: inside the block, past the
/// addresses the subnet reserves at its start, and before the one it reserves at its end.
fn assignable_in(cidr_block: &str, address: std::net::Ipv4Addr) -> bool {
    let Ok(block) = cidr_block.parse::<::ipnet::Ipv4Net>() else {
        return false;
    };
    let host = u32::from(address);
    block.contains(&address)
        && host >= u32::from(block.network()) + RESERVED_LEADING_ADDRESSES
        && host < u32::from(block.broadcast())
}

#[tokio::test]
async fn a_published_address_is_one_the_clusters_own_subnet_can_assign() {
    let (router, ec2) = emulator_with_ec2();
    let vpc = create_vpc(&ec2, VPC_CIDR).await;

    // (case, the subnet's block, how many clusters are placed in it)
    let rows: [(&str, &str, usize); 4] = [
        ("a /24 at the start of the VPC's range", "10.77.0.0/24", 1),
        ("a /28, the smallest subnet EC2 takes", "10.77.1.16/28", 1),
        ("a /20 further along the VPC's range", "10.77.16.0/20", 1),
        ("two clusters sharing one /24", "10.77.2.0/24", 2),
    ];

    for (index, (case, block, clusters)) in rows.iter().enumerate() {
        let subnet = create_subnet(&ec2, &vpc, block).await;
        let mut reported: Vec<std::net::Ipv4Addr> = Vec::new();
        for ordinal in 0..*clusters {
            let name = format!("endpoint-address-{index}-{ordinal}");
            let (status, created) = call(
                &router,
                "CreateCluster",
                &create_cluster(&name, "24.11", std::slice::from_ref(&subnet)),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {created}"
            );

            let endpoint = controller_endpoint(&router, case, &name).await;
            let address = reported_address(case, &endpoint);
            assert!(
                assignable_in(block, address),
                "case {case:?}: expected an address {block} can assign, got {address} \
                 ({endpoint})"
            );

            // A read never moves it: the address is derived from the stored record.
            let again = controller_endpoint(&router, case, &name).await;
            assert_eq!(
                again, endpoint,
                "case {case:?}: expected the endpoint stable across reads, got {again}"
            );
            reported.push(address);
        }

        let mut distinct = reported.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            reported.len(),
            "case {case:?}: expected one address per cluster in the subnet, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn every_daemon_of_one_cluster_answers_on_that_clusters_one_interface() {
    let (router, ec2) = emulator_with_ec2();
    let vpc = create_vpc(&ec2, VPC_CIDR).await;
    let block = "10.77.3.0/24";
    let subnet = create_subnet(&ec2, &vpc, block).await;

    // Both optional daemons on, so the cluster publishes all three endpoints.
    let mut body = create_cluster("endpoint-address-daemons", "24.11", std::slice::from_ref(&subnet));
    body["slurmConfiguration"] = json!({
        "accounting": {"mode": "STANDARD"},
        "slurmRest": {"mode": "STANDARD"},
    });
    let (status, created) = call(&router, "CreateCluster", &body).await;
    assert_eq!(status, 200, "case setup: got {status} with {created}");

    let (status, read) = call(
        &router,
        "GetCluster",
        &json!({"clusterIdentifier": "endpoint-address-daemons"}),
    )
    .await;
    assert_eq!(status, 200, "case setup: GetCluster got {status} with {read}");
    let endpoints = read["cluster"]["endpoints"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        endpoints.len(),
        3,
        "case every daemon: expected one endpoint per daemon, got {read}"
    );

    let mut addresses: Vec<std::net::Ipv4Addr> = Vec::new();
    for endpoint in &endpoints {
        let case = endpoint["type"].as_str().unwrap_or_default().to_string();
        let address = reported_address(&case, endpoint);
        assert!(
            assignable_in(block, address),
            "case {case:?}: expected an address {block} can assign, got {address} ({endpoint})"
        );
        addresses.push(address);
    }
    assert!(
        addresses.windows(2).all(|pair| pair[0] == pair[1]),
        "case every daemon: expected one interface address for every daemon, got {addresses:?}"
    );
}

#[tokio::test]
async fn a_cluster_with_no_reported_range_still_publishes_an_assignable_address() {
    // No subnet is named, so nothing reports a range for this cluster's control plane — and
    // the member is `@required`, so an address an interface could hold is published anyway.
    let router = emulator();
    let (status, created) = call(
        &router,
        "CreateCluster",
        &json!({
            "clusterName": "endpoint-address-unplaced",
            "scheduler": {"type": "SLURM", "version": "24.11"},
            "size": "SMALL",
            "networking": {},
        }),
    )
    .await;
    assert_eq!(status, 200, "case no subnet named: got {status} with {created}");

    let case = "no subnet named";
    let endpoint = controller_endpoint(&router, case, "endpoint-address-unplaced").await;
    let address = reported_address(case, &endpoint);
    assert!(
        address.is_private(),
        "case {case:?}: expected a private address, got {address} ({endpoint})"
    );
    // Whatever block it is taken out of, the address is not one the start or the end of a
    // subnet reserves.
    let last = address.octets()[3];
    assert!(
        (RESERVED_LEADING_ADDRESSES..255).contains(&u32::from(last)),
        "case {case:?}: expected an address a subnet can assign, got {address} ({endpoint})"
    );
}
