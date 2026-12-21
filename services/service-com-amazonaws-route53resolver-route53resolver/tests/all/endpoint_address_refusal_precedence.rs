// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH refusal an endpoint IP-address operation answers when a request
//! is wrong in two ways at once, driven over the wire through the router the emulator serves in
//! production.
//!
//! The RULE asserted here: the resource a request ADDRESSES is resolved before the members
//! describing the change are judged, so a request naming a Resolver endpoint the account does
//! not hold is answered `ResourceNotFoundException` whatever else it carries — every other
//! thing such a request says is about an address OF that endpoint, and there is none to speak
//! of. Recorded evidence: a removal naming both an endpoint id nothing minted and an
//! `IpAddress` that identifies no single address answers `ResourceNotFoundException`, not the
//! under-specified-address refusal.
//!
//! The rows differ along what the rule generalises over: the operation (the addition and the
//! removal, the two that take an `IpAddressUpdate`), and the SECOND fault the request carries —
//! an address naming no half at all, a subnet without the address, an `IpId` on the call that
//! may not name one, and an addition naming no subnet.
//!
//! The control rows keep the second refusal asserted: the same bad `IpAddress` on an endpoint
//! the account DOES hold still earns the refusal its own fault states, so the rows above are
//! about the precedence and not about one of the two checks having gone missing.

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member};

/// An endpoint id of the form this service mints that no create ever minted.
const ABSENT_ENDPOINT: &str = "rslvr-out-0123456789abcdef0";

/// The sentence a request naming an endpoint the account does not hold is refused with: the
/// service error code for that fault and the id the request named, quoted inside it.
fn endpoint_not_found_sentence(endpoint_id: &str) -> String {
    format!(r#"[RSLVR-00501] Resolver endpoint with ID "{endpoint_id}" does not exist."#)
}

/// One row: the case, the operation, and the `IpAddress` the request carries.
type Row = (&'static str, &'static str, Value);

/// The second fault each row carries, which the endpoint lookup outranks.
fn rows() -> Vec<Row> {
    vec![
        (
            "a removal whose address names no half at all",
            "DisassociateResolverEndpointIpAddress",
            json!({}),
        ),
        (
            "a removal naming the subnet without the address",
            "DisassociateResolverEndpointIpAddress",
            json!({ "SubnetId": "subnet-precedence-0" }),
        ),
        (
            "a removal naming the address without the subnet",
            "DisassociateResolverEndpointIpAddress",
            json!({ "Ip": "172.31.0.42" }),
        ),
        (
            "an addition naming no subnet",
            "AssociateResolverEndpointIpAddress",
            json!({ "Ip": "172.31.0.43" }),
        ),
        (
            "an addition naming an IpId, which only a removal may name",
            "AssociateResolverEndpointIpAddress",
            json!({ "IpId": "rni-0000000000000001" }),
        ),
    ]
}

/// A request naming an endpoint the account does not hold is answered for THAT, whatever else
/// it carries.
#[tokio::test]
async fn an_absent_endpoint_outranks_every_other_fault_of_the_request() {
    let router = emulator();

    for (case, operation, ip_address) in rows() {
        let (status, parsed) = call(
            &router,
            operation,
            json!({ "ResolverEndpointId": ABSENT_ENDPOINT, "IpAddress": ip_address }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must answer HTTP 400, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ResourceNotFoundException"),
            "case {case:?}: {operation} must answer for the endpoint it cannot find, got {parsed}"
        );
        assert_eq!(
            string_member(&parsed, "Message"),
            endpoint_not_found_sentence(ABSENT_ENDPOINT),
            "case {case:?}: unexpected sentence, got {parsed}"
        );
    }
}

/// The CONTROL: the same faulty `IpAddress` on an endpoint the account DOES hold still earns
/// the refusal that fault states, so the rows above assert the precedence and not a missing
/// check.
#[tokio::test]
async fn the_second_fault_is_still_refused_on_an_endpoint_that_exists() {
    let router = emulator();
    router.hold_subnets((0..3).map(|index| format!("subnet-precedence-{index}")));
    let created = ok(
        &router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": "precedence",
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": (0..3)
                .map(|index| json!({ "SubnetId": format!("subnet-precedence-{index}") }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;
    let endpoint_id = string_member(
        created
            .get("ResolverEndpoint")
            .expect("the create answers with the ResolverEndpoint"),
        "Id",
    );

    for (case, operation, ip_address) in rows() {
        let (status, parsed) = call(
            &router,
            operation,
            json!({ "ResolverEndpointId": endpoint_id, "IpAddress": ip_address }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must still refuse the address, got {status}: {parsed}"
        );
        let shape = error_type(&parsed);
        assert!(
            shape.contains("InvalidRequestException") || shape.contains("InvalidParameterException"),
            "case {case:?}: {operation} must answer for the address itself, got {parsed}"
        );
    }
}
