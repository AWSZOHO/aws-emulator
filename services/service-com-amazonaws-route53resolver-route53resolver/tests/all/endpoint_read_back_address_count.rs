// SPDX-License-Identifier: CC0-1.0

//! What `GetResolverEndpoint` reports about an endpoint the service holds.
//!
//! The rule under test: a read describes the endpoint as the SERVICE holds it —
//! the IP address type it resolved, every feature-flag boolean the endpoint's
//! direction has with that flag's documented `false` default, the sentence the
//! status it reports states, and an `IpAddressCount` of ONLY the addresses the
//! service attached ("the number of IP addresses that the Resolver endpoint can
//! use for DNS queries"). So a REFUSED address write leaves the count and the
//! member set exactly where they were.
//!
//! The rows differ along what the rule generalises over: the endpoint's
//! direction, which is what decides WHICH feature flags it has, and the fault
//! that refuses the write — one row per modelled refusal of both the add and the
//! remove path. The type and the sentence are written out as AWS answers them
//! rather than read off the crate's own constants, so a drift in either is a
//! failure here; the last read of each direction is taken once the endpoint has
//! reached the step it serves in, so the sentence AWS states for that step is
//! asserted word for word and not merely as present.
//!
//! What a SERVED write does to the count, and what the endpoint reports for a
//! direction or a flag a request sets itself, are covered by
//! [`super::resolver_endpoint_ip_address_association`] and
//! [`super::endpoint_reported_configuration`]; this suite adds only the
//! read-back invariant neither of them asserts.
//!
//! Every case goes over the wire the service actually speaks, through the shared
//! [`super::harness`].

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::MIN_ENDPOINT_IP_ADDRESSES;

use super::harness::{call, emulator, error_type, ok, string_member, Emulator};

/// How long a case waits for the transition the clock owes the created endpoint
/// before giving up.
///
/// Generous on purpose: the CONDITION is what is waited for, so a loaded host
/// only makes the wait longer and never changes the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at the endpoint is apart from the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `ResolverEndpointStatus` an endpoint in service reports
/// (`smithy_query(query="shape",shape="ResolverEndpointStatus")`), which is the
/// step [`OPERATIONAL_SENTENCE`] is the sentence for.
const SETTLED_STATUS: &str = "OPERATIONAL";

/// An address of a range RFC 5737 sets aside for documentation, which no subnet
/// of the account below holds.
const ADDRESS_OF_NO_HELD_SUBNET: &str = "192.0.2.10";

/// The `ResolverEndpointType` an endpoint answers on when the request that
/// created it asked for none: the modelled enum's IPv4 value
/// (`smithy_query(query="shape",shape="ResolverEndpointType")`), which is what
/// AWS resolves for an endpoint no dual-stack or IPv6 placement was asked for.
///
/// Written out here rather than read off the crate's own constant, so a case
/// fails if what the emulator resolves ever drifts from the value AWS answers
/// with.
const RESOLVED_ENDPOINT_TYPE: &str = "IPV4";

/// The sentence a Resolver endpoint in service states, word for word as AWS
/// words that step; written out here for the reason
/// [`RESOLVED_ENDPOINT_TYPE`] is.
const OPERATIONAL_SENTENCE: &str = "This Resolver Endpoint is operational.";

/// The `ResolverEndpoint` of a create or read response.
fn endpoint(body: &Value) -> &Value {
    body.get("ResolverEndpoint")
        .unwrap_or_else(|| panic!("the response carries a ResolverEndpoint, got {body}"))
}

/// One Resolver endpoint of `direction`, holding the fewest addresses the
/// service lets one keep, each in a subnet of the account's own Amazon EC2
/// store; answers `(endpoint id, its subnets)`.
async fn seed_endpoint(
    router: &Emulator,
    creator: &str,
    direction: &str,
) -> (String, Vec<String>) {
    let subnets: Vec<String> = (0..MIN_ENDPOINT_IP_ADDRESSES)
        .map(|index| format!("subnet-{creator}-{index}"))
        .collect();
    router.hold_subnets(&subnets);
    let ip_addresses: Vec<Value> = subnets
        .iter()
        .map(|subnet| json!({ "SubnetId": subnet, "Ip": router.address_in_subnet(subnet, 10) }))
        .collect();
    let created = ok(
        router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": creator,
            "Direction": direction,
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": ip_addresses,
        }),
    )
    .await;
    (string_member(endpoint(&created), "Id"), subnets)
}

/// The addresses one endpoint HOLDS, as `ListResolverEndpointIpAddresses`
/// reports them.
async fn attached_addresses(router: &Emulator, endpoint_id: &str) -> Vec<Value> {
    ok(
        router,
        "ListResolverEndpointIpAddresses",
        json!({ "ResolverEndpointId": endpoint_id }),
    )
    .await
    .get("IpAddresses")
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_else(|| panic!("the listing of {endpoint_id} carries an IpAddresses array"))
}

/// The endpoint as `GetResolverEndpoint` reports it.
async fn read_back(router: &Emulator, endpoint_id: &str) -> Value {
    endpoint(
        &ok(
            router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": endpoint_id }),
        )
        .await,
    )
    .clone()
}

/// Read the endpoint back, assert everything the rule requires of that read that
/// does not depend on the case, and answer the `IpAddressCount` it reported.
///
/// The count is checked against the addresses the endpoint is listed as holding
/// as well, but what carries the invariant is the caller's own comparison of the
/// count ACROSS the refused write: the listing and the count are two reports of
/// the one held address set, so a reader must not weaken that comparison
/// believing this cross-check replaces it.
async fn read_back_count(
    router: &Emulator,
    endpoint_id: &str,
    direction: &str,
    case: &str,
) -> i64 {
    let reported = read_back(router, endpoint_id).await;
    assert_describes_the_endpoint(case, &reported, direction);

    let attached = attached_addresses(router, endpoint_id).await.len();
    let counted = reported
        .get("IpAddressCount")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: the read reports an IpAddressCount, got {reported}"));
    assert_eq!(
        counted,
        i64::try_from(attached).expect("the listed address count fits an i64"),
        "case {case:?}: the read must count the {attached} attached address(es), got {counted}"
    );
    counted
}

/// Assert that one read describes the endpoint the way the service resolved it:
/// the IP address type, each feature flag of its direction with the documented
/// default, and the sentence its own status states.
fn assert_describes_the_endpoint(case: &str, reported: &Value, direction: &str) {
    assert_eq!(
        string_member(reported, "ResolverEndpointType"),
        RESOLVED_ENDPOINT_TYPE,
        "case {case:?}: the read must report the type the service resolved, got {reported}"
    );
    for (flag, expected) in flags_of(direction) {
        assert_eq!(
            reported.get(flag).and_then(Value::as_bool),
            expected,
            "case {case:?}: the read must report {flag} as {expected:?}, got {reported}"
        );
    }
    let status = string_member(reported, "Status");
    let message = string_member(reported, "StatusMessage");
    assert!(
        !message.is_empty(),
        "case {case:?}: the read must state the step {status:?}, got {reported}"
    );
    if status == SETTLED_STATUS {
        assert_eq!(
            message, OPERATIONAL_SENTENCE,
            "case {case:?}: a settled endpoint states that step, got {message:?}"
        );
    }
}

/// Each feature flag of a `ResolverEndpoint` and the value an endpoint of
/// `direction` reports for it when no request set one: its documented default
/// where the direction has the flag, and nothing where it does not.
///
/// Which direction has which flag is the model's own: `Dns64Enabled` is
/// "whether DNS64 is enabled for the inbound Resolver endpoint",
/// `Ipv6InternetAccessEnabled` and `TargetNameServerMetricsEnabled` describe an
/// outbound one (the latter "is not supported for inbound Resolver endpoints"),
/// and `RniEnhancedMetricsEnabled` is for a Resolver endpoint whichever way it
/// faces (`smithy_query(query="shape",shape="ResolverEndpoint")`).
fn flags_of(direction: &str) -> Vec<(&'static str, Option<bool>)> {
    let inbound = direction.starts_with("INBOUND");
    vec![
        ("RniEnhancedMetricsEnabled", Some(false)),
        ("Dns64Enabled", inbound.then_some(false)),
        ("TargetNameServerMetricsEnabled", (!inbound).then_some(false)),
        ("Ipv6InternetAccessEnabled", (!inbound).then_some(false)),
    ]
}

/// One refused address write: the operation it asks for, the body it carries and
/// the modelled error it must be refused with.
struct RefusalCase {
    case: String,
    operation: &'static str,
    body: Value,
    expected_error: &'static str,
}

/// A refused address write leaves the count the read reports exactly where it
/// was, for every fault either address-write path is refused for and for an
/// endpoint facing either way.
///
/// The endpoint holds the fewest addresses the service lets one keep, so the
/// remove path's own refusal is in the table beside the add path's.
#[tokio::test]
async fn a_refused_address_write_leaves_the_read_backs_count_where_it_was() {
    for direction in ["OUTBOUND", "INBOUND"] {
        // Each direction gets its own emulator, so the store holds exactly this
        // endpoint.
        let router = emulator();
        let creator = format!("count-{}", direction.to_lowercase());
        let (id, subnets) = seed_endpoint(&router, &creator, direction).await;

        // A subnet of the account the endpoint holds no address in yet, so the
        // rows that are refused for the ADDRESS they name are not refused for
        // the subnet.
        let spare = format!("subnet-{creator}-spare");
        router.hold_subnets([spare.as_str()]);

        let held = attached_addresses(&router, &id).await;
        let held_ip = string_member(&held[0], "Ip");
        let held_ip_id = string_member(&held[0], "IpId");
        let before = read_back_count(&router, &id, direction, &format!("{direction}, as created"))
            .await;
        assert_eq!(
            before,
            i64::try_from(subnets.len()).expect("the created address count fits an i64"),
            "case {direction:?}: the read must count the {} addresses the create placed, \
             got {before}",
            subnets.len()
        );

        let rows = vec![
            RefusalCase {
                case: format!("{direction}: an address of a range no subnet of the account holds"),
                operation: "AssociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "SubnetId": spare, "Ip": ADDRESS_OF_NO_HELD_SUBNET },
                }),
                expected_error: "InvalidRequestException",
            },
            RefusalCase {
                case: format!("{direction}: an addition that names no subnet at all"),
                operation: "AssociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "Ip": router.address_in_subnet(&spare, 11) },
                }),
                expected_error: "InvalidParameterException",
            },
            RefusalCase {
                case: format!("{direction}: a subnet the account does not hold"),
                operation: "AssociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "SubnetId": format!("subnet-{creator}-unheld") },
                }),
                expected_error: "InvalidParameterException",
            },
            RefusalCase {
                case: format!("{direction}: an address the endpoint already answers on"),
                operation: "AssociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "SubnetId": subnets[0], "Ip": held_ip },
                }),
                expected_error: "ResourceExistsException",
            },
            RefusalCase {
                case: format!("{direction}: an addition naming an IpId, which only a removal may"),
                operation: "AssociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "SubnetId": spare, "IpId": held_ip_id },
                }),
                expected_error: "InvalidParameterException",
            },
            RefusalCase {
                case: format!("{direction}: a removal that would take the endpoint below its minimum"),
                operation: "DisassociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "IpId": held_ip_id },
                }),
                expected_error: "InvalidRequestException",
            },
            RefusalCase {
                case: format!("{direction}: a removal naming an address the endpoint never held"),
                operation: "DisassociateResolverEndpointIpAddress",
                body: json!({
                    "ResolverEndpointId": id,
                    "IpAddress": { "SubnetId": spare, "Ip": router.address_in_subnet(&spare, 12) },
                }),
                expected_error: "ResourceNotFoundException",
            },
        ];

        for row in &rows {
            let case = row.case.as_str();
            let (status, parsed) = call(&router, row.operation, row.body.clone()).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {} must be refused with HTTP 400, got {status}: {parsed}",
                row.operation
            );
            assert!(
                error_type(&parsed).contains(row.expected_error),
                "case {case:?}: expected {}, got {parsed}",
                row.expected_error
            );

            let after = read_back_count(&router, &id, direction, case).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused write must leave the read's count at {before}, got {after}"
            );
        }

        // Every read above was taken while the create's provisioning step was
        // still in flight. The settled step is reached by LOOKING AGAIN until
        // the transition the clock owes has fallen due — the CONDITION is what
        // is waited for, never a span of the clock — so the sentence an endpoint
        // in service states is asserted word for word here as well, on a read
        // the refusals above left the count of.
        let case = format!("{direction}: the step an endpoint in service reports");
        let deadline = Instant::now() + SETTLE_DEADLINE;
        let settled = loop {
            let reported = read_back(&router, &id).await;
            if string_member(&reported, "Status") == SETTLED_STATUS {
                break reported;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the endpoint must reach {SETTLED_STATUS}, got {reported}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_describes_the_endpoint(&case, &settled, direction);
        assert_eq!(
            string_member(&settled, "StatusMessage"),
            OPERATIONAL_SENTENCE,
            "case {case:?}: a settled endpoint states that step, got {settled}"
        );
        assert_eq!(
            settled.get("IpAddressCount").and_then(Value::as_i64),
            Some(before),
            "case {case:?}: the settled read must still count {before}, got {settled}"
        );
    }
}
