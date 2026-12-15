// SPDX-License-Identifier: CC0-1.0

//! MediaConnect's own ARN validation, end to end over HTTP: a value that is not an ARN of the
//! kind the member it arrived in names is refused as a SEMANTIC error about that ARN, never as
//! a member that failed this service's `@pattern`.
//!
//! The rule the cases below pin: such a request is refused with `BadRequestException` (HTTP
//! 400) — "thrown if the request contains a semantic error. The precise meaning depends on the
//! API, and is documented in the error message" — whose message is this service's
//! semantic-refusal envelope and the fixed detail `Invalid ARN: `, followed by the value
//! exactly as the request sent it. The service's own pattern never appears in a response body,
//! and the refusal has no effect: nothing is created, and the resource the request addressed
//! is left as it was.
//!
//! The rows differ along what the rule generalises over: which operation was addressed, which
//! ARN-typed member carried the value (an `@httpLabel`, a body member, a member inside a union
//! a configuration selects, and a list element bound to the query string), and HOW the value
//! fails to be that ARN — not an ARN at all, an ARN of another resource type, another service,
//! a resource id of the wrong shape, and an otherwise valid ARN with a suffix.
//!
//! Every case drives the real request path through the harness `crate::flow_lifecycle`, so
//! what it asserts is what a MediaConnect client sees on the wire.

use serde_json::{json, Value};

use crate::flow_lifecycle::Emulator;
use crate::router_input_restart::union;
use crate::router_outputs::minted_network_interface;

/// A router output ARN of the modelled form, so a case about the INPUT member is refused for
/// the input rather than for the output it also names.
const ROUTER_OUTPUT_ARN: &str =
    "arn:aws:mediaconnect:us-east-1:000000000000:routerOutput:000000000001";

/// The whole message a value that is no such ARN is refused with: the semantic-refusal
/// envelope, then the fixed detail and the value as the request sent it.
///
/// Spelled out here rather than taken from the crate, so a change to the wording the service
/// emits fails these cases instead of travelling with them.
fn invalid_arn_refusal(arn: &str) -> String {
    format!("Bad request: Invalid ARN: {arn}")
}

/// The ways a value can fail to be the ARN its member names, each paired with nothing else:
/// the value is echoed back in the refusal, so the row IS its own expectation.
///
/// `resource` is the resource type segment the member's own pattern requires
/// (`routerInput`, `routerOutput`, …), so one table covers every ARN-typed member: the rows
/// are built from it rather than written out per member.
fn malformed_arns(resource: &str) -> Vec<(String, String)> {
    vec![
        ("not an ARN at all".to_string(), "no-such-thing".to_string()),
        (
            "an ARN of another resource type of this service".to_string(),
            "arn:aws:mediaconnect:us-east-1:000000000000:flow:1-0000beef:f".to_string(),
        ),
        (
            "an ARN of another service".to_string(),
            "arn:aws:medialive:us-east-1:000000000000:channel:1234567".to_string(),
        ),
        (
            "an account id that is not twelve digits".to_string(),
            format!("arn:aws:mediaconnect:us-east-1:12345:{resource}:000000000001"),
        ),
        (
            "a resource id outside the id class".to_string(),
            format!("arn:aws:mediaconnect:us-east-1:000000000000:{resource}:00000000000A"),
        ),
        (
            "an ARN of the right form with a suffix".to_string(),
            format!(
                "arn:aws:mediaconnect:us-east-1:000000000000:{resource}:000000000001-does-not-exist"
            ),
        ),
    ]
}

/// Assert one refusal states MediaConnect's ARN validation for `arn` and nothing else.
fn assert_invalid_arn(case: &str, arn: &str, status: u16, code: Option<&str>, body: &Value) {
    assert_eq!(
        (status, code),
        (400, Some("BadRequestException")),
        "case {case:?}: a value that is no such ARN is a semantic refusal, got {status} \
         {code:?} with {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(invalid_arn_refusal(arn).as_str()),
        "case {case:?}: the refusal names the ARN the request carried, got {body}"
    );
}

/// TakeRouterInput's `RouterInputArn` — the member the recorded behaviour was observed on:
/// a value that is no router input ARN is MediaConnect's ARN refusal, and the targeted router
/// output is left UNROUTED with no `RoutedInputArn`, so a real router input still routes it.
#[tokio::test]
async fn take_router_input_refuses_a_value_that_is_no_router_input_arn() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-invalid-arn").await;
    let (_, _, created) = emulator
        .send(
            "POST",
            "/v1/routerOutput",
            Some(json!({
                "name": "out-invalid-arn",
                "configuration": {
                    "standard": {
                        "networkInterfaceArn": interface_arn,
                        "protocolConfiguration": {
                            "rtp": { "destinationAddress": "10.0.0.7", "destinationPort": 5100 }
                        },
                    }
                },
                "maximumBitrate": 10_000_000_i64,
                "routingScope": "REGIONAL",
                "tier": "OUTPUT_20",
            })),
        )
        .await;
    let output_arn = created["routerOutput"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the created router output carries its ARN: {created}"))
        .to_string();

    for (case, arn) in malformed_arns("routerInput") {
        let (status, code, body) = emulator
            .send(
                "PUT",
                &format!("/v1/routerOutput/takeRouterInput/{output_arn}"),
                Some(json!({ "routerInputArn": arn })),
            )
            .await;
        assert_invalid_arn(&case, &arn, status, code.as_deref(), &body);

        // The call had no effect: the output still carries no association at all.
        let (_, _, read_back) = emulator
            .send("GET", &format!("/v1/routerOutput/{output_arn}"), None)
            .await;
        let output = &read_back["routerOutput"];
        assert_eq!(
            (
                output["routedState"].as_str(),
                output.get("routedInputArn").and_then(Value::as_str),
            ),
            (Some("UNROUTED"), None),
            "case {case:?}: the refused take left the output unrouted, got {read_back}"
        );
    }
}

/// The same rule wherever an ARN-typed member sits: an `@httpLabel` that addresses the
/// resource, a body member of a create, a member inside the union a configuration selects, and
/// a list element bound to the query string.
///
/// Each row names the operation, the request that carries the value, and the resource type the
/// member's own pattern requires, so the table spans the ARN-typed members of this service
/// rather than one of them.
#[tokio::test]
async fn every_arn_typed_member_is_refused_by_the_same_arn_validation() {
    let emulator = Emulator::new();

    for (case, arn) in malformed_arns("routerInput") {
        // An `@httpLabel`: GetRouterInput addresses the input by its ARN.
        let (status, code, body) = emulator
            .send("GET", &format!("/v1/routerInput/{arn}"), None)
            .await;
        assert_invalid_arn(
            &format!("GetRouterInput label: {case}"),
            &arn,
            status,
            code.as_deref(),
            &body,
        );

        // A list element bound to the query string: BatchGetRouterInput reads its `Arns` from
        // `arns`, one parameter per ARN.
        let (status, code, body) = emulator
            .send("GET", &format!("/v1/routerInputs?arns={arn}"), None)
            .await;
        assert_invalid_arn(
            &format!("BatchGetRouterInput element: {case}"),
            &arn,
            status,
            code.as_deref(),
            &body,
        );

        // A member inside the union a configuration selects: a ROUTER INPUT destination
        // endpoint names "the ARN of the router input that the destination endpoint
        // represents".
        let (status, code, body) = emulator
            .send(
                "POST",
                "/v1/destinationEndpoint",
                Some(json!({
                    "configuration": union(
                        "RouterInput",
                        "routerInput",
                        json!({ "routerInputArn": arn }),
                    ),
                })),
            )
            .await;
        assert_invalid_arn(
            &format!("RegisterDestinationEndpoint configuration: {case}"),
            &arn,
            status,
            code.as_deref(),
            &body,
        );
    }

    for (case, arn) in malformed_arns("routerNetworkInterface") {
        // A body member of a create: a STANDARD router output ingests on the router network
        // interface its configuration names.
        let (status, code, body) = emulator
            .send(
                "POST",
                "/v1/routerOutput",
                Some(json!({
                    "name": "out-unresolvable-interface",
                    "configuration": {
                        "standard": {
                            "networkInterfaceArn": arn,
                            "protocolConfiguration": {
                                "rtp": {
                                    "destinationAddress": "10.0.0.7",
                                    "destinationPort": 5100,
                                }
                            },
                        }
                    },
                    "maximumBitrate": 10_000_000_i64,
                    "routingScope": "REGIONAL",
                    "tier": "OUTPUT_20",
                })),
            )
            .await;
        assert_invalid_arn(
            &format!("CreateRouterOutput configuration: {case}"),
            &arn,
            status,
            code.as_deref(),
            &body,
        );
    }
}

/// An ARN the member's own pattern ADMITS is a different thing: it names a resource of the
/// kind the member is for, so the store resolves it — and a request naming one the account
/// does not hold is the modelled not-found rather than an invalid ARN.
///
/// This is the boundary the rule above stops at, pinned so the ARN refusal cannot swallow it.
#[tokio::test]
async fn an_arn_of_the_modelled_form_still_resolves_against_the_store() {
    let emulator = Emulator::new();
    let unknown_input = "arn:aws:mediaconnect:us-east-1:000000000000:routerInput:ffffffffffff";

    let (status, code, body) = emulator
        .send("GET", &format!("/v1/routerInput/{unknown_input}"), None)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (404, Some("NotFoundException")),
        "an ARN of the modelled form that names nothing is a not-found, got {status} \
         {code:?} with {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(format!("Not found: {unknown_input}").as_str()),
        "the not-found names the identifier the request carried, got {body}"
    );

    let (status, code, body) = emulator
        .send(
            "PUT",
            &format!("/v1/routerOutput/takeRouterInput/{ROUTER_OUTPUT_ARN}"),
            Some(json!({ "routerInputArn": unknown_input })),
        )
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (404, Some("NotFoundException")),
        "a take naming resources of the modelled form that the store does not hold is a \
         not-found, got {status} {code:?} with {body}"
    );
}
