// SPDX-License-Identifier: CC0-1.0

//! A union-typed member the request selected no SINGLE member of, end to end over HTTP.
//!
//! The rule the rows below pin: every request this service refuses before a handler runs is
//! refused with an error code the operation it addressed MODELS — `BadRequestException`
//! (HTTP 400) in the service's `Validation failed:` envelope — and a body that selects no one
//! member of a union-typed member is such a refusal, stating the arity rule a Smithy union
//! carries ("exactly one member"). MediaConnect declares no `ValidationException` on any
//! operation (`smithy_query(query="operation",operation="RegisterSourceEndpoint,\
//! RegisterDestinationEndpoint,CreateRouterOutput",\
//! model_path="services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/\
//! com-amazonaws-mediaconnect-mediaconnect.json")` lists BadRequestException, ConflictException,
//! ForbiddenException, the per-resource quota error, TooManyRequestsException and the two
//! server errors), so a client branching on the modelled errors of the call it made cannot
//! recognise one.
//!
//! The rows span what the rule generalises over rather than one recorded request: both union
//! FAMILIES of this service (the `*Configuration` unions on the write paths and the `*Filter`
//! unions on the paginated listings), eight operations, a union at the top of a request body
//! and one nested two levels down, a union inside a LIST element, and all three ways a body
//! can select no single member — an object with no key at all, an object keyed only by names
//! that name no member of the union (the Smithy member names, which are not wire keys), and
//! an object keying two members at once.
//!
//! Two controls keep the rule from being read as "refuse everything": a body that keys
//! exactly one member is still served, and a required member left out keeps the
//! absent-member sentence rather than the arity one — the two refusals share one envelope and
//! one error code but say different things.
//!
//! One model-derived pair of rows sits beside them: the unions with a wire layer
//! (`ops::types::wire_unions::UNION_SHAPE_NAMES`) are exactly the unions this model declares,
//! and no member of any shape in this model writes the path segment a union writes — which is
//! what keeps a union's refusal apart from one naming an absent structure member.
//!
//! Every call travels the whole request path through the harness
//! [`crate::flow_lifecycle::Emulator`], so what is asserted is what an AWS SDK client would
//! see. Nothing here waits on a clock.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_mediaconnect_mediaconnect::ops::types::wire_unions::{
    union_arity_path_segment, union_of_path_segment, UNION_SHAPE_NAMES,
};

use crate::flow_lifecycle::Emulator;
use crate::required_query_parameters::missing_member_clause;

/// This service's Smithy model, so the catalogue row below is checked against the model
/// itself rather than against a copy of it that can drift.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json"
));

/// A router output ARN of the form this service mints, addressing nothing any store holds:
/// the refusals under test are raised while the body is being READ, so what an ARN addresses
/// never decides the answer. Shaped to satisfy `RouterOutputArn`'s modelled `@pattern`, so a
/// row cannot pass for the wrong reason.
const ROUTER_OUTPUT_ARN: &str =
    "arn:aws:mediaconnect:us-east-1:123456789012:routerOutput:aaaaaaaaaaaa";

/// A router input ARN of that same form. See [`ROUTER_OUTPUT_ARN`].
const ROUTER_INPUT_ARN: &str = "arn:aws:mediaconnect:us-east-1:123456789012:routerInput:bbbbbbbbbbbb";

/// A router network interface ARN of that same form. See [`ROUTER_OUTPUT_ARN`].
const NETWORK_INTERFACE_ARN: &str =
    "arn:aws:mediaconnect:us-east-1:123456789012:routerNetworkInterface:cccccccccccc";

/// A fully populated STANDARD source endpoint configuration, keyed by the `@jsonName` of
/// every member — the value `SourceEndpointConfiguration$Standard` takes.
fn standard_source_configuration() -> Value {
    json!({
        "name": "uma-src-standard",
        "sourceNetworkingConfiguration": {
            "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] }
        },
        "protocolConfiguration": {
            "rtp": { "destinationIngestPort": 5000, "forwardErrorCorrectionState": "DISABLED" }
        },
    })
}

/// A fully populated STANDARD destination endpoint configuration — the value
/// `DestinationEndpointConfiguration$Standard` takes.
fn standard_destination_configuration() -> Value {
    json!({
        "name": "uma-dst-standard",
        "destinationNetworkingConfiguration": {
            "public": { "destinationAllowRules": [{ "cidr": "192.0.2.0/24" }] }
        },
        "protocolConfiguration": {
            "rist": { "destinationAddress": "192.0.2.10", "destinationIngestPort": 6000 }
        },
    })
}

/// A fully populated STANDARD router output configuration — the value
/// `RouterOutputConfiguration$Standard` takes.
fn standard_router_output_configuration() -> Value {
    json!({
        "networkInterfaceArn": NETWORK_INTERFACE_ARN,
        "protocolConfiguration": {
            "rtp": { "destinationAddress": "198.51.100.10", "destinationPort": 5004 }
        },
    })
}

/// A CreateRouterOutput body carrying `configuration`, with every other required member of
/// the request present, so the union is the only thing a row varies.
fn router_output_body(name: &str, configuration: Value) -> Value {
    json!({
        "name": name,
        "configuration": configuration,
        "maximumBitrate": 10_000_000i64,
        "routingScope": "REGIONAL",
        "tier": "OUTPUT_20",
    })
}

/// A CreateRouterInput body carrying `configuration`. See [`router_output_body`].
fn router_input_body(name: &str, configuration: Value) -> Value {
    json!({
        "name": name,
        "configuration": configuration,
        "maximumBitrate": 10_000_000i64,
        "routingScope": "REGIONAL",
        "tier": "INPUT_20",
    })
}

/// One request whose body selects no single member of a union, and the union it broke the
/// arity rule on.
struct ArityCase {
    case: &'static str,
    /// The operation's URI; every operation here is a `POST`.
    uri: &'static str,
    body: Value,
    /// The Smithy name of the union the refusal must name.
    union: &'static str,
}

/// Every row of the class: five operations, both union families, the three ways to select no
/// single member, and a union nested inside a structure as well as inside a list element.
fn arity_cases() -> Vec<ArityCase> {
    vec![
        ArityCase {
            case: "RegisterSourceEndpoint, a configuration object with no key at all",
            uri: "/v1/sourceEndpoint",
            body: json!({ "configuration": {} }),
            union: "SourceEndpointConfiguration",
        },
        ArityCase {
            case: "RegisterSourceEndpoint, a configuration keyed only by the Smithy member name",
            uri: "/v1/sourceEndpoint",
            body: json!({ "configuration": { "Standard": standard_source_configuration() } }),
            union: "SourceEndpointConfiguration",
        },
        ArityCase {
            case: "RegisterSourceEndpoint, two members of the configuration keyed at once",
            uri: "/v1/sourceEndpoint",
            body: json!({
                "configuration": {
                    "standard": standard_source_configuration(),
                    "routerOutput": { "routerOutputArn": ROUTER_OUTPUT_ARN },
                }
            }),
            union: "SourceEndpointConfiguration",
        },
        ArityCase {
            case: "RegisterSourceEndpoint, the NESTED protocol configuration with no key at all",
            uri: "/v1/sourceEndpoint",
            body: json!({
                "configuration": {
                    "standard": {
                        "name": "uma-src-no-protocol",
                        "sourceNetworkingConfiguration": {
                            "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] }
                        },
                        "protocolConfiguration": {},
                    }
                }
            }),
            union: "StandardSourceEndpointProtocolConfiguration",
        },
        ArityCase {
            case: "RegisterSourceEndpoint, the NESTED networking configuration keyed twice",
            uri: "/v1/sourceEndpoint",
            body: json!({
                "configuration": {
                    "standard": {
                        "name": "uma-src-two-networks",
                        "sourceNetworkingConfiguration": {
                            "public": { "sourceAllowRules": [{ "cidr": "198.51.100.0/24" }] },
                            "vpc": {
                                "subnetId": "subnet-0123456789abcdef0",
                                "securityGroupIds": ["sg-0123456789abcdef0"],
                            },
                        },
                        "protocolConfiguration": {
                            "rtp": {
                                "destinationIngestPort": 5000,
                                "forwardErrorCorrectionState": "DISABLED",
                            }
                        },
                    }
                }
            }),
            union: "StandardSourceEndpointNetworkingConfiguration",
        },
        ArityCase {
            case: "RegisterDestinationEndpoint, a configuration object with no key at all",
            uri: "/v1/destinationEndpoint",
            body: json!({ "configuration": {} }),
            union: "DestinationEndpointConfiguration",
        },
        ArityCase {
            case: "RegisterDestinationEndpoint, two members of the configuration keyed at once",
            uri: "/v1/destinationEndpoint",
            body: json!({
                "configuration": {
                    "standard": standard_destination_configuration(),
                    "routerInput": { "routerInputArn": ROUTER_INPUT_ARN },
                }
            }),
            union: "DestinationEndpointConfiguration",
        },
        ArityCase {
            case: "CreateRouterOutput, a configuration object with no key at all",
            uri: "/v1/routerOutput",
            body: router_output_body("uma-out-empty", json!({})),
            union: "RouterOutputConfiguration",
        },
        ArityCase {
            case: "CreateRouterOutput, a configuration keyed only by the Smithy member name",
            uri: "/v1/routerOutput",
            body: router_output_body(
                "uma-out-member-name",
                json!({ "SourceEndpoint": {
                    "endpointLifecycleManagement": "UNMANAGED",
                    "destinationTransitEncryption": { "automatic": {} },
                }}),
            ),
            union: "RouterOutputConfiguration",
        },
        ArityCase {
            case: "CreateRouterOutput, two members of the configuration keyed at once",
            uri: "/v1/routerOutput",
            body: router_output_body(
                "uma-out-two-members",
                json!({
                    "standard": standard_router_output_configuration(),
                    "sourceEndpoint": {
                        "endpointLifecycleManagement": "UNMANAGED",
                        "destinationTransitEncryption": { "automatic": {} },
                    },
                }),
            ),
            union: "RouterOutputConfiguration",
        },
        ArityCase {
            case: "CreateRouterOutput, the NESTED transit encryption with no key at all",
            uri: "/v1/routerOutput",
            body: router_output_body(
                "uma-out-no-encryption",
                json!({ "sourceEndpoint": {
                    "endpointLifecycleManagement": "UNMANAGED",
                    "destinationTransitEncryption": {},
                }}),
            ),
            union: "EndpointEncryptionConfiguration",
        },
        ArityCase {
            case: "CreateRouterInput, a configuration object with no key at all",
            uri: "/v1/routerInput",
            body: router_input_body("uma-in-empty", json!({})),
            union: "RouterInputConfiguration",
        },
        ArityCase {
            case: "CreateRouterNetworkInterface, a configuration object with no key at all",
            uri: "/v1/routerNetworkInterface",
            body: json!({ "name": "uma-nic-empty", "configuration": {} }),
            union: "RouterNetworkInterfaceConfiguration",
        },
        ArityCase {
            case: "ListSourceEndpoints, a filter entry with no key at all",
            uri: "/v1/sourceEndpoints",
            body: json!({ "filters": [{}] }),
            union: "SourceEndpointFilter",
        },
        ArityCase {
            case: "ListSourceEndpoints, a filter entry keyed only by the Smithy member name",
            uri: "/v1/sourceEndpoints",
            body: json!({ "filters": [{ "NameContains": ["uma"] }] }),
            union: "SourceEndpointFilter",
        },
        ArityCase {
            case: "ListDestinationEndpoints, a filter entry keying two members at once",
            uri: "/v1/destinationEndpoints",
            body: json!({
                "filters": [{ "nameContains": ["uma"], "regionNames": ["us-east-1"] }]
            }),
            union: "DestinationEndpointFilter",
        },
        ArityCase {
            case: "ListRouterOutputs, a filter entry with no key at all",
            uri: "/v1/routerOutputs",
            body: json!({ "filters": [{ "nameContains": ["uma"] }, {}] }),
            union: "RouterOutputFilter",
        },
    ]
}

/// The whole `BadRequestException$Message` this service answers an arity refusal of `union`
/// with: its validation envelope, then the arity rule naming the union.
fn arity_message(union: &str) -> String {
    format!("Validation failed:\nExactly one member of {union} must be set.")
}

#[tokio::test]
async fn a_union_the_body_selects_no_single_member_of_is_refused_as_a_modelled_client_error() {
    let emulator = Emulator::new();

    for ArityCase {
        case,
        uri,
        body,
        union,
    } in arity_cases()
    {
        let expected = arity_message(union);
        let (status, code, answered) = emulator.send("POST", uri, Some(body)).await;
        assert_eq!(
            (status, code.as_deref(), answered["message"].as_str()),
            (400, Some("BadRequestException"), Some(expected.as_str())),
            "case {case:?}: refused with the operation's modelled client error stating the \
             arity rule, got {status} {code:?}: {answered}"
        );
    }
}

#[tokio::test]
async fn a_union_keyed_by_exactly_one_member_is_still_served() {
    let emulator = Emulator::new();

    // A write path: one member keyed by its `@jsonName` registers the endpoint.
    let (status, code, created) = emulator
        .send(
            "POST",
            "/v1/sourceEndpoint",
            Some(json!({ "configuration": { "standard": standard_source_configuration() } })),
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "case \"one member keyed\": the register is served, got {status} {code:?}: {created}"
    );

    // A listing: one filter entry keying one member answers the page rather than a refusal.
    let (list_status, list_code, listed) = emulator
        .send(
            "POST",
            "/v1/sourceEndpoints",
            Some(json!({ "filters": [{ "nameContains": ["uma-src-standard"] }] })),
        )
        .await;
    assert_eq!(
        (
            list_status,
            list_code.as_deref(),
            listed["sourceEndpoints"].as_array().map(Vec::len)
        ),
        (200, None, Some(1)),
        "case \"one filter member keyed\": the listing reports the registered endpoint, got \
         {list_status} {list_code:?}: {listed}"
    );
}

#[tokio::test]
async fn a_required_member_left_out_keeps_the_absent_member_sentence() {
    let emulator = Emulator::new();

    // `Name` is @required on CreateRouterNetworkInterface and the configuration below keys
    // exactly one member, so the only thing wrong with this request is the absent member —
    // which must still read as one, not as the arity rule.
    let (status, code, answered) = emulator
        .send(
            "POST",
            "/v1/routerNetworkInterface",
            Some(json!({
                "configuration": { "public": { "allowRules": [{ "cidr": "203.0.113.0/24" }] } }
            })),
        )
        .await;
    let expected = format!("Validation failed:\n{}", missing_member_clause("name"));
    assert_eq!(
        (status, code.as_deref(), answered["message"].as_str()),
        (400, Some("BadRequestException"), Some(expected.as_str())),
        "case \"absent required member\": refused naming the absent member, got {status} \
         {code:?}: {answered}"
    );
}

/// Every union shape this model declares, by its short name.
fn modelled_union_names(model: &Value) -> BTreeSet<String> {
    shape_entries(model)
        .filter(|(_, shape)| shape["type"].as_str() == Some("union"))
        .map(|(id, _)| short_name(id))
        .collect()
}

/// The `(shape id, shape)` pairs of the model's shape map.
fn shape_entries(model: &Value) -> impl Iterator<Item = (&str, &Value)> {
    model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .iter()
        .map(|(id, shape)| (id.as_str(), shape))
}

/// The part of a shape id after its namespace: `com.amazonaws.mediaconnect#Offering` ->
/// `Offering`.
fn short_name(shape_id: &str) -> String {
    shape_id
        .rsplit('#')
        .next()
        .unwrap_or(shape_id)
        .to_string()
}

/// A member name as a violation path spells it: lowerCamel, the way
/// `aws_smithy_schema_server::constraints::path::member` spells it.
fn member_path_segment(member: &str) -> String {
    let mut chars = member.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[test]
fn the_union_catalogue_is_the_models_own() {
    let model: Value = serde_json::from_str(MODEL).expect("the model parses");

    let declared = modelled_union_names(&model);
    let wired: BTreeSet<String> = UNION_SHAPE_NAMES.iter().map(ToString::to_string).collect();
    assert_eq!(
        wired, declared,
        "case \"the union catalogue\": the unions with a wire layer are exactly the unions \
         this model declares; only in the catalogue: {:?}, only in the model: {:?}",
        wired.difference(&declared).collect::<Vec<&String>>(),
        declared.difference(&wired).collect::<Vec<&String>>()
    );
}

#[test]
fn a_union_path_segment_is_no_member_of_this_model() {
    let model: Value = serde_json::from_str(MODEL).expect("the model parses");

    // A union names itself on the end of the refusal's path, and the segment it writes is
    // read back as that union.
    for union in UNION_SHAPE_NAMES {
        assert_eq!(
            union_of_path_segment(&union_arity_path_segment(union)),
            Some(*union),
            "case {union:?}: the segment a union writes names it back"
        );
    }

    // No member of ANY shape of this model writes a segment that reads as a union — which is
    // what keeps the two refusals apart. The model does name members after the union they
    // target (`RouterInput$MaintenanceSchedule`), so this is not idle: the segments differ,
    // not the names.
    let misread: Vec<String> = shape_entries(&model)
        .filter_map(|(id, shape)| shape["members"].as_object().map(|members| (id, members)))
        .flat_map(|(id, members)| {
            members
                .keys()
                .filter(|member| union_of_path_segment(&member_path_segment(member)).is_some())
                .map(move |member| format!("{}${member}", short_name(id)))
        })
        .collect();
    assert!(
        misread.is_empty(),
        "case \"no member reads as a union\": a member whose path segment reads as a union \
         would be refused with the arity sentence, found {misread:?}"
    );
}
