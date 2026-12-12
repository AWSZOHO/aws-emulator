// SPDX-License-Identifier: CC0-1.0

//! What an `HTTP_PROXY` route of a WEBSOCKET api answers: the request the gateway RELAYS to
//! the endpoint the integration names, and the reply that endpoint gave.
//!
//! `Integration$IntegrationType` gives `HTTP_PROXY` as "for integrating the route or method
//! request with an HTTP endpoint, with the client request passed through as-is", so a route of
//! this type is a HOP: the gateway makes a request of its own at that endpoint and the
//! endpoint's own answer is what the call produced — its status decides the call and its body
//! is what a TWO-WAY route sends back to the client ([`super::dispatch::is_two_way`], which
//! gates every reply of this plane and is why a route declaring no `RouteResponse` sends
//! nothing).
//!
//! # What the relayed request carries
//!
//! A WebSocket call is a FRAME, not an HTTP message, so there is no client request to pass
//! through field by field: what the backend receives is built from the integration's own
//! records and from the frame.
//!
//! * the BODY is the frame the client sent ([`super::event::Call::Message`]); the connection
//!   request and the close carry no frame, so the hop for one carries no body;
//! * the ADDRESS is the integration's `IntegrationUri` with the serving stage's variables
//!   interpolated into it, the same resolution every other backend of this data plane is
//!   addressed through, so a reference the stage carries no variable for names no backend at
//!   all;
//! * the VERB is "the integration's HTTP method type" (`Integration$IntegrationMethod`),
//!   which for this type is the backend's, and [`RELAYED_METHOD`] for an integration that
//!   names none or names the `ANY` stand-in;
//! * the HEADERS and QUERY PARAMETERS are the ones this integration's own `RequestParameters`
//!   map onto the integration request ([`super::parameters`], the one reader of that mapping)
//!   — "a key-value map specifying request parameters that are passed from the method request
//!   to the backend" — plus the hop's own `host`, which addresses the endpoint.
//!
//! A mapped value for a header the GATEWAY ITSELF owns is not carried onto it
//! (`crate::state::parameter_mapping::header_is_restricted`, the one catalog of those
//! headers), and neither is a mapped QUERY-STRING parameter a presigned credential is carried
//! in (`crate::service::invoke::http_proxy::query_parameter_is_signed`, the one catalog of
//! those): the gateway writes the hop's own framing and addressing fields, and the CREDENTIAL
//! the caller presented to the gateway — in a header, or in the query string a presigned
//! connection request is signed in — authenticates nothing at the endpoint this hop is made
//! at, so carrying it would make a relayed message look credentialed to a backend on the
//! strength of a signature over the api's own address. Both are withheld whichever half of a
//! mapping entry names them, the destination or the source it reads, and they are the same two
//! sets the HTTP plane's hop withholds (`crate::service::invoke::http_proxy`) — applied here
//! at the relay because a WebSocket api's mapping language is not held to those catalogs at
//! the write.
//!
//! # Where the hop is made
//!
//! Over the IN-PROCESS transport the api's socket was opened with
//! (`EmbeddedEmulator::http_connector`), which dispatches the request back into this same
//! emulator: no connection is opened, no name is resolved and no address a stored
//! configuration named is dialled, so what answers is the service of this emulator that
//! CLAIMS that endpoint, deciding the call on its own records. The same hop every other
//! backend of this plane is reached by, and the same one the REST data plane's proxy
//! integration makes.
//!
//! An endpoint NO service of this emulator serves is reached by nothing: the transport answers
//! the front door's own refusal (`::service_common::in_process_refusal`), which is not the
//! addressed endpoint answering, so the route produced no reply and the client reads the
//! gateway's own `Internal server error` frame — the answer every integration this plane
//! cannot perform earns, rather than that envelope passed off as a backend's reply.

use ::aws_smithy_runtime_api::client::http::HttpConnector as _;
use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

use super::dispatch::Unserved;
use super::event::{Call, Connection};
use super::integration::{Answered, Selected};
use super::parameters::{self, MappedInto};
use crate::state::Integration;

/// The verb a frame is relayed with when the integration names none of its own, and the one
/// the `ANY` stand-in resolves to here: a message carries a payload, and `POST` is the method
/// that carries one to a backend.
const RELAYED_METHOD: &str = "POST";

/// The verb that names no method of its own: `ANY` is the stand-in for every one of them, so
/// an integration naming it names no verb for this hop.
const ANY_METHOD: &str = "ANY";

/// The field a relayed request addresses the endpoint with (RFC 9110 §7.2).
const HOST_HEADER: &str = "host";

/// Relay `call` to the endpoint `integration` names and answer what that endpoint replied.
pub async fn perform(
    callback: &EmbeddedEmulator,
    connection: &Connection,
    selected: &Selected,
    integration: &Integration,
    call: &Call,
) -> Result<Answered, Unserved> {
    let upstream = upstream(integration, connection)?;
    let relayed = relayed_request(connection, integration, call, &upstream).ok_or_else(|| {
        Unserved::Unperformable(format!(
            "this route's HTTP_PROXY integration resolves to {upstream}, which is no address a \
             request can be made at, so nothing was relayed"
        ))
    })?;
    let answer = ::tokio::time::timeout(
        super::integration::deadline(integration),
        callback.http_connector().call(relayed),
    )
    .await
    .map_err(|_elapsed| {
        Unserved::Undelivered(
            "this route's HTTP_PROXY endpoint did not answer within the integration's timeout"
                .to_string(),
        )
    })?
    .map_err(|error| {
        Unserved::Undelivered(format!(
            "this route's HTTP_PROXY endpoint did not answer the request relayed to it: {}",
            ::aws_smithy_types::error::display::DisplayErrorContext(&error)
        ))
    })?;
    // The front door's own refusal is not the addressed endpoint answering: nothing served the
    // request, so there is no reply to relay back to the client.
    let body = answer.body().bytes().map(<[u8]>::to_vec).ok_or_else(|| {
        Unserved::UnreadableReply(
            "this route's HTTP_PROXY endpoint answered a body this gateway cannot read whole"
                .to_string(),
        )
    })?;
    if ::service_common::in_process_refusal::is_transport_refusal(&body) {
        return Err(Unserved::Unperformable(format!(
            "this route's HTTP_PROXY integration names {upstream}, an endpoint nothing in this \
             emulator serves, so no backend answered it"
        )));
    }
    ::tracing::debug!(
        api_id = %connection.api_id,
        route_key = %selected.route_key,
        status = answer.status().as_u16(),
        "a WebSocket route's HTTP_PROXY endpoint answered the request relayed to it"
    );
    Ok(Answered {
        status_code: Some(answer.status().as_u16().to_string()),
        payload: (!body.is_empty()).then_some(body),
        headers: answer
            .headers()
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
            .collect(),
    })
}

/// The address this hop is made at: the integration's `IntegrationUri` with the serving
/// stage's variables interpolated into it.
fn upstream(integration: &Integration, connection: &Connection) -> Result<String, Unserved> {
    integration
        .integration_uri
        .as_deref()
        .map(str::trim)
        .filter(|uri| !uri.is_empty())
        .and_then(|uri| {
            crate::service::data_plane::resolve_stage_variables(uri, &connection.stage_variables)
        })
        .ok_or_else(|| {
            Unserved::Unperformable(
                "this route's HTTP_PROXY integration names no endpoint this stage can reach"
                    .to_string(),
            )
        })
}

/// The request the gateway relays for `call`, or `None` when `upstream` is no address a
/// request can be made at.
fn relayed_request(
    connection: &Connection,
    integration: &Integration,
    call: &Call,
    upstream: &str,
) -> Option<RtRequest> {
    let host = ::service_common::data_plane_addressing::stated_authority_of_url(upstream)?;
    // The mapping is applied to the call BEFORE the request is built: its entries are "request
    // parameters that are passed from the method request to the backend", so what the backend
    // reads under a mapped name is what the mapping resolved for it.
    let mapped = parameters::mapped(connection, &integration.request_parameters);
    let body = match call {
        Call::Message(frame) => frame.clone().into_bytes(),
        // Neither the connection request nor the close carries a frame of its own.
        Call::Connect | Call::Disconnect { .. } => Vec::new(),
    };
    let mut relayed = RtRequest::new(SdkBody::from(body));
    relayed
        .set_uri(addressed_at(upstream, &mapped, integration))
        .ok()?;
    let method = integration
        .integration_method
        .as_deref()
        .map(str::trim)
        .filter(|declared| !declared.is_empty() && !declared.eq_ignore_ascii_case(ANY_METHOD))
        .unwrap_or(RELAYED_METHOD);
    relayed.set_method(method).ok()?;
    for (name, source) in mapped_headers(integration) {
        // A header the gateway itself owns is never carried onto the hop, under its own name
        // or under any other the mapping would travel its value under (see the module docs):
        // the value the backend would read is the gateway's own, and the caller's credential
        // must not travel to the endpoint the hop is made at.
        let owned = crate::state::parameter_mapping::header_is_restricted(name)
            || parameters::sourced_header(source)
                .is_some_and(crate::state::parameter_mapping::header_is_restricted);
        if owned {
            ::tracing::debug!(
                header = %name,
                "this integration maps a header the gateway owns, so the request relayed to \
                 the backend does not carry it"
            );
            continue;
        }
        let Some(value) = super::event::field(&mapped.headers, name) else {
            continue;
        };
        // Through the FALLIBLE form: a value the HTTP layer cannot represent leaves the field
        // off rather than aborting the hop.
        if let Err(refused) = relayed.headers_mut().try_insert(name.to_string(), value) {
            ::tracing::debug!(
                header = %name,
                error = %refused,
                "the value this integration maps onto a header cannot be carried, so the \
                 request relayed to the backend does not carry it"
            );
        }
    }
    relayed.headers_mut().try_insert(HOST_HEADER, host).ok()?;
    Some(relayed)
}

/// The request target the hop is made at: the resolved `upstream`, carrying the query
/// parameters this integration's mapping put on the integration request.
///
/// A parameter a PRESIGNED SigV4 credential is carried in is not among them, whichever of the
/// two halves of a mapping entry names it
/// (`crate::service::invoke::http_proxy::query_parameter_is_signed`, the one catalog of those
/// parameters): a connection request may be signed in its query string, and that credential
/// authenticates nothing at the endpoint this hop is made at — the same reason the headers
/// above are withheld.
fn addressed_at(upstream: &str, mapped: &Connection, integration: &Integration) -> String {
    let carried: Vec<String> = mapped_parameters(integration, MappedInto::QueryString)
        .filter(|(name, source)| {
            let credential = crate::service::invoke::http_proxy::query_parameter_is_signed(name)
                || parameters::sourced_query_parameter(source).is_some_and(
                    crate::service::invoke::http_proxy::query_parameter_is_signed,
                );
            if credential {
                ::tracing::debug!(
                    parameter = %name,
                    "this integration maps a query parameter a presigned credential is \
                     carried in, so the request relayed to the backend does not carry it"
                );
            }
            !credential
        })
        .filter_map(|(name, _source)| {
            let value = crate::service::data_plane::joined_field(&mapped.query_parameters, name)?;
            Some(format!(
                "{}={}",
                ::percent_encoding::utf8_percent_encode(name, QUERY_COMPONENT),
                ::percent_encoding::utf8_percent_encode(&value, QUERY_COMPONENT)
            ))
        })
        .collect();
    if carried.is_empty() {
        return upstream.to_string();
    }
    let separator = if upstream.contains('?') { '&' } else { '?' };
    format!("{upstream}{separator}{}", carried.join("&"))
}

/// The characters a mapped value keeps as written in the query string: RFC 3986 §2.3's
/// unreserved set, the same set the HTTP plane's own mapping writes a query value under
/// (`crate::service::invoke::request_parameters`), so a mapped value carrying a `&` or an `=`
/// is one parameter rather than several.
const QUERY_COMPONENT: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// The names this integration's `RequestParameters` map a value onto in `location`, each
/// beside the VALUE the mapping reads it from, in key order.
///
/// WHICH entries name a destination of that location is [`parameters::destination`]'s reading,
/// the one owner of the mapping's grammar: this hop carries exactly what that mapping put on
/// the integration request, and nothing of the handshake the mapping did not name. The SOURCE
/// travels with the name because a value the gateway owns is withheld whichever of the two
/// halves names it.
fn mapped_parameters(
    integration: &Integration,
    location: MappedInto,
) -> impl Iterator<Item = (&str, &str)> + '_ {
    integration
        .request_parameters
        .iter()
        .filter_map(move |(key, source)| match parameters::destination(key) {
            Some((named, name)) if named == location => Some((name, source.as_str())),
            _ => None,
        })
}

/// The HEADERS this integration's `RequestParameters` map a value onto, each beside the VALUE
/// the mapping reads it from — [`mapped_parameters`] over the one location this hop carries
/// field by field.
fn mapped_headers(integration: &Integration) -> impl Iterator<Item = (&str, &str)> + '_ {
    mapped_parameters(integration, MappedInto::Header)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    use super::*;

    /// The connection every row below relays from: one handshake header and one query
    /// parameter, and a stage carrying one variable.
    fn connection() -> Connection {
        Connection {
            api_id: "abc1230000".to_string(),
            stage_name: "prod".to_string(),
            connection_id: "L0SM9cOFyjUCIhA=".to_string(),
            region: "eu-west-1".to_string(),
            connected_at: SystemTime::UNIX_EPOCH,
            headers: BTreeMap::from([("X-Client-Trace".to_string(), vec!["trace-7".to_string()])]),
            query_parameters: BTreeMap::from([("token".to_string(), vec!["t-9".to_string()])]),
            stage_variables: BTreeMap::from([("backend".to_string(), "upstream.test".to_string())]),
            authorizer_context: None,
            authorizer_principal: None,
            caller_identity: None,
        }
    }

    /// An `HTTP_PROXY` integration of `uri`, with `method` and `parameters`.
    fn integration(
        uri: &str,
        method: Option<&str>,
        parameters: &[(&str, &str)],
    ) -> Integration {
        Integration {
            integration_type: crate::state::HTTP_PROXY_INTEGRATION_TYPE.to_string(),
            integration_uri: Some(uri.to_string()),
            integration_method: method.map(str::to_string),
            request_parameters: parameters
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
            ..Integration::default()
        }
    }

    /// RULE: the relayed request carries the frame as its body, the verb the integration
    /// names, the path the integration's URI names, and exactly the headers and query
    /// parameters that integration's `RequestParameters` mapped.
    #[test]
    fn the_relayed_request_is_built_from_the_integration_and_the_frame() {
        let connection = connection();
        let integration = integration(
            "https://backend.test/inbound/relay",
            Some("POST"),
            &[
                (
                    "integration.request.header.X-Forwarded-Trace",
                    "route.request.header.x-client-trace",
                ),
                ("integration.request.header.X-Fixed", "'shelf'"),
                (
                    "integration.request.querystring.passed",
                    "route.request.querystring.token",
                ),
                // Maps nothing: the call carries no such header.
                (
                    "integration.request.header.X-Absent",
                    "route.request.header.x-never-sent",
                ),
            ],
        );
        let call = Call::Message(r#"{"action":"relay"}"#.to_string());
        let relayed = relayed_request(
            &connection,
            &integration,
            &call,
            "https://backend.test/inbound/relay",
        )
        .expect("the upstream is an address a request can be made at");
        assert_eq!(
            relayed.method(),
            "POST",
            "case {:?}: expected the integration's own verb, got {:?}",
            "an integration naming POST",
            relayed.method()
        );
        assert_eq!(
            relayed.uri(),
            "https://backend.test/inbound/relay?passed=t-9",
            "case {:?}: expected the upstream with the mapped query parameter, got {:?}",
            "a mapping onto a query-string parameter",
            relayed.uri()
        );
        assert_eq!(
            relayed.body().bytes(),
            Some(r#"{"action":"relay"}"#.as_bytes()),
            "case {:?}: expected the frame as the body",
            "a message relayed to the backend"
        );
        // The rows span what the mapping decides about one header: a value read off the
        // handshake, a static value, an entry whose source the call carries nothing for, a
        // handshake header the mapping did not name, and the hop's own addressing field.
        let cases: &[(&str, Option<&str>)] = &[
            ("x-forwarded-trace", Some("trace-7")),
            ("x-fixed", Some("shelf")),
            ("x-absent", None),
            ("x-client-trace", None),
            ("host", Some("backend.test")),
        ];
        for (name, expected) in cases {
            let held = relayed.headers().get(*name);
            assert_eq!(
                held, *expected,
                "case {name:?}: expected the relayed header {expected:?}, got {held:?}"
            );
        }
    }

    /// RULE: a mapped value for a header the GATEWAY itself owns is not carried onto the hop
    /// — the credential the caller presented to the gateway above all, which authenticates
    /// nothing at the endpoint the hop is made at.
    #[test]
    fn a_mapping_onto_a_header_the_gateway_owns_is_not_relayed() {
        let mut connection = connection();
        // The handshake carries exactly what a signed client of this api sends.
        connection.headers.insert(
            "Authorization".to_string(),
            vec!["AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/eu-west-1/execute-api/\
                  aws4_request, SignedHeaders=host, Signature=0000"
                .to_string()],
        );
        connection
            .headers
            .insert("X-Amz-Date".to_string(), vec!["20261209T000000Z".to_string()]);
        // One row per reserved header and per reserved prefix, from the one catalog of them,
        // beside a header a mapping may carry — the CONTROL, so a row that relays nothing at
        // all cannot pass this.
        let mut cases: Vec<(String, bool)> = Vec::new();
        for header in crate::state::parameter_mapping::RESTRICTED_HEADERS {
            cases.push(((*header).to_string(), false));
            cases.push((header.to_ascii_uppercase(), false));
        }
        for prefix in crate::state::parameter_mapping::RESTRICTED_HEADER_PREFIXES {
            cases.push((format!("{prefix}security-token"), false));
        }
        for carried in ["x-tenant", "content-type", "x-client-trace"] {
            cases.push((carried.to_string(), true));
        }
        for (header, relayed_on) in cases {
            let integration = integration(
                "https://backend.test/relay",
                Some("POST"),
                &[
                    (
                        &format!("integration.request.header.{header}"),
                        "'mapped-by-the-integration'",
                    ),
                    // And the one source a caller's own credential would travel from.
                    (
                        "integration.request.header.X-Carried-Credential",
                        "route.request.header.authorization",
                    ),
                ],
            );
            let relayed = relayed_request(
                &connection,
                &integration,
                &Call::Message("frame".to_string()),
                "https://backend.test/relay",
            )
            .expect("the upstream is an address a request can be made at");
            let held = relayed.headers().get(header.to_ascii_lowercase().as_str());
            if relayed_on {
                assert_eq!(
                    held,
                    Some("mapped-by-the-integration"),
                    "case {header:?}: expected the mapped value relayed, got {held:?}"
                );
            } else if !header.eq_ignore_ascii_case("host") {
                assert_eq!(
                    held, None,
                    "case {header:?}: expected the gateway's own header not to carry a mapped \
                     value, got {held:?}"
                );
            } else {
                // The hop addresses the endpoint, so `host` is the gateway's own value and
                // never the mapping's.
                assert_eq!(
                    held,
                    Some("backend.test"),
                    "case {header:?}: expected the hop's own authority, got {held:?}"
                );
            }
            // Whatever the row mapped, a header named for the caller's credential carries it
            // nowhere: `x-carried-credential` is a reserved prefix's own name.
            let carried = relayed.headers().get("x-carried-credential");
            assert_eq!(
                carried, None,
                "case {header:?}: the caller's own credential must not be relayed, got \
                 {carried:?}"
            );
        }
    }

    /// RULE: a mapped QUERY-STRING parameter a presigned credential is carried in is not
    /// relayed either, whichever half of the mapping names it — a connection request may be
    /// signed in its query string, and that credential authenticates nothing at the endpoint
    /// the hop is made at.
    #[test]
    fn a_mapping_of_a_presigned_credential_parameter_is_not_relayed() {
        let mut connection = connection();
        // The handshake carries exactly what a PRESIGNED client of this api sends.
        for (parameter, value) in [
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256"),
            ("X-Amz-Credential", "AKIDEXAMPLE/20261209/eu-west-1/execute-api/aws4_request"),
            ("X-Amz-Date", "20261209T000000Z"),
            ("X-Amz-Expires", "60"),
            ("X-Amz-SignedHeaders", "host"),
            ("X-Amz-Signature", "0000"),
            ("X-Amz-Security-Token", "FwoGZXIvYXdzE-session"),
        ] {
            connection
                .query_parameters
                .insert(parameter.to_string(), vec![value.to_string()]);
        }
        // Rows: each parameter the presigned form carries (named by the mapping under its own
        // name, and under a name of the integration's own choosing), beside a parameter a
        // mapping may relay — the CONTROL, so a row that relays nothing cannot pass this.
        let cases: &[(&str, &str, &str, bool)] = &[
            (
                "the signature, under its own name",
                "X-Amz-Signature",
                "route.request.querystring.X-Amz-Signature",
                false,
            ),
            (
                "the session token, under its own name",
                "X-Amz-Security-Token",
                "route.request.querystring.X-Amz-Security-Token",
                false,
            ),
            (
                "the credential scope, relayed under another name",
                "tenant",
                "route.request.querystring.X-Amz-Credential",
                false,
            ),
            (
                "the signed headers, in another casing",
                "x-amz-signedheaders",
                "route.request.querystring.X-Amz-SignedHeaders",
                false,
            ),
            (
                "a static value under the signature's own name",
                "X-Amz-Signature",
                "'not-a-credential'",
                false,
            ),
            (
                "a parameter of the handshake that is no credential",
                "passed",
                "route.request.querystring.token",
                true,
            ),
        ];
        for (case, destination, source, relayed_on) in cases {
            let integration = integration(
                "https://backend.test/relay",
                Some("POST"),
                &[(
                    &format!("integration.request.querystring.{destination}"),
                    source,
                )],
            );
            let relayed = relayed_request(
                &connection,
                &integration,
                &Call::Message("frame".to_string()),
                "https://backend.test/relay",
            )
            .expect("the upstream is an address a request can be made at");
            let target = relayed.uri().to_string();
            assert_eq!(
                target.contains('?'),
                *relayed_on,
                "case {case:?}: expected the parameter relayed {relayed_on}, got {target:?}"
            );
            if *relayed_on {
                assert_eq!(
                    target, "https://backend.test/relay?passed=t-9",
                    "case {case:?}: expected the mapped parameter relayed, got {target:?}"
                );
            }
        }
    }

    /// RULE: a call that carries no frame is relayed with no body, and an integration naming
    /// no verb of its own is relayed with the method a payload travels under.
    #[test]
    fn a_call_with_no_frame_and_an_integration_with_no_verb_are_relayed_as_such() {
        let connection = connection();
        // Rows span the calls of a connection and the verbs an integration may name.
        let cases: &[(&str, Call, Option<&str>, &str, usize)] = &[
            (
                "a message with the integration's own verb",
                Call::Message("frame".to_string()),
                Some("PUT"),
                "PUT",
                5,
            ),
            (
                "a message on an integration naming no verb",
                Call::Message("frame".to_string()),
                None,
                RELAYED_METHOD,
                5,
            ),
            (
                "a message on an integration naming the ANY stand-in",
                Call::Message("frame".to_string()),
                Some(ANY_METHOD),
                RELAYED_METHOD,
                5,
            ),
            ("the connection request", Call::Connect, Some("POST"), "POST", 0),
            (
                "the close",
                Call::Disconnect {
                    status_code: Some(1000),
                    reason: None,
                },
                Some("POST"),
                "POST",
                0,
            ),
        ];
        for (case, call, declared, method, body_bytes) in cases {
            let relayed = relayed_request(
                &connection,
                &integration("https://backend.test/relay", *declared, &[]),
                call,
                "https://backend.test/relay",
            )
            .expect("the upstream is an address a request can be made at");
            assert_eq!(
                relayed.method(),
                *method,
                "case {case:?}: expected the verb {method:?}, got {:?}",
                relayed.method()
            );
            let carried = relayed.body().bytes().map(<[u8]>::len).unwrap_or_default();
            assert_eq!(
                carried, *body_bytes,
                "case {case:?}: expected {body_bytes} body bytes, got {carried}"
            );
        }
    }

    /// RULE: the hop is addressed where the integration's URI resolves to, so a URI naming a
    /// stage variable this stage does not carry names no endpoint at all.
    #[test]
    fn the_endpoint_is_the_integrations_uri_with_this_stages_variables_resolved() {
        let connection = connection();
        // Rows span what a stored URI can be: a plain endpoint, one naming a variable the
        // stage carries, one naming a variable it does not, an empty one, and none at all.
        let cases: &[(&str, Option<&str>, Option<&str>)] = &[
            (
                "a plain endpoint",
                Some("https://backend.test/relay"),
                Some("https://backend.test/relay"),
            ),
            (
                "an endpoint naming a variable this stage carries",
                Some("https://${stageVariables.backend}/relay"),
                Some("https://upstream.test/relay"),
            ),
            (
                "an endpoint naming a variable this stage does not carry",
                Some("https://${stageVariables.absent}/relay"),
                None,
            ),
            ("an integration carrying an empty uri", Some("  "), None),
            ("an integration carrying no uri at all", None, None),
        ];
        for (case, uri, expected) in cases {
            let held = Integration {
                integration_type: crate::state::HTTP_PROXY_INTEGRATION_TYPE.to_string(),
                integration_uri: uri.map(str::to_string),
                ..Integration::default()
            };
            let resolved = upstream(&held, &connection);
            assert_eq!(
                resolved.as_deref().ok(),
                *expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
