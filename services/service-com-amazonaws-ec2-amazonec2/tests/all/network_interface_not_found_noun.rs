// SPDX-License-Identifier: CC0-1.0

//! WHICH NOUN EC2 names a network interface by when a request addresses an interface id the
//! account holds none for, driven over the wire the service speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST carrying `Action=…`, answered with XML).
//!
//! RULE under test: **an operation that RESOLVES a `NetworkInterfaceId` refuses an id no
//! interface of the account answers to with HTTP 400 `InvalidNetworkInterfaceID.NotFound` and
//! `The <noun> '<id>' does not exist` over the id the REQUEST sent, where the NOUN is the one
//! that operation itself names the resource by** — `interface ID` for the IPv6 assignment,
//! `networkInterface ID` for the operations that word it that way. The class, the status and
//! the echoed id are the resource's; which noun fills the sentence is the operation's, so a
//! single shared sentence is what goes wrong.
//!
//! The rows span what the rule generalises over: which operation resolved the id (an IPv6
//! assignment, an IPv4 assignment, an unassignment, an attribute read and a delete — a read
//! and four writes), and which well-formed id was asked for (both widths EC2 mints and the
//! all-zero id, which this resource reads as an id rather than as a malformed value). The
//! recorded case is ONE row.
//!
//! The CONTROL beside it: a value that is no interface id at all is a different class — the
//! malformed one, which names the resource the way the operation that could not read the
//! value names it — so the rule above is about the id that RESOLVES to nothing rather than
//! about every refusal carrying an interface id.

use ec2::state::{INVALID_NETWORK_INTERFACE_ID_MALFORMED, INVALID_NETWORK_INTERFACE_ID_NOT_FOUND};
use service_com_amazonaws_ec2_amazonec2 as ec2;

use super::ec2_query::{call, emulator, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// One operation that resolves an interface id: the action, and the other parameters it
/// needs to reach the lookup.
struct Resolver {
    case: &'static str,
    action: &'static str,
    extra: fn() -> Vec<Param>,
    /// The noun this operation names the interface by in its not-found sentence.
    noun: &'static str,
}

/// Every operation this suite drives, each reaching the interface lookup.
fn resolvers() -> Vec<Resolver> {
    vec![
        Resolver {
            case: "an IPv6 assignment",
            action: "AssignIpv6Addresses",
            extra: || vec![param("Ipv6AddressCount", "1")],
            noun: "interface ID",
        },
        Resolver {
            case: "an IPv4 assignment",
            action: "AssignPrivateIpAddresses",
            extra: || vec![param("SecondaryPrivateIpAddressCount", "1")],
            noun: "networkInterface ID",
        },
        Resolver {
            case: "an unassignment",
            action: "UnassignPrivateIpAddresses",
            extra: || vec![param("PrivateIpAddress.1", "10.0.0.5")],
            noun: "networkInterface ID",
        },
        Resolver {
            case: "an attribute read",
            action: "DescribeNetworkInterfaceAttribute",
            extra: || vec![param("Attribute", "description")],
            noun: "networkInterface ID",
        },
        Resolver {
            case: "a delete",
            action: "DeleteNetworkInterface",
            extra: Vec::new,
            noun: "networkInterface ID",
        },
    ]
}

/// RULE: every operation that resolves an interface id reports one that names nothing under
/// the one class, in its OWN noun, over the id the request sent.
#[tokio::test]
async fn an_interface_id_that_resolves_to_nothing_is_reported_under_one_noun() {
    let (router, _engine) = emulator();

    for resolver in resolvers() {
        // Both widths EC2 mints, and the all-zero id this resource reads as an id.
        for network_interface_id in [
            "eni-0123456789abcdef0",
            "eni-0a1b2c3d",
            "eni-00000000000000000",
        ] {
            let case = format!("{}, {network_interface_id}", resolver.case);
            let mut params = vec![param("NetworkInterfaceId", network_interface_id)];
            params.extend((resolver.extra)());
            let (status, body) = call(&router, REGION, resolver.action, &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, INVALID_NETWORK_INTERFACE_ID_NOT_FOUND,
                "case {case:?}: expected {INVALID_NETWORK_INTERFACE_ID_NOT_FOUND}, got {code:?} \
                 in {body}"
            );
            let message = error_message(&body);
            let expected = format!(
                "The {} '{network_interface_id}' does not exist",
                resolver.noun
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The CONTROL: a value that is no interface id at all is the MALFORMED class instead, so the
/// rule above is about the id that resolves to nothing.
#[tokio::test]
async fn a_value_that_is_no_interface_id_is_a_different_class() {
    let (router, _engine) = emulator();

    for resolver in resolvers() {
        let case = format!("{}, a value that is no interface id", resolver.case);
        let mut params = vec![param("NetworkInterfaceId", "not-an-interface")];
        params.extend((resolver.extra)());
        let (status, body) = call(&router, REGION, resolver.action, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, INVALID_NETWORK_INTERFACE_ID_MALFORMED,
            "case {case:?}: expected {INVALID_NETWORK_INTERFACE_ID_MALFORMED}, got {code:?} in \
             {body}"
        );
    }
}
