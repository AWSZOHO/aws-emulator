// SPDX-License-Identifier: CC0-1.0

//! The RIST port-pair rule, end to end over HTTP: a RIST protocol configuration names the
//! EVEN half of a port pair, so an odd port is refused before anything is stored.
//!
//! RIST carries a session's media on the port it is configured with and that session's
//! control traffic on the port's odd neighbour, so a configuration naming an odd port names
//! half of two pairs: MediaConnect refuses it with the client-input error every one of these
//! operations declares, `BadRequestException` (HTTP 400), whose message is this service's
//! validation envelope and then `<the member as the model names it> must be an even number.`
//!
//! The rule is the PROTOCOL's rather than one operation's, so the cases below span every
//! member of this model that carries a RIST port
//! (`smithy_query(query="shape",shape="RistStandardDestinationEndpointConfiguration,\
//! RistStandardSourceEndpointConfiguration,RistRouterInputConfiguration,\
//! RistRouterOutputConfiguration",model_path="services/\
//! service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/\
//! com-amazonaws-mediaconnect-mediaconnect.json")`): a destination endpoint's and a source
//! endpoint's `DestinationIngestPort`, a router input's `Port` — on a STANDARD input and on
//! each entry of the pair a FAILOVER or MERGE input ingests — and a router output's
//! `DestinationPort`. Each is driven on the operation that MINTS the resource and on the one
//! that REPLACES its configuration, since both store it through the same normalisation.
//!
//! The rows differ along what the rule generalises over: the port's value (both bounds of the
//! member's modelled `@range`, a value in the middle of it, and the odd neighbour of each),
//! the member and the resource carrying it, and which entry of a source pair is the odd one.
//! Each even row is the control: it registers or creates, and the port reads back unchanged.
//!
//! Every case drives the real request path through the harness `crate::flow_lifecycle`, so
//! what it asserts is what a MediaConnect client sees on the wire. Nothing here waits on the
//! wall clock.

use serde_json::{json, Value};

use crate::flow_lifecycle::Emulator;
use crate::router_input_restart::{create_body, create_router_input, union, union_member};
use crate::router_outputs::minted_network_interface;

/// The whole message an odd RIST port is refused with: this service's validation envelope,
/// a newline, then the fixed detail naming the member the port arrived in.
///
/// Spelled out here rather than taken from the crate, so a change to the wording the service
/// emits fails these cases instead of travelling with them.
fn even_port_refusal(member: &str) -> String {
    format!("Validation failed:\n{member} must be an even number.")
}

/// Assert `response` is the refusal an odd RIST port in `member` earns, and nothing else.
fn assert_even_port_refusal(
    case: &str,
    member: &str,
    status: u16,
    code: Option<&str>,
    body: &Value,
) {
    assert_eq!(
        (status, code),
        (400, Some("BadRequestException")),
        "case {case:?}: an odd RIST port is refused with the service's client-input error, \
         got {status} {code:?} with {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(even_port_refusal(member).as_str()),
        "case {case:?}: the refusal states the parity rule and names the member, got {body}"
    );
}

/// One STANDARD destination endpoint configuration over RIST, reachable from a public
/// network.
fn rist_destination(name: &str, port: i64) -> Value {
    union(
        "Standard",
        "standard",
        json!({
            "name": name,
            "destinationNetworkingConfiguration": union(
                "Public",
                "public",
                json!({ "destinationAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
            ),
            "protocolConfiguration": union(
                "Rist",
                "rist",
                json!({ "destinationAddress": "198.51.100.40", "destinationIngestPort": port }),
            ),
        }),
    )
}

/// One STANDARD source endpoint configuration over RIST, reachable from a public network.
fn rist_source(name: &str, port: i64) -> Value {
    union(
        "Standard",
        "standard",
        json!({
            "name": name,
            "sourceNetworkingConfiguration": union(
                "Public",
                "public",
                json!({ "sourceAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
            ),
            "protocolConfiguration": union(
                "Rist",
                "rist",
                json!({ "destinationIngestPort": port, "recoveryLatencyMilliseconds": 300 }),
            ),
        }),
    )
}

/// The `destinationIngestPort` an endpoint's STANDARD configuration reports, read back out of
/// a response.
fn reported_ingest_port(endpoint: &Value) -> Option<i64> {
    union_member(&endpoint["configuration"], "Standard", "standard")["protocolConfiguration"]
        ["rist"]["destinationIngestPort"]
        .as_i64()
}

/// A RIST destination endpoint takes the even half of a port pair: an even
/// `DestinationIngestPort` registers and reads back, its odd neighbour is refused and leaves
/// no endpoint behind, and a replacement configuration is judged by the same rule.
///
/// The ports span the `@range` the member declares (1024 to 65531): both bounds that are even
/// halves of a pair, one value in the middle, and the odd neighbour of each.
#[tokio::test]
async fn a_rist_destination_endpoint_takes_only_an_even_ingest_port() {
    let emulator = Emulator::new();

    for (case, even, odd) in [
        ("the bottom of the modelled range", 1024_i64, 1025_i64),
        ("the middle of the modelled range", 5004, 5005),
        ("the top of the modelled range", 65530, 65531),
    ] {
        // The control: the even port of the pair registers and reads back unchanged.
        let name = format!("dst-even-{even}");
        let (status, code, registered) = emulator
            .send(
                "POST",
                "/v1/destinationEndpoint",
                Some(json!({ "configuration": rist_destination(&name, even) })),
            )
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: an even RIST port registers, got {status} {code:?} with \
             {registered}"
        );
        let arn = registered["destinationEndpoint"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the registered endpoint carries its ARN"))
            .to_string();
        let (_, _, read_back) = emulator
            .send("GET", &format!("/v1/destinationEndpoint/{arn}"), None)
            .await;
        assert_eq!(
            reported_ingest_port(&read_back["destinationEndpoint"]),
            Some(even),
            "case {case:?}: the stored endpoint reports the port it was registered with, got \
             {read_back}"
        );

        // The odd neighbour of that port is refused, and nothing is registered for it.
        let refused_name = format!("dst-odd-{odd}");
        let (status, code, body) = emulator
            .send(
                "POST",
                "/v1/destinationEndpoint",
                Some(json!({ "configuration": rist_destination(&refused_name, odd) })),
            )
            .await;
        assert_even_port_refusal(case, "DestinationIngestPort", status, code.as_deref(), &body);
        let (_, _, listed) = emulator
            .send(
                "POST",
                "/v1/destinationEndpoints",
                Some(json!({
                    "filters": [union(
                        "NameContains",
                        "nameContains",
                        json!([refused_name]),
                    )],
                })),
            )
            .await;
        assert_eq!(
            listed["destinationEndpoints"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: the refused register left no endpoint under its name, got {listed}"
        );

        // A replacement configuration is judged by the same rule, and the refusal replaces
        // nothing.
        let (status, code, body) = emulator
            .send(
                "PUT",
                &format!("/v1/destinationEndpoint/{arn}"),
                Some(json!({ "configuration": rist_destination(&name, odd) })),
            )
            .await;
        assert_even_port_refusal(case, "DestinationIngestPort", status, code.as_deref(), &body);
        let (_, _, unchanged) = emulator
            .send("GET", &format!("/v1/destinationEndpoint/{arn}"), None)
            .await;
        assert_eq!(
            reported_ingest_port(&unchanged["destinationEndpoint"]),
            Some(even),
            "case {case:?}: the refused update left the stored port alone, got {unchanged}"
        );
    }
}

/// The same rule on the SOURCE side, whose RIST `DestinationIngestPort` declares its own
/// `@range` (3000 to 30000): the even port registers and reads back, its odd neighbour is
/// refused, and a replacement configuration is judged the same way.
#[tokio::test]
async fn a_rist_source_endpoint_takes_only_an_even_ingest_port() {
    let emulator = Emulator::new();

    for (case, even, odd) in [
        ("the bottom of the modelled range", 3000_i64, 3001_i64),
        ("the middle of the modelled range", 5006, 5007),
        ("the top of the modelled range", 30000, 29999),
    ] {
        let name = format!("src-even-{even}");
        let (status, code, registered) = emulator
            .send(
                "POST",
                "/v1/sourceEndpoint",
                Some(json!({ "configuration": rist_source(&name, even) })),
            )
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: an even RIST port registers, got {status} {code:?} with \
             {registered}"
        );
        let arn = registered["sourceEndpoint"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the registered endpoint carries its ARN"))
            .to_string();
        let (_, _, read_back) = emulator
            .send("GET", &format!("/v1/sourceEndpoint/{arn}"), None)
            .await;
        assert_eq!(
            reported_ingest_port(&read_back["sourceEndpoint"]),
            Some(even),
            "case {case:?}: the stored endpoint reports the port it was registered with, got \
             {read_back}"
        );

        let (status, code, body) = emulator
            .send(
                "POST",
                "/v1/sourceEndpoint",
                Some(json!({ "configuration": rist_source(&format!("src-odd-{odd}"), odd) })),
            )
            .await;
        assert_even_port_refusal(case, "DestinationIngestPort", status, code.as_deref(), &body);

        let (status, code, body) = emulator
            .send(
                "PUT",
                &format!("/v1/sourceEndpoint/{arn}"),
                Some(json!({ "configuration": rist_source(&name, odd) })),
            )
            .await;
        assert_even_port_refusal(case, "DestinationIngestPort", status, code.as_deref(), &body);
        let (_, _, unchanged) = emulator
            .send("GET", &format!("/v1/sourceEndpoint/{arn}"), None)
            .await;
        assert_eq!(
            reported_ingest_port(&unchanged["sourceEndpoint"]),
            Some(even),
            "case {case:?}: the refused update left the stored port alone, got {unchanged}"
        );
    }
}

/// A STANDARD router input's RIST `Port`, and the port of EACH entry of the pair a FAILOVER
/// or a MERGE input ingests, are judged by the same rule: a create naming an odd port
/// anywhere in the configuration is refused and mints nothing.
#[tokio::test]
async fn a_rist_router_input_takes_only_an_even_port() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-rist-parity").await;

    let standard = |port: i64| {
        union(
            "Standard",
            "standard",
            json!({
                "networkInterfaceArn": interface_arn,
                "protocolConfiguration": union(
                    "Rist",
                    "rist",
                    json!({ "port": port, "recoveryLatencyMilliseconds": 200 }),
                ),
            }),
        )
    };
    // "A list of exactly two protocol configurations for the failover input sources. Both
    // must use the same protocol type" (`smithy_query(query="shape",
    // shape="FailoverRouterInputConfiguration"`, member `ProtocolConfigurations`), and the
    // same sentence on the merge input sources.
    let pair = |first: i64, second: i64| {
        json!([
            union(
                "Rist",
                "rist",
                json!({ "port": first, "recoveryLatencyMilliseconds": 200 }),
            ),
            union(
                "Rist",
                "rist",
                json!({ "port": second, "recoveryLatencyMilliseconds": 200 }),
            ),
        ])
    };
    let failover = |first: i64, second: i64| {
        union(
            "Failover",
            "failover",
            json!({
                "networkInterfaceArn": interface_arn,
                "sourcePriorityMode": "PRIMARY_SECONDARY",
                "primarySourceIndex": 0,
                "protocolConfigurations": pair(first, second),
            }),
        )
    };
    let merge = |first: i64, second: i64| {
        union(
            "Merge",
            "merge",
            json!({
                "networkInterfaceArn": interface_arn,
                "mergeRecoveryWindowMilliseconds": 500,
                "protocolConfigurations": pair(first, second),
            }),
        )
    };

    // The rows span the configurations that carry a RIST port, the bounds of the member's
    // modelled `@range` (3000 to 30000), and — for a pair — which entry is the odd one.
    let accepted: Vec<(&str, Value)> = vec![
        ("standard, the bottom of the range", standard(3000)),
        ("standard, the top of the range", standard(30000)),
        ("failover, both entries even", failover(4000, 4002)),
        ("merge, both entries even", merge(5004, 5006)),
    ];
    for (index, (case, configuration)) in accepted.into_iter().enumerate() {
        let (status, code, created) =
            create_router_input(&emulator, create_body(&format!("ri-even-{index}"), configuration))
                .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: a configuration whose RIST ports are all even is created, got \
             {status} {code:?} with {created}"
        );
    }

    let refused: Vec<(&str, Value)> = vec![
        ("standard, just above the bottom bound", standard(3001)),
        ("standard, just below the top bound", standard(29999)),
        ("failover, the FIRST entry odd", failover(4001, 4002)),
        ("failover, the SECOND entry odd", failover(4000, 4003)),
        ("merge, the SECOND entry odd", merge(5004, 5007)),
    ];
    for (index, (case, configuration)) in refused.into_iter().enumerate() {
        let before = stored_router_input_count(&emulator);
        let (status, code, body) =
            create_router_input(&emulator, create_body(&format!("ri-odd-{index}"), configuration))
                .await;
        assert_even_port_refusal(case, "Port", status, code.as_deref(), &body);
        assert_eq!(
            stored_router_input_count(&emulator),
            before,
            "case {case:?}: the refused create minted no router input"
        );
    }
}

/// How many router inputs the store holds, read straight off the records, so a case can tell
/// a refusal that stored nothing from one that stored something.
fn stored_router_input_count(emulator: &Emulator) -> usize {
    let store = emulator
        .engine
        .state::<service_com_amazonaws_mediaconnect_mediaconnect::state::ComAmazonawsMediaconnectMediaconnectState>();
    let store = store.lock();
    store.router_inputs.len()
}

/// A router output's RIST `DestinationPort` is judged by the same rule, on the create and on
/// the replacement configuration an update carries.
///
/// The ports span the `@range` this member declares for itself (1024 to 65535), which is
/// wider than the endpoint-side one — so the rule is the protocol's rather than one range's.
#[tokio::test]
async fn a_rist_router_output_takes_only_an_even_destination_port() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-rist-out").await;

    let configuration = |port: i64| {
        json!({
            "standard": {
                "networkInterfaceArn": interface_arn,
                "protocolConfiguration": {
                    "rist": { "destinationAddress": "198.51.100.41", "destinationPort": port }
                },
            }
        })
    };
    let output_body = |name: &str, port: i64| {
        json!({
            "name": name,
            "configuration": configuration(port),
            "maximumBitrate": 20_000_000_i64,
            "routingScope": "REGIONAL",
            "tier": "OUTPUT_20",
        })
    };

    for (case, even, odd) in [
        ("the bottom of the modelled range", 1024_i64, 1025_i64),
        ("the middle of the modelled range", 2030, 2031),
        ("the top of the modelled range", 65534, 65535),
    ] {
        let (status, code, created) = emulator
            .send(
                "POST",
                "/v1/routerOutput",
                Some(output_body(&format!("ro-even-{even}"), even)),
            )
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: an even RIST destination port is created, got {status} {code:?} \
             with {created}"
        );
        let arn = created["routerOutput"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created output carries its ARN"))
            .to_string();

        let (status, code, body) = emulator
            .send(
                "POST",
                "/v1/routerOutput",
                Some(output_body(&format!("ro-odd-{odd}"), odd)),
            )
            .await;
        assert_even_port_refusal(case, "DestinationPort", status, code.as_deref(), &body);

        let (status, code, body) = emulator
            .send(
                "PUT",
                &format!("/v1/routerOutput/{arn}"),
                Some(json!({ "configuration": configuration(odd) })),
            )
            .await;
        assert_even_port_refusal(case, "DestinationPort", status, code.as_deref(), &body);
    }
}
