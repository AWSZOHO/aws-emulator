// SPDX-License-Identifier: CC0-1.0

//! A request that leaves a `@required` query-bound member out, end to end over HTTP, on EVERY
//! route of this service whose model binds one.
//!
//! RULE: a request whose method and path address a modelled route of this service IS that
//! operation's request, so a parameter the operation requires in the query string and the request
//! does not carry is a refusal of the REQUEST — the gateway in front of this service answering
//! HTTP 400 under its own error shape, naming every absent parameter by the name the request
//! carries it under — and never a report that the operation is not implemented. The REST router's
//! required-binding check exists to pick BETWEEN operations overloaded on one method + URI
//! template; where a method + URI template names exactly one operation it cannot un-name it.
//!
//! The rows are DERIVED FROM THIS SERVICE'S OWN MODEL rather than written out: the suite walks
//! the model for every operation whose input binds a `@required` member to the query string, so
//! the class is covered whole and an operation the model adds to it is covered the day it
//! arrives — which is what keeps the service's own layer
//! (`src/service/absent_required_query_parameter.rs`, whose rows this suite also asserts cover
//! that class) from drifting behind the model. They span what the rule generalises over: each
//! required parameter of a route absent on its own, all of them absent together, all of them
//! supplied, and the routes that address no operation at all.
//!
//! The negative rows matter as much: a request that addresses NO route of this service keeps the
//! framework's own routing answer, so the rule cannot turn every unrouted request into a 400.

use serde_json::Value;

use service_com_amazonaws_connect_amazonconnectservice::service::absent_required_query_parameter::COVERED_OPERATIONS;

use super::harness::Connect;

/// The published model snapshot this crate is generated from, embedded at compile time so the
/// rows are taken from the model rather than from a copy of it that can drift.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-connect-amazonconnectservice.json"
));

/// The operations this model binds a `@required` member to the query string on, as
/// `smithy_query(query="operation",operation="GetEffectiveHoursOfOperations")` reports them
/// (`FromDate` -> `fromDate`, `ToDate` -> `toDate`). Asserted to be among what the walk below
/// finds, so a walk that silently stopped finding routes cannot pass for a fix.
const KNOWN_OPERATIONS: &[&str] = &["GetEffectiveHoursOfOperations"];

/// The error shape the gateway in front of this service names when it refuses a request it will
/// not pass on, which this service's model declares nowhere.
const BAD_REQUEST: &str = "BadRequestException";

/// The fixed lead-in of the sentence that gateway states for a request parameter it required and
/// did not get.
const MISSING_PARAMETERS_PREFIX: &str = "Missing required request parameters: [";

/// What every `@httpLabel` segment of a derived route is filled with: the `8-4-4-4-12` hex form
/// this service's identifiers take, naming nothing any store holds. The refusal under test is
/// raised before any operation runs, so what a label addresses never decides the answer.
const LABEL: &str = "11111111-2222-3333-4444-555555555555";

/// What a row supplies for a required parameter it is not leaving out. Its form never decides the
/// answer either: the route resolves on the parameter's PRESENCE.
const PRESENT: &str = "2027-03-01";

/// One route of this service whose input binds a `@required` member to the query string, as this
/// model declares it.
#[derive(Debug)]
struct RequiredQueryRoute {
    /// The operation's shape name.
    operation: String,
    /// Its `@http` method.
    method: String,
    /// Its `@http` URI with every `@httpLabel` filled, and no query string.
    target: String,
    /// The wire name of each `@required` + `@httpQuery` member of its input.
    parameters: Vec<String>,
}

/// Every route of this model whose input binds a `@required` member to the query string, in
/// operation order.
///
/// Read off the model: an operation shape carrying `@http`, whose input declares a member with
/// BOTH `smithy.api#required` and `smithy.api#httpQuery`. Nothing about a route is written out
/// here, so a model that moves a route, renames a parameter or adds an operation to this class
/// moves the rows with it.
fn required_query_routes() -> Vec<RequiredQueryRoute> {
    let model: Value = serde_json::from_str(SNAPSHOT).expect("the model snapshot parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes")
        .clone();

    let mut routes: Vec<RequiredQueryRoute> = Vec::new();
    for (shape_id, shape) in &shapes {
        if shape["type"].as_str() != Some("operation") {
            continue;
        }
        let Some(http) = shape["traits"].get("smithy.api#http") else {
            continue;
        };
        let Some(input) = shape["input"]["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
        else {
            continue;
        };
        let mut parameters: Vec<String> = Vec::new();
        for (member_name, member) in input["members"].as_object().into_iter().flatten() {
            if member["traits"].get("smithy.api#required").is_none() {
                continue;
            }
            let Some(query) = member["traits"].get("smithy.api#httpQuery") else {
                continue;
            };
            // A `@httpQuery` trait carries the wire name; one with no value names the member
            // itself, which is how the router's own binding table reads it.
            parameters.push(query.as_str().unwrap_or(member_name.as_str()).to_string());
        }
        if parameters.is_empty() {
            continue;
        }
        routes.push(RequiredQueryRoute {
            operation: shape_id
                .rsplit('#')
                .next()
                .unwrap_or(shape_id.as_str())
                .to_string(),
            method: http["method"]
                .as_str()
                .expect("an @http trait states its method")
                .to_string(),
            target: with_labels_filled(http["uri"].as_str().expect("an @http trait states its uri")),
            parameters,
        });
    }
    routes.sort_by(|left, right| left.operation.cmp(&right.operation));
    routes
}

/// `uri_pattern` with every `{Label}` / `{Label+}` segment replaced by [`LABEL`], and any static
/// query literal of the pattern dropped — the request target a client sends for that route.
fn with_labels_filled(uri_pattern: &str) -> String {
    let path = uri_pattern.split('?').next().unwrap_or(uri_pattern);
    path.split('/')
        .map(|segment| {
            if segment.starts_with('{') && segment.ends_with('}') {
                LABEL
            } else {
                segment
            }
        })
        .collect::<Vec<&str>>()
        .join("/")
}

/// `target` with each of `supplied` on its query string.
fn with_parameters(target: &str, supplied: &[&String]) -> String {
    let mut uri = target.to_string();
    for parameter in supplied {
        uri.push(if uri.contains('?') { '&' } else { '?' });
        uri.push_str(parameter);
        uri.push('=');
        uri.push_str(PRESENT);
    }
    uri
}

/// The explanatory text of an answered error, under either spelling of the member this service's
/// shapes and the gateway in front of them use.
fn message_of(body: &Value) -> String {
    for key in ["message", "Message"] {
        if let Some(text) = body.get(key).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    String::new()
}

/// The sentence that gateway states for `parameters`.
fn missing_parameters(parameters: &[&String]) -> String {
    format!(
        "{MISSING_PARAMETERS_PREFIX}{}]",
        parameters
            .iter()
            .map(|parameter| parameter.as_str())
            .collect::<Vec<&str>>()
            .join(", ")
    )
}

/// The sentence the framework answers a claimed request that matched no entry in the service's
/// routing table with: the operation it names is the request's method and path.
fn unrouted(method: &str, path: &str) -> String {
    format!("operation {method} {path} is not implemented in this emulator")
}

/// RULE: every route this model binds a required query parameter on refuses a request that leaves
/// one out as a client error naming it, and serves the same route once every one of them is
/// supplied.
#[tokio::test]
async fn a_required_query_parameter_left_out_is_the_gateways_refusal() {
    let connect = Connect::new();
    let routes = required_query_routes();

    let found: Vec<&str> = routes
        .iter()
        .map(|route| route.operation.as_str())
        .collect();
    for operation in KNOWN_OPERATIONS {
        assert!(
            found.contains(operation),
            "case {operation:?}: the model walk finds every operation that binds a required \
             query parameter, found {found:?}"
        );
    }
    // The service's own layer holds one row per operation of that class, and nothing but: a
    // model that adds one to it fails HERE rather than answering a client "not implemented".
    assert_eq!(
        found, COVERED_OPERATIONS,
        "the service's absent-parameter layer covers exactly the operations this model binds a \
         required query parameter on, found {found:?} against {COVERED_OPERATIONS:?}"
    );

    for route in &routes {
        let case = format!("{} {} {}", route.operation, route.method, route.target);

        // (1) Each required parameter left out on its own, with every other one supplied: the
        // refusal names exactly the one the request did not carry.
        for absent in &route.parameters {
            let supplied: Vec<&String> = route
                .parameters
                .iter()
                .filter(|parameter| *parameter != absent)
                .collect();
            let uri = with_parameters(&route.target, &supplied);
            let answer = connect.send_answer(&route.method, &uri, None).await;
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, BAD_REQUEST),
                "case {case:?} without {absent:?}: expected the gateway's client error, got {} \
                 {} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            let stated = message_of(&answer.body);
            let expected = missing_parameters(&[absent]);
            assert_eq!(
                stated, expected,
                "case {case:?} without {absent:?}: expected {expected:?}, got {stated:?}"
            );
            // The gateway's own document carries that sentence alone: the shape it named travels
            // in the header, and the body names none.
            assert!(
                answer.body.get("__type").is_none(),
                "case {case:?} without {absent:?}: the gateway's document names no shape in the \
                 body, got {}",
                answer.body
            );
        }

        // (2) Every required parameter left out at once: each of them is named.
        let answer = connect.send_answer(&route.method, &route.target, None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, BAD_REQUEST),
            "case {case:?} with none of its parameters: expected the gateway's client error, got \
             {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        let stated = message_of(&answer.body);
        assert!(
            stated.starts_with(MISSING_PARAMETERS_PREFIX),
            "case {case:?} with none of its parameters: expected the gateway's sentence, got \
             {stated:?}"
        );
        for parameter in &route.parameters {
            assert!(
                stated.contains(parameter.as_str()),
                "case {case:?} with none of its parameters: expected {parameter:?} to be named, \
                 got {stated:?}"
            );
        }

        // (3) The SAME route with every required parameter supplied: the request routes, so
        // whatever answers it is neither this refusal nor the framework's report that the
        // request named no operation at all.
        let supplied: Vec<&String> = route.parameters.iter().collect();
        let uri = with_parameters(&route.target, &supplied);
        let answer = connect.send_answer(&route.method, &uri, None).await;
        let stated = message_of(&answer.body);
        assert!(
            !stated.starts_with(MISSING_PARAMETERS_PREFIX),
            "case {case:?}: a request carrying every required parameter is not refused for one, \
             got {} {} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_ne!(
            stated,
            unrouted(&route.method, &route.target),
            "case {case:?}: the route resolves to the operation the model binds it to, got {} {} \
             {}",
            answer.status,
            answer.error_code,
            answer.body
        );
    }
}

/// RULE: only a request that ADDRESSES a route of this service and omits a parameter that route
/// requires is this refusal. A request addressing no route of this service keeps the framework's
/// own routing answer, so the rule cannot turn every unrouted request into a client error.
#[tokio::test]
async fn a_request_addressing_no_route_keeps_the_frameworks_routing_answer() {
    let connect = Connect::new();

    // (case, method, path): each row addresses no modelled route of this service, one way each —
    // one label short of a required-query route, one segment past it, another method on its
    // path, and a path inside a published segment that names no route at all.
    for (case, method, path) in [
        (
            "one label short of the required-query route",
            "GET",
            format!("/effective-hours-of-operations/{LABEL}"),
        ),
        (
            "a segment past the required-query route",
            "GET",
            format!("/effective-hours-of-operations/{LABEL}/{LABEL}/extra"),
        ),
        (
            "another method on the required-query route's path",
            "DELETE",
            format!("/effective-hours-of-operations/{LABEL}/{LABEL}"),
        ),
        (
            "a path inside a published segment that names no route",
            "GET",
            format!("/instance/{LABEL}/no-such-thing"),
        ),
    ] {
        let answer = connect.send_answer(method, &path, None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (501, "NotImplemented"),
            "case {case:?} ({method} {path}): expected the framework's routing answer, got {} {} \
             {}",
            answer.status,
            answer.error_code,
            answer.body
        );
    }
}
