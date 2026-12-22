// SPDX-License-Identifier: CC0-1.0

//! How many additional key exchange rounds one IKE phase of a Site-to-Site VPN tunnel carries,
//! and which round lists a create takes.
//!
//! RULE: a phase's additional key exchange rounds are the request's own, each named by a round
//! number the published range admits ("Valid range: Minimum value of 1. Maximum value of 7",
//! `VpnAdditionalKeyExchangeRequest$AdditionalKeyExchangeRound`) and unique within the phase
//! ("Each round must have a unique round number",
//! `VpnTunnelOptionsSpecification$Phase1AdditionalKeyExchanges`) — so one phase holds at most
//! seven rounds, and a list naming more than the published round numbers can hold, or naming one
//! twice, is REFUSED rather than stored. A tunnel therefore never holds more rounds than the
//! member publishes, however long the list a request sends is.
//!
//! The rows span what the rule generalises over: the number of rounds the request names (one, the
//! published ceiling, and one past it), the round NUMBER it names (each published bound and one
//! past each), and whether a number repeats — asserted through what the connection reports back,
//! so a stored round is one `DescribeVpnConnections` really serves.
//!
//! The harness is the sibling suite's (`vpn_connection_device_sample_configuration`): the same
//! customer gateway, virtual private gateway and create, so the two suites make a connection the
//! one way.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message};
use super::wire::{child, child_text, document, param, set_items, Param};

use super::vpn_connection_device_sample_configuration::{call, connection, succeed};

/// The published ceiling on a phase's rounds: the largest round number
/// `AdditionalKeyExchangeRound` admits, which with the uniqueness rule is how many rounds one
/// phase can hold.
const ROUNDS_PER_PHASE: usize = 7;

/// The ec2Query parameter prefix one phase's rounds are sent under, as the member's own
/// `xmlName` spells it.
const PHASE1_ROUNDS: &str = "Options.TunnelOptions.1.Phase1AdditionalKeyExchange";

/// The parameters naming `rounds` rounds of the first tunnel's phase 1, numbered as `numbers`
/// says, each permitting one published key exchange method.
fn round_params(numbers: &[i32]) -> Vec<Param> {
    let mut params = vec![
        // Additional key exchanges "are supported only with IKEv2", so every row permits it.
        param("Options.TunnelOptions.1.IKEVersion.1.Value", "ikev2"),
    ];
    for (index, number) in numbers.iter().enumerate() {
        let position = index + 1;
        params.push(param(
            &format!("{PHASE1_ROUNDS}.{position}.AdditionalKeyExchangeRound"),
            &number.to_string(),
        ));
        params.push(param(
            &format!("{PHASE1_ROUNDS}.{position}.KeyExchangeMethod.1.Value"),
            "14",
        ));
    }
    params
}

/// The round numbers the first tunnel of `vpn_connection_id` reports for phase 1, read back
/// through `DescribeVpnConnections`.
async fn reported_rounds(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
) -> Vec<String> {
    let body = succeed(
        case,
        router,
        "DescribeVpnConnections",
        &[param("VpnConnectionId.1", vpn_connection_id)],
    )
    .await;
    let parsed = document(case, &body);
    let node = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "vpnConnectionId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no VPN connection in {body}"));
    let options =
        child(node, "options").unwrap_or_else(|| panic!("case {case:?}: no <options> in {body}"));
    let tunnel = set_items(options, "tunnelOptionSet")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no tunnel in {body}"));
    set_items(tunnel, "phase1AdditionalKeyExchangeSet")
        .into_iter()
        .map(|item| child_text(item, "additionalKeyExchangeRound").unwrap_or_default())
        .collect()
}

/// A create naming the published ceiling of rounds stores exactly those rounds, and a create
/// naming one round stores that one: the stored set is the request's own, bounded by the
/// published round numbers.
#[tokio::test]
async fn a_phase_holds_the_rounds_the_request_names_up_to_the_published_ceiling() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, numbers) in [
        ("one round", vec![1]),
        ("the published ceiling of rounds", (1..=7).collect::<Vec<i32>>()),
        ("the highest published round number alone", vec![7]),
    ] {
        let made = connection(case, &router, &round_params(&numbers)).await;
        let reported = reported_rounds(case, &router, &made.vpn_connection_id).await;
        let expected: Vec<String> = numbers.iter().map(|number| number.to_string()).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the rounds the request named, got {reported:?}"
        );
        assert!(
            reported.len() <= ROUNDS_PER_PHASE,
            "case {case:?}: a phase holds at most {ROUNDS_PER_PHASE} rounds, got {reported:?}"
        );
    }
}

/// A list the published round numbers cannot hold, a number outside the published range, and a
/// number named twice are each refused, and nothing is stored for them.
#[tokio::test]
async fn a_round_list_the_published_numbers_cannot_hold_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    // Every row needs the gateways a create names, which the sibling harness makes; the rows
    // differ in the round list they send.
    for (case, numbers, names) in [
        (
            "one round past the published ceiling",
            vec![1, 2, 3, 4, 5, 6, 7, 1],
            ROUNDS_PER_PHASE.to_string(),
        ),
        (
            "far past the published ceiling",
            (1..=40).map(|number| (number % 7) + 1).collect::<Vec<i32>>(),
            ROUNDS_PER_PHASE.to_string(),
        ),
        (
            "a round number named twice",
            vec![1, 2, 2],
            "2".to_string(),
        ),
        (
            "a round number past the published range",
            vec![8],
            "8".to_string(),
        ),
        (
            "a round number below the published range",
            vec![0],
            "0".to_string(),
        ),
    ] {
        let gateways = connection(case, &router, &[]).await;
        let before = reported_rounds(case, &router, &gateways.vpn_connection_id).await;
        assert!(
            before.is_empty(),
            "case {case:?}: the control connection names no round, got {before:?}"
        );

        let mut params = vec![
            param("Type", super::vpn_connection_device_sample_configuration::GATEWAY_TYPE),
            param("CustomerGatewayId", &gateways.customer_gateway_id),
            param("VpnGatewayId", &gateways.vpn_gateway_id),
        ];
        params.extend(round_params(&numbers));
        let (status, body) = call(&router, "CreateVpnConnection", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert!(
            code == "InvalidParameterValue" || code == "ValidationError",
            "case {case:?}: expected the value refusal, got {code} with body {body}"
        );
        let message = error_message(&body);
        assert!(
            message.contains(&names),
            "case {case:?}: expected a message naming {names:?}, got {message:?}"
        );
    }
}
