// SPDX-License-Identifier: CC0-1.0

//! The operation a request ADDRESSED when the REST route lookup matched it to no
//! operation at all, only because a `@required` query-bound member of that route
//! is absent — and the request the operation is then served.
//!
//! RULE: a request whose method and path are the ones an operation of this
//! service binds IS that operation's request. A member that operation requires in
//! the query string and the request does not carry is a statement about the
//! REQUEST, which this service answers in its own words and with its own modelled
//! error — never a report that the operation is not implemented.
//!
//! WHY it has to be answered here: every `@required` `@httpQuery` member is part
//! of the ROUTE the framework matches, so a candidate route whose required
//! binding the request does not carry is not selected at all (`route_lookup`,
//! `vendor/smithy-schema-server/src/rest_xml.rs`, which this model's `restJson1`
//! protocol routes through). That rule exists to tell several operations apart on
//! ONE method + URI template by the shape of the request; it picks BETWEEN
//! operations and cannot un-name the only operation a route has. With no route
//! selected the request falls to the unknown-operation tail, which for a REST
//! envelope is HTTP 501 `NotImplemented` — the claim that nobody has written the
//! operation yet ([`crate::scaffolded`], whose doc says that claim must not
//! answer a bad request), and a class an SDK retry policy keeps retrying.
//!
//! WHICH answer the request earns is this service's: the model marks the member
//! `@required` WITH `@clientOptional` (`smithy_query(query="operation",
//! operation="ListInputDeviceTransfers")`), which is the statement that such a
//! request reaches the SERVICE rather than being refused at the client, and the
//! HANDLER is where this service words that refusal — its own modelled
//! `UnprocessableEntityException` (HTTP 422) naming the member the caller must
//! add. The framework's own boundary would instead refuse the absent member with
//! a `ValidationException` (HTTP 400), an error class this model declares on no
//! operation ([`super::error_envelope::MODELLED_EXCEPTIONS`] is the whole set),
//! so the member is carried to the handler as the EMPTY value it has on the wire
//! ([`with_required_query_members`]) and the handler answers.
//!
//! NOTHING about a route is written down here. Which requests an operation
//! addresses is read off that operation's own generated input schema — which
//! carries its `@http` method and URI pattern — by the shared reader every
//! service with such a route uses
//! ([`::service_common::addresses_modeled_http_route`]), and the operation is
//! then taken from the generated routing table under its own `Operation::NAME`,
//! so this layer and that table cannot disagree about which requests the table
//! already resolves.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::Schema;
use smithy_server_runtime::{ErasedOperation, ErasedServiceDefinition, Operation};

/// One wired operation of this service whose model binds a `@required` member to
/// the query string: the operation's name, its generated input schema, and the
/// name that member travels under.
struct RequiredQueryRoute {
    /// The routing key the generated table holds the operation under.
    operation: &'static str,
    /// The operation's own input schema, which carries its `@http` binding.
    input_schema: &'static Schema,
    /// The `@httpQuery` name of the required member, as the request spells it.
    member: &'static str,
}

/// The routes of this service the framework's lookup withholds from a request
/// that left their required query parameter out.
///
/// Source: the model. `smithy_query(query="operation",
/// operation="ListInputDeviceTransfers")` reports `TransferType` as `required`
/// with `httpQuery: "transferType"` and `clientOptional`, and it is the only such
/// member on any operation this crate wires: every other operation of this model
/// requires only members bound to the path or carried in the body, and the route
/// of such a request matches without this layer.
///
/// The row holds no method and no URI pattern: those come off the schema and out
/// of the routing table, so an entry cannot fall out of step with the model. An
/// operation the model adds to this class is one row.
const ROUTES_WITH_REQUIRED_QUERY: &[RequiredQueryRoute] = &[RequiredQueryRoute {
    operation: <crate::ops::list_input_device_transfers::ListInputDeviceTransfers<()> as Operation>::NAME,
    input_schema: crate::ops::types::LIST_INPUT_DEVICE_TRANSFERS_INPUT_SCHEMA,
    member: "transferType",
}];

/// The route of this class `req` addresses, or `None` for every other request.
fn addressed(req: &RtRequest) -> Option<&'static RequiredQueryRoute> {
    ROUTES_WITH_REQUIRED_QUERY
        .iter()
        .find(|route| ::service_common::addresses_modeled_http_route(req, route.input_schema))
}

/// Whether `req` addresses one of these routes — asked only once the framework's
/// own routing key has named nothing, so nothing that routes today routes
/// differently.
pub fn addresses_a_required_query_route(req: &RtRequest) -> bool {
    addressed(req).is_some()
}

/// The operation `req` addressed, with the routing key the generated table holds
/// it under — or `None` for every other request, which keeps the answer it
/// already had.
pub fn addressed_route<'a>(
    definition: &'a dyn ErasedServiceDefinition,
    req: &RtRequest,
) -> Option<(&'static str, &'a dyn ErasedOperation)> {
    let route = addressed(req)?;
    Some((route.operation, definition.routing_table().get(route.operation)?))
}

/// `req` with the required query member the request left out present and EMPTY,
/// so the centralized walk can build the operation's input and the HANDLER
/// answers the absent member — or `None` when the request is not one of these
/// routes or cannot be rebuilt, in which case it is served exactly as it arrived.
///
/// The member is added EMPTY and never with a value: an absent parameter and one
/// present with no value are the same thing to the operation — neither names a
/// value — and what the handler is being handed is the fact that the request
/// named none. Nothing else about the request is touched, and no value is carried
/// over from the request into the member.
pub fn with_required_query_members(req: &RtRequest) -> Option<RtRequest> {
    let route = addressed(req)?;
    let mut served = req.try_clone()?;
    let uri = req.uri();
    let separator = match uri.split_once('?') {
        // A query string that is present but empty needs no separator of its own.
        Some((_, "")) => "",
        Some(_) => "&",
        None => "?",
    };
    let addressed_uri = format!("{uri}{separator}{}=", route.member);
    served.set_uri(addressed_uri).ok()?;
    Some(served)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// RULE: the route is read off the model, so exactly the method and the path
    /// shape the `@http` trait binds are addressed — whatever query string the
    /// request carries, and no other method or path.
    #[test]
    fn only_the_modelled_method_and_path_of_the_route_are_addressed() {
        for (case, method, uri, expected) in [
            ("the listing with no query string", "GET", "/prod/inputDeviceTransfers", true),
            ("the listing with an empty query string", "GET", "/prod/inputDeviceTransfers?", true),
            (
                "the listing carrying another parameter",
                "GET",
                "/prod/inputDeviceTransfers?maxResults=2",
                true,
            ),
            (
                "the bound parameter supplied",
                "GET",
                "/prod/inputDeviceTransfers?transferType=INCOMING",
                true,
            ),
            (
                "an absolute-form request target",
                "GET",
                "https://localhost:9297/prod/inputDeviceTransfers",
                true,
            ),
            ("a segment past the route's path", "GET", "/prod/inputDeviceTransfers/extra", false),
            ("the device listing beside it", "GET", "/prod/inputDevices", false),
            ("a path no route of this model binds", "GET", "/prod/nope", false),
            ("the same path written to", "POST", "/prod/inputDeviceTransfers", false),
        ] {
            let addressed = addresses_a_required_query_route(&request(method, uri));
            assert_eq!(
                addressed, expected,
                "case {case:?} ({method} {uri}): expected addressed={expected}, got {addressed}"
            );
        }
    }

    /// RULE: the member is added empty, once, whatever query string the request
    /// already carried — and every other parameter survives.
    #[test]
    fn the_absent_member_is_carried_as_the_empty_value_it_has() {
        for (case, uri, expected) in [
            (
                "no query string",
                "/prod/inputDeviceTransfers",
                "/prod/inputDeviceTransfers?transferType=",
            ),
            (
                "an empty query string",
                "/prod/inputDeviceTransfers?",
                "/prod/inputDeviceTransfers?transferType=",
            ),
            (
                "another parameter",
                "/prod/inputDeviceTransfers?maxResults=2",
                "/prod/inputDeviceTransfers?maxResults=2&transferType=",
            ),
        ] {
            let served = with_required_query_members(&request("GET", uri))
                .unwrap_or_else(|| panic!("case {case:?}: expected the request to be rebuilt"));
            assert_eq!(
                served.uri(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                served.uri()
            );
        }
    }

    /// RULE, the other side of it: a request that addresses no such route is not
    /// rebuilt at all.
    #[test]
    fn another_request_is_left_exactly_as_it_arrived() {
        for (case, method, uri) in [
            ("the device listing", "GET", "/prod/inputDevices"),
            ("the same path written to", "POST", "/prod/inputDeviceTransfers"),
        ] {
            let served = with_required_query_members(&request(method, uri));
            assert!(
                served.is_none(),
                "case {case:?}: expected the request to be left alone, got {:?}",
                served.map(|req| req.uri().to_string())
            );
        }
    }
}
