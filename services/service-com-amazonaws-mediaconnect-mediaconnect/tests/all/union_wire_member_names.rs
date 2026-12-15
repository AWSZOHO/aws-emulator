// SPDX-License-Identifier: CC0-1.0

//! The WIRE KEY of a union member, end to end over HTTP.
//!
//! The rule the cases below pin: a Smithy union member occupies the JSON key its `@jsonName`
//! gives it, in BOTH directions — a request body that keys a union member by its `@jsonName`
//! selects that member and the operation runs, and a response reports the member a record
//! holds under that same key. The Smithy MEMBER NAME is not a wire key: a body that carries
//! only that spelling names no member the codec knows, so the union reads as empty and the
//! request is refused rather than served.
//!
//! The rows span what that rule generalises over rather than one recorded request: both union
//! FAMILIES of this service (the `*Configuration` unions on the write paths and the `*Filter`
//! unions on the paginated listings), several members of each union (so the rule is not keyed
//! to one member), members whose value is a structure and members whose value is a list of
//! strings, unions nested inside other unions, and a listing whose filter matches nothing.
//!
//! Beside the key itself, one more rule is pinned here, because the union walk used to hide
//! it: a numeric member of a STANDARD endpoint protocol configuration whose value falls
//! outside the `@range` the model declares for it is refused with the operation's modelled
//! `BadRequestException` (HTTP 400) and the service's validation envelope naming the member
//! and BOTH modelled bounds. Each such member is driven on both published bounds and one
//! value past each of them.
//!
//! Every call travels the whole request path (routing, restJson1 deserialization, constraint
//! validation, handler, serialization) through the harness [`crate::flow_lifecycle::Emulator`],
//! so what is asserted is what an AWS SDK client would see. Nothing here waits on a clock.

use serde_json::{json, Value};

use crate::flow_lifecycle::Emulator;

/// A publicly reachable router network interface configuration, keyed the way the wire keys
/// `RouterNetworkInterfaceConfiguration$Public`.
fn public_interface_configuration() -> Value {
    json!({ "public": { "allowRules": [{ "cidr": "203.0.113.0/24" }] } })
}

/// Mint one router network interface and answer its ARN — the resource a STANDARD router
/// input or output configuration names.
async fn minted_interface(emulator: &Emulator, name: &str) -> String {
    let (status, code, created) = emulator
        .send(
            "POST",
            "/v1/routerNetworkInterface",
            Some(json!({ "name": name, "configuration": public_interface_configuration() })),
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "CreateRouterNetworkInterface expected 201 for {name:?}, got {status} {code:?}: {created}"
    );
    created["routerNetworkInterface"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the minted interface carries its ARN: {created}"))
        .to_string()
}

/// The single key an object carries, or a description of what it carried instead.
fn sole_key(value: &Value) -> String {
    match value.as_object() {
        Some(members) if members.len() == 1 => members.keys().next().cloned().unwrap_or_default(),
        _ => format!("not a one-member object: {value}"),
    }
}

/// One write path under test: the request, and where in the answer the union it carries is
/// reported.
struct WriteCase {
    case: &'static str,
    /// The operation's URI.
    uri: &'static str,
    /// The body, with every union member keyed by its `@jsonName`.
    body: Value,
    /// The output member the created resource is reported under.
    resource: &'static str,
    /// The resource's single-resource reader, as a URI prefix the ARN is appended to.
    reader: &'static str,
    /// The `@jsonName` the resource's `configuration` union must be keyed by.
    configuration_key: &'static str,
    /// A union NESTED inside that configuration: the path to it and the key it must carry.
    nested: Option<(&'static [&'static str], &'static str)>,
}

/// Every write path of this service whose input carries a union, with several members of each
/// union — the `*Configuration` half of the rule.
fn write_cases(interface_arn: &str) -> Vec<WriteCase> {
    let automatic = json!({ "automatic": {} });
    vec![
        WriteCase {
            case: "RegisterSourceEndpoint, STANDARD over RTP on a public network",
            uri: "/v1/sourceEndpoint",
            body: json!({
                "configuration": {
                    "standard": {
                        "name": "uwk-src-rtp",
                        "sourceNetworkingConfiguration": {
                            "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] }
                        },
                        "protocolConfiguration": {
                            "rtp": {
                                "destinationIngestPort": 5000,
                                "forwardErrorCorrectionState": "DISABLED"
                            }
                        },
                    }
                }
            }),
            resource: "sourceEndpoint",
            reader: "/v1/sourceEndpoint/",
            configuration_key: "standard",
            nested: Some((&["standard", "protocolConfiguration"], "rtp")),
        },
        WriteCase {
            case: "RegisterSourceEndpoint, STANDARD over SRT in listener mode",
            uri: "/v1/sourceEndpoint",
            body: json!({
                "configuration": {
                    "standard": {
                        "name": "uwk-src-srt-listener",
                        "sourceNetworkingConfiguration": {
                            "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] }
                        },
                        "protocolConfiguration": {
                            "srtListener": {
                                "sourceListenerPort": 6000,
                                "sourceAddress": "198.51.100.7",
                                "minimumLatencyMilliseconds": 120
                            }
                        },
                    }
                }
            }),
            resource: "sourceEndpoint",
            reader: "/v1/sourceEndpoint/",
            configuration_key: "standard",
            nested: Some((&["standard", "protocolConfiguration"], "srtListener")),
        },
        WriteCase {
            case: "RegisterDestinationEndpoint, STANDARD over RIST on a public network",
            uri: "/v1/destinationEndpoint",
            body: json!({
                "configuration": {
                    "standard": {
                        "name": "uwk-dst-rist",
                        "destinationNetworkingConfiguration": {
                            "public": { "destinationAllowRules": [{ "cidr": "192.0.2.0/24" }] }
                        },
                        "protocolConfiguration": {
                            "rist": {
                                "destinationAddress": "192.0.2.10",
                                "destinationIngestPort": 1024
                            }
                        },
                    }
                }
            }),
            resource: "destinationEndpoint",
            reader: "/v1/destinationEndpoint/",
            configuration_key: "standard",
            nested: Some((&["standard", "protocolConfiguration"], "rist")),
        },
        WriteCase {
            case: "CreateRouterNetworkInterface, a PUBLIC interface",
            uri: "/v1/routerNetworkInterface",
            body: json!({
                "name": "uwk-nic-public",
                "configuration": public_interface_configuration(),
            }),
            resource: "routerNetworkInterface",
            reader: "/v1/routerNetworkInterface/",
            configuration_key: "public",
            nested: None,
        },
        WriteCase {
            case: "CreateRouterOutput, a STANDARD output on a router network interface",
            uri: "/v1/routerOutput",
            body: json!({
                "name": "uwk-out-standard",
                "configuration": {
                    "standard": {
                        "networkInterfaceArn": interface_arn,
                        "protocolConfiguration": {
                            "rtp": {
                                "destinationAddress": "198.51.100.10",
                                "destinationPort": 5004
                            }
                        },
                    }
                },
                "maximumBitrate": 20_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "OUTPUT_20",
            }),
            resource: "routerOutput",
            reader: "/v1/routerOutput/",
            configuration_key: "standard",
            nested: Some((&["standard", "protocolConfiguration"], "rtp")),
        },
        WriteCase {
            case: "CreateRouterOutput, a SOURCE ENDPOINT output the caller keeps",
            uri: "/v1/routerOutput",
            body: json!({
                "name": "uwk-out-source-endpoint",
                "configuration": {
                    "sourceEndpoint": {
                        "endpointLifecycleManagement": "UNMANAGED",
                        "destinationTransitEncryption": automatic.clone(),
                    }
                },
                "maximumBitrate": 10_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "OUTPUT_20",
            }),
            resource: "routerOutput",
            reader: "/v1/routerOutput/",
            configuration_key: "sourceEndpoint",
            nested: Some((&["sourceEndpoint", "destinationTransitEncryption"], "automatic")),
        },
        WriteCase {
            case: "CreateRouterInput, a STANDARD input on a router network interface",
            uri: "/v1/routerInput",
            body: json!({
                "name": "uwk-in-standard",
                "configuration": {
                    "standard": {
                        "networkInterfaceArn": interface_arn,
                        "protocolConfiguration": { "rtp": { "port": 5000 } },
                    }
                },
                "maximumBitrate": 20_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "INPUT_20",
            }),
            resource: "routerInput",
            reader: "/v1/routerInput/",
            configuration_key: "standard",
            nested: Some((&["standard", "protocolConfiguration"], "rtp")),
        },
        WriteCase {
            case: "CreateRouterInput, a DESTINATION ENDPOINT input the caller keeps",
            uri: "/v1/routerInput",
            body: json!({
                "name": "uwk-in-destination-endpoint",
                "configuration": {
                    "destinationEndpoint": {
                        "endpointLifecycleManagement": "UNMANAGED",
                        "sourceTransitDecryption": automatic,
                    }
                },
                "maximumBitrate": 10_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "INPUT_20",
            }),
            resource: "routerInput",
            reader: "/v1/routerInput/",
            configuration_key: "destinationEndpoint",
            nested: Some((
                &["destinationEndpoint", "sourceTransitDecryption"],
                "automatic",
            )),
        },
    ]
}

#[tokio::test]
async fn a_union_member_keyed_by_its_json_name_is_served_and_reported_under_that_key() {
    let emulator = Emulator::new();
    let interface_arn = minted_interface(&emulator, "uwk-shared-nic").await;

    for WriteCase {
        case,
        uri,
        body,
        resource,
        reader,
        configuration_key,
        nested,
    } in write_cases(&interface_arn)
    {
        let (status, code, created) = emulator.send("POST", uri, Some(body)).await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: a body keyed by @jsonName is served, got {status} {code:?}: {created}"
        );

        let configuration = &created[resource]["configuration"];
        assert_eq!(
            sole_key(configuration),
            configuration_key,
            "case {case:?}: the answered configuration is keyed by its @jsonName, got \
             {configuration}"
        );
        if let Some((path, key)) = nested {
            let mut nested_value = configuration;
            for segment in path {
                nested_value = &nested_value[*segment];
            }
            assert_eq!(
                sole_key(nested_value),
                key,
                "case {case:?}: the nested union at {path:?} is keyed by its @jsonName, got \
                 {nested_value}"
            );
        }

        // ROUND TRIP: the record the create stored reports the same union, under the same
        // key, when it is read back through the resource's own reader.
        let arn = created[resource]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created resource carries its ARN"))
            .to_string();
        let (read_status, read_code, read) = emulator
            .send("GET", &format!("{reader}{arn}"), None)
            .await;
        assert_eq!(
            (read_status, read_code.as_deref()),
            (200, None),
            "case {case:?}: the reader answers the stored record, got {read_status} \
             {read_code:?}: {read}"
        );
        assert_eq!(
            &read[resource]["configuration"], configuration,
            "case {case:?}: the reader reports the configuration the create answered, got {read}"
        );
    }
}

#[tokio::test]
async fn a_union_member_keyed_only_by_its_smithy_member_name_names_no_member() {
    let emulator = Emulator::new();

    // The SAME configuration as the first write case, keyed by the Smithy member names
    // (`Standard`, `Public`, `Rtp`) instead of the `@jsonName`s. None of those keys names a
    // member the codec knows, so each is skipped as an unknown member and the union is empty.
    let body = json!({
        "configuration": {
            "Standard": {
                "name": "uwk-src-member-name",
                "SourceNetworkingConfiguration": {
                    "Public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] }
                },
                "ProtocolConfiguration": {
                    "Rtp": { "destinationIngestPort": 5000,
                        "forwardErrorCorrectionState": "DISABLED" }
                },
            }
        }
    });
    let (status, code, answered) = emulator
        .send("POST", "/v1/sourceEndpoint", Some(body))
        .await;
    assert_eq!(
        status, 400,
        "a configuration keyed only by the Smithy member name names no member, so the register \
         is refused, got {status} {code:?}: {answered}"
    );
    assert!(
        answered.get("sourceEndpoint").is_none(),
        "the refusal reports no source endpoint, got {answered}"
    );

    // And nothing was registered: the listing that would report it is empty.
    let (list_status, _, listed) = emulator
        .send(
            "POST",
            "/v1/sourceEndpoints",
            Some(json!({ "filters": [{ "nameContains": ["uwk-src-member-name"] }] })),
        )
        .await;
    assert_eq!(
        (list_status, listed["sourceEndpoints"].as_array().map(Vec::len)),
        (200, Some(0)),
        "the refused register stored nothing, got {list_status}: {listed}"
    );
}

/// One listing under test: its path, the output member its page is reported under, a filter
/// entry (keyed by `@jsonName`) that must match the resource minted for it, and a filter entry
/// of a DIFFERENT member of the same union that must match it too.
struct ListingCase {
    case: &'static str,
    path: &'static str,
    page: &'static str,
    matching: Value,
    matching_other_member: Value,
    /// A filter entry of the same union that matches nothing in the store.
    matching_nothing: Value,
}

#[tokio::test]
async fn a_filter_union_member_keyed_by_its_json_name_selects_on_that_member() {
    let emulator = Emulator::new();
    let region = crate::flow_lifecycle::REGION;
    let interface_arn = minted_interface(&emulator, "uwk-filter-nic").await;

    // One resource per listing, each named so a `nameContains` fragment picks it out.
    let (register_status, _, _) = emulator
        .send(
            "POST",
            "/v1/sourceEndpoint",
            Some(json!({
                "configuration": { "standard": {
                    "name": "uwk-filter-src",
                    "sourceNetworkingConfiguration": {
                        "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] }
                    },
                    "protocolConfiguration": { "rtp": { "destinationIngestPort": 5000,
                        "forwardErrorCorrectionState": "DISABLED" } },
                }}
            })),
        )
        .await;
    assert_eq!(register_status, 201, "the filtered source endpoint registers");
    let (register_status, _, _) = emulator
        .send(
            "POST",
            "/v1/destinationEndpoint",
            Some(json!({
                "configuration": { "standard": {
                    "name": "uwk-filter-dst",
                    "destinationNetworkingConfiguration": {
                        "public": { "destinationAllowRules": [{ "cidr": "192.0.2.0/24" }] }
                    },
                    "protocolConfiguration": { "rtp": { "destinationAddress": "192.0.2.10",
                        "destinationIngestPort": 1024,
                        "forwardErrorCorrectionState": "DISABLED" } },
                }}
            })),
        )
        .await;
    assert_eq!(
        register_status, 201,
        "the filtered destination endpoint registers"
    );
    let (create_status, _, _) = emulator
        .send(
            "POST",
            "/v1/routerInput",
            Some(json!({
                "name": "uwk-filter-in",
                "configuration": { "standard": {
                    "networkInterfaceArn": &interface_arn,
                    "protocolConfiguration": { "rtp": { "port": 5000 } },
                }},
                "maximumBitrate": 20_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "INPUT_20",
            })),
        )
        .await;
    assert_eq!(create_status, 201, "the filtered router input is created");
    let (create_status, _, _) = emulator
        .send(
            "POST",
            "/v1/routerOutput",
            Some(json!({
                "name": "uwk-filter-out",
                "configuration": { "standard": {
                    "networkInterfaceArn": &interface_arn,
                    "protocolConfiguration": { "rtp": { "destinationAddress": "198.51.100.10",
                        "destinationPort": 5004 } },
                }},
                "maximumBitrate": 20_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "OUTPUT_20",
            })),
        )
        .await;
    assert_eq!(create_status, 201, "the filtered router output is created");

    let cases = vec![
        ListingCase {
            case: "ListSourceEndpoints",
            path: "/v1/sourceEndpoints",
            page: "sourceEndpoints",
            matching: json!([{ "nameContains": ["uwk-filter-src"] }]),
            matching_other_member: json!([{ "sourceTypes": ["STANDARD"] }]),
            matching_nothing: json!([{ "nameContains": ["no-such-name"] }]),
        },
        ListingCase {
            case: "ListDestinationEndpoints",
            path: "/v1/destinationEndpoints",
            page: "destinationEndpoints",
            matching: json!([{ "nameContains": ["uwk-filter-dst"] }]),
            matching_other_member: json!([{ "destinationTypes": ["STANDARD"] }]),
            matching_nothing: json!([{ "destinationTypes": ["ROUTER_INPUT"] }]),
        },
        ListingCase {
            case: "ListRouterInputs",
            path: "/v1/routerInputs",
            page: "routerInputs",
            matching: json!([{ "nameContains": ["uwk-filter-in"] }]),
            matching_other_member: json!([{ "regionNames": [region] }]),
            matching_nothing: json!([{ "nameContains": ["no-such-name"] }]),
        },
        ListingCase {
            case: "ListRouterOutputs",
            path: "/v1/routerOutputs",
            page: "routerOutputs",
            matching: json!([{ "nameContains": ["uwk-filter-out"] }]),
            matching_other_member: json!([{ "routingScopes": ["REGIONAL"] }]),
            matching_nothing: json!([{ "outputTypes": ["MEDIALIVE_INPUT"] }]),
        },
        ListingCase {
            case: "ListRouterNetworkInterfaces",
            path: "/v1/routerNetworkInterfaces",
            page: "routerNetworkInterfaces",
            matching: json!([{ "nameContains": ["uwk-filter-nic"] }]),
            matching_other_member: json!([{ "networkInterfaceTypes": ["PUBLIC"] }]),
            matching_nothing: json!([{ "networkInterfaceTypes": ["VPC"] }]),
        },
    ];

    for ListingCase {
        case,
        path,
        page,
        matching,
        matching_other_member,
        matching_nothing,
    } in cases
    {
        for (member_case, filters) in [
            ("nameContains", matching),
            ("another member of the same union", matching_other_member),
        ] {
            let (status, code, listed) = emulator
                .send("POST", path, Some(json!({ "filters": filters })))
                .await;
            assert_eq!(
                (status, code.as_deref()),
                (200, None),
                "case {case:?} with {member_case}: a filter keyed by @jsonName is served, got \
                 {status} {code:?}: {listed}"
            );
            let count = listed[page].as_array().map(Vec::len).unwrap_or_default();
            assert!(
                count >= 1,
                "case {case:?} with {member_case}: the filter selects the resource it names, \
                 got {count} entries: {listed}"
            );
        }

        // A filter that matches nothing is an ordinary EMPTY PAGE, not a refusal, and the
        // `@required` page member is still serialized.
        let (status, code, listed) = emulator
            .send("POST", path, Some(json!({ "filters": matching_nothing })))
            .await;
        assert_eq!(
            (status, code.as_deref(), listed[page].as_array().map(Vec::len)),
            (200, None, Some(0)),
            "case {case:?}: a filter that matches nothing answers an empty page, got {status} \
             {code:?}: {listed}"
        );
    }
}

/// One `@range`-constrained numeric member of a STANDARD endpoint protocol configuration.
///
/// `member` is the member as the MODEL names it (which is how the refusal names it) and
/// `json_member` is the key it occupies on the wire. `min`/`max` are the inclusive bounds the
/// model declares for it, which each member's own documentation repeats as "The valid range is
/// <min> to <max>":
/// `smithy_query(query="shape",shape="RtpStandardSourceEndpointConfiguration,RistStandardSourceEndpointConfiguration,SrtListenerStandardSourceEndpointConfiguration,SrtCallerStandardSourceEndpointConfiguration,RtpStandardDestinationEndpointConfiguration,RistStandardDestinationEndpointConfiguration,SrtListenerStandardDestinationEndpointConfiguration,SrtCallerStandardDestinationEndpointConfiguration",model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json")`.
struct RangeCase {
    /// `true` for a source endpoint's configuration, `false` for a destination endpoint's.
    source_side: bool,
    protocol: &'static str,
    member: &'static str,
    json_member: &'static str,
    min: i64,
    max: i64,
    /// `true` for a member carrying a RIST port, whose admissible values the protocol's own
    /// port-pair rule narrows to the EVEN ones inside the range (see
    /// `tests/all/rist_port_pair_rule.rs`), so the bound this suite drives as accepted is the
    /// nearest even value inside it.
    even_only: bool,
}

/// The largest and the smallest value of `case`'s range that `case`'s member admits: the
/// published bounds, moved inwards to the nearest even value for a member that takes only an
/// even one.
fn admitted_bounds(case: &RangeCase) -> (i64, i64) {
    if !case.even_only {
        return (case.min, case.max);
    }
    (
        case.min + case.min.rem_euclid(2),
        case.max - case.max.rem_euclid(2),
    )
}

/// Every such member, both sides and all four protocols.
const RANGE_CASES: &[RangeCase] = &[
    RangeCase { source_side: true, protocol: "rtp", member: "DestinationIngestPort",
        json_member: "destinationIngestPort", min: 3000, max: 30000, even_only: false },
    RangeCase { source_side: true, protocol: "rist", member: "DestinationIngestPort",
        json_member: "destinationIngestPort", min: 3000, max: 30000, even_only: true },
    RangeCase { source_side: true, protocol: "rist", member: "RecoveryLatencyMilliseconds",
        json_member: "recoveryLatencyMilliseconds", min: 10, max: 10000, even_only: false },
    RangeCase { source_side: true, protocol: "srtListener", member: "SourceListenerPort",
        json_member: "sourceListenerPort", min: 1024, max: 65535, even_only: false },
    RangeCase { source_side: true, protocol: "srtListener", member: "MinimumLatencyMilliseconds",
        json_member: "minimumLatencyMilliseconds", min: 10, max: 10000, even_only: false },
    RangeCase { source_side: true, protocol: "srtCaller", member: "DestinationIngestPort",
        json_member: "destinationIngestPort", min: 3000, max: 30000, even_only: false },
    RangeCase { source_side: true, protocol: "srtCaller", member: "MinimumLatencyMilliseconds",
        json_member: "minimumLatencyMilliseconds", min: 10, max: 10000, even_only: false },
    RangeCase { source_side: false, protocol: "rtp", member: "DestinationIngestPort",
        json_member: "destinationIngestPort", min: 1024, max: 65531, even_only: false },
    RangeCase { source_side: false, protocol: "rist", member: "DestinationIngestPort",
        json_member: "destinationIngestPort", min: 1024, max: 65531, even_only: true },
    RangeCase { source_side: false, protocol: "srtListener", member: "DestinationIngestPort",
        json_member: "destinationIngestPort", min: 0, max: 65531, even_only: false },
    RangeCase { source_side: false, protocol: "srtListener", member: "MinimumLatencyMilliseconds",
        json_member: "minimumLatencyMilliseconds", min: 10, max: 10000, even_only: false },
    RangeCase { source_side: false, protocol: "srtCaller", member: "SourceListenerPort",
        json_member: "sourceListenerPort", min: 3000, max: 30000, even_only: false },
    RangeCase { source_side: false, protocol: "srtCaller", member: "MinimumLatencyMilliseconds",
        json_member: "minimumLatencyMilliseconds", min: 10, max: 10000, even_only: false },
];

/// The protocol configuration `protocol` takes on `source_side`, with every member inside its
/// modelled range, which `json_member` is then set to `value` in.
fn protocol_configuration(
    source_side: bool,
    protocol: &str,
    json_member: &str,
    value: i64,
) -> Value {
    let mut settings = match (source_side, protocol) {
        (true, "rtp") => json!({
            "destinationIngestPort": 5000, "forwardErrorCorrectionState": "DISABLED" }),
        (true, "rist") => json!({
            "destinationIngestPort": 5000, "recoveryLatencyMilliseconds": 100 }),
        (true, "srtListener") => json!({
            "sourceListenerPort": 5000, "sourceAddress": "198.51.100.7",
            "minimumLatencyMilliseconds": 120 }),
        (true, "srtCaller") => json!({
            "destinationIngestPort": 5000, "minimumLatencyMilliseconds": 120 }),
        (false, "rtp") => json!({
            "destinationAddress": "192.0.2.10", "destinationIngestPort": 5000,
            "forwardErrorCorrectionState": "DISABLED" }),
        (false, "rist") => json!({
            "destinationAddress": "192.0.2.10", "destinationIngestPort": 5000 }),
        (false, "srtListener") => json!({
            "destinationAddress": "192.0.2.10", "destinationIngestPort": 5000,
            "minimumLatencyMilliseconds": 120 }),
        (false, "srtCaller") => json!({
            "sourceListenerPort": 5000, "minimumLatencyMilliseconds": 120 }),
        _ => panic!("no such protocol configuration: {protocol}"),
    };
    settings[json_member] = json!(value);
    json!({ protocol: settings })
}

/// The register request `case` is driven with, carrying `value` in its range-constrained
/// member.
fn range_body(case: &RangeCase, name: &str, value: i64) -> Value {
    let protocol_configuration =
        protocol_configuration(case.source_side, case.protocol, case.json_member, value);
    if case.source_side {
        json!({ "configuration": { "standard": {
            "name": name,
            "sourceNetworkingConfiguration": {
                "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] } },
            "protocolConfiguration": protocol_configuration,
        }}})
    } else {
        json!({ "configuration": { "standard": {
            "name": name,
            "destinationNetworkingConfiguration": {
                "public": { "destinationAllowRules": [{ "cidr": "192.0.2.0/24" }] } },
            "protocolConfiguration": protocol_configuration,
        }}})
    }
}

#[tokio::test]
async fn a_protocol_setting_outside_its_modelled_range_is_refused_naming_both_bounds() {
    let emulator = Emulator::new();

    for (index, case) in RANGE_CASES.iter().enumerate() {
        let side = if case.source_side {
            "/v1/sourceEndpoint"
        } else {
            "/v1/destinationEndpoint"
        };
        let label = format!(
            "{} {}.{}",
            if case.source_side { "source" } else { "destination" },
            case.protocol,
            case.member
        );

        // Both published bounds are INSIDE the range, so each is accepted — moved to the
        // nearest value the member itself admits for a RIST port ([`admitted_bounds`]).
        let (admitted_min, admitted_max) = admitted_bounds(case);
        for (bound, value) in [
            ("the published minimum", admitted_min),
            ("the published maximum", admitted_max),
        ] {
            let name = format!(
                "uwk-range-{index}-{}",
                if value == admitted_min { "min" } else { "max" }
            );
            let (status, code, answered) = emulator
                .send("POST", side, Some(range_body(case, &name, value)))
                .await;
            assert_eq!(
                (status, code.as_deref()),
                (201, None),
                "case {label:?} at {bound} ({value}): accepted, got {status} {code:?}: {answered}"
            );
        }

        // One value past each bound is refused, in the service's own validation envelope,
        // naming the member and both modelled bounds.
        let expected = format!(
            "Validation failed:\n{} must be between {} and {}.",
            case.member, case.min, case.max
        );
        for (bound, value) in [
            ("one below the published minimum", case.min - 1),
            ("one above the published maximum", case.max + 1),
        ] {
            let name = format!("uwk-range-{index}-outside");
            let (status, code, answered) = emulator
                .send("POST", side, Some(range_body(case, &name, value)))
                .await;
            assert_eq!(
                (status, code.as_deref(), answered["message"].as_str()),
                (400, Some("BadRequestException"), Some(expected.as_str())),
                "case {label:?} at {bound} ({value}): refused naming both bounds, got {status} \
                 {code:?}: {answered}"
            );
        }
    }
}
