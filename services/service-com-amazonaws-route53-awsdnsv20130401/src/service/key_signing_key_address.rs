// SPDX-License-Identifier: CC0-1.0

//! The `Name` of a key-signing key is a LOOKUP KEY, not a field the request shape bounds.
//!
//! A key-signing key is addressed by `(HostedZoneId, Name)` on the three operations whose
//! modelled `@http` URI carries both labels — the activate, the deactivate and the delete
//! (`smithy_query(query="operation",operation="ActivateKeySigningKey,\
//! DeactivateKeySigningKey,DeleteKeySigningKey")`) — and Route 53 RESOLVES that address: it
//! looks the zone up, then the key of that name, and reports what it could not find
//! (`NoSuchKeySigningKey`, HTTP 404). The name is the half of the address it matches keys
//! against, so a name no key could carry is answered by that lookup rather than refused as
//! a fault of the request's shape, even though `SigningKeyName` is `@length 3..128`
//! (`smithy_query(query="shape",shape="SigningKeyName")`).
//!
//! The framework's constraint walk runs BEFORE the handler, so a name outside those bounds
//! would otherwise never reach the lookup at all and the caller would be told its request
//! was malformed instead of being told which half of the address does not exist. This seam
//! answers exactly those requests, and only them:
//!
//! * every violation the request earns from the operation's own rules is about the `Name`
//!   label ([`only_the_name_is_refused`], asked of the framework's own machinery through
//!   [`service_common::validation::refusing_violations`], so this cannot find a different
//!   set from the walk that follows it) — a request that ALSO breaks a rule about its zone
//!   id, or about anything else, is a request fault and keeps the refusal the walk states;
//! * and the lookup answers what is missing, read from this service's own store: the ZONE
//!   when no zone carries the id, otherwise the KEY. Both sentences are the ones the
//!   handlers themselves answer with ([`crate::state::signing_key`]), called rather than
//!   restated, so a request answered here and one answered by the handler cannot word the
//!   same missing resource differently.
//!
//! A name outside the modelled bounds can never match a stored key — a key's name is minted
//! by `CreateKeySigningKey`, whose `Name` is the same bounded shape — so the lookup always
//! has something missing to report; if it ever did not, the request is handed on untouched.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{Operation, OperationError, ServerHttpProtocol, Service};

use crate::ops::types::shared_types::NoSuchKeySigningKey;
use crate::state::{normalize_zone_id, signing_key};

/// The member path the framework states a clause about the key's `Name` label at: the
/// member name in lowerCamel (`aws_smithy_schema_server::constraints::path::member`).
const NAME_MEMBER: &str = "name";

/// The label the modelled `@http` URI of each key-addressed operation spells the ZONE half
/// of a key's address with.
const HOSTED_ZONE_ID_LABEL: &str = "{HostedZoneId}";

/// The position of `label` among the segments of a modelled `@http` URI `pattern`.
fn label_position(pattern: &str, label: &str) -> Option<usize> {
    pattern
        .split('?')
        .next()
        .unwrap_or(pattern)
        .trim_matches('/')
        .split('/')
        .position(|segment| segment == label)
}

/// The value `req` carries at the `label` of `schema`'s modelled route, decoded as the codec
/// that reads the request decodes a path label.
fn label_value(req: &RtRequest, schema: &Schema, label: &str) -> Option<String> {
    let position = label_position(schema.http()?.uri(), label)?;
    let segment =
        service_common::nth_path_segment(service_common::uri_path(req.uri()), position)?;
    Some(service_common::percent_decode_path_label(segment))
}

/// Whether every violation `req` earns from `Op`'s own rules is about the key's `Name` — so
/// the request's own shape is sound everywhere the ZONE lookup comes before.
///
/// `false` for a request that earns no violation at all: that one is served by the handler,
/// which resolves the same address itself.
fn only_the_name_is_refused<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> bool {
    let violations = service_common::validation::refusing_violations::<Op>(protocol, req);
    !violations.is_empty() && violations.iter().all(|violation| violation.path == NAME_MEMBER)
}

/// The refusal the ZONE half of the address earns when no zone of this store carries
/// `zone_label`, and `None` when one does — which leaves the request to the walk, and with
/// it the key `Name`'s own modelled bound.
fn missing_zone<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zone_label: &str,
) -> Option<NoSuchKeySigningKey> {
    // A pure read: nothing here writes to the store.
    let state = crate::state::service_state(engine)?;
    let store = state.lock();
    (!store.zones.contains_key(normalize_zone_id(zone_label)))
        .then(|| signing_key::no_such_key_signing_key_for_missing_zone(zone_label))
}

/// `error` rendered in this service's envelope, under the status and wire error code the
/// modelled error itself carries.
fn rendered<E: OperationError>(protocol: &dyn ServerHttpProtocol, error: E) -> Option<RtResponse> {
    let (status, code) = (error.http_status(), error.shape_name());
    protocol
        .serialize_error(error.as_serializable(), error.variant_schema(), code, status)
        .map_err(|error| {
            // A refusal that will not serialize leaves the request to the framework, which
            // refuses it in its own envelope — the very divergence this seam removes, so it
            // is logged rather than passed over silently.
            ::tracing::warn!(
                %error,
                "the key-signing key lookup's refusal would not serialize; it falls back to \
                 the framework's own envelope"
            );
        })
        .ok()
}

/// Which of the three key-addressed operations a request names. It decides only which input
/// shape the request is walked against and which error channel the answer travels in; the
/// lookup and the sentences are the same for all three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed {
    Activate,
    Deactivate,
    Delete,
}

impl Addressed {
    /// The operation's input schema, which carries its modelled `@http` route and the
    /// positions of the two labels in it.
    fn input_schema(self) -> &'static Schema {
        match self {
            Self::Activate => crate::ops::types::ACTIVATE_KEY_SIGNING_KEY_INPUT_SCHEMA,
            Self::Deactivate => crate::ops::types::DEACTIVATE_KEY_SIGNING_KEY_INPUT_SCHEMA,
            Self::Delete => crate::ops::types::DELETE_KEY_SIGNING_KEY_INPUT_SCHEMA,
        }
    }

    /// Every operation whose modelled route addresses a key by both halves of its address.
    const ALL: [Self; 3] = [Self::Activate, Self::Deactivate, Self::Delete];

    /// The one of them `req` addresses, or `None` when it addresses another route.
    fn of(req: &RtRequest) -> Option<Self> {
        Self::ALL.into_iter().find(|addressed| {
            service_common::addresses_modeled_http_route(req, addressed.input_schema())
        })
    }

    /// Whether every violation `req` earns from THIS operation's own rules is about the
    /// key's name ([`only_the_name_is_refused`]).
    fn only_the_name_is_refused<Eng: Send + Sync + 'static>(
        self,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> bool {
        match self {
            Self::Activate => only_the_name_is_refused::<
                crate::ops::activate_key_signing_key::ActivateKeySigningKey<Eng>,
            >(protocol, req),
            Self::Deactivate => only_the_name_is_refused::<
                crate::ops::deactivate_key_signing_key::DeactivateKeySigningKey<Eng>,
            >(protocol, req),
            Self::Delete => only_the_name_is_refused::<
                crate::ops::delete_key_signing_key::DeleteKeySigningKey<Eng>,
            >(protocol, req),
        }
    }

    /// `not_found` rendered in THIS operation's own error channel.
    fn answered(
        self,
        protocol: &dyn ServerHttpProtocol,
        not_found: NoSuchKeySigningKey,
    ) -> Option<RtResponse> {
        match self {
            Self::Activate => rendered(
                protocol,
                crate::ops::activate_key_signing_key::ActivateKeySigningKeyError::from(
                    crate::ops::activate_key_signing_key::ActivateKeySigningKeyErrorModeled::NoSuchKeySigningKey(not_found),
                ),
            ),
            Self::Deactivate => rendered(
                protocol,
                crate::ops::deactivate_key_signing_key::DeactivateKeySigningKeyError::from(
                    crate::ops::deactivate_key_signing_key::DeactivateKeySigningKeyErrorModeled::NoSuchKeySigningKey(not_found),
                ),
            ),
            Self::Delete => rendered(
                protocol,
                crate::ops::delete_key_signing_key::DeleteKeySigningKeyError::from(
                    crate::ops::delete_key_signing_key::DeleteKeySigningKeyErrorModeled::NoSuchKeySigningKey(not_found),
                ),
            ),
        }
    }
}

/// The answer `req` gets from the ZONE half of the key's address instead of from the
/// constraint walk, or `None` when `req` is not one of those requests — which is every
/// request of every other operation, every key-addressed request whose own shape the walk
/// has something to say about beyond the name, and every one whose zone exists.
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    let addressed = Addressed::of(req)?;
    let zone_label = label_value(req, addressed.input_schema(), HOSTED_ZONE_ID_LABEL)?;

    let wire = svc.definition().wire_protocol(req);
    let protocol = wire.protocol();
    if !addressed.only_the_name_is_refused::<Eng>(protocol, req) {
        return None;
    }
    addressed.answered(protocol, missing_zone(engine, &zone_label)?)
}

#[cfg(test)]
mod tests {
    //! The label reading and the route match, with the whole answer covered end to end by
    //! the crate's integration suite.

    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` with no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// Each key-addressed route's ZONE label is read off its own modelled URI, whichever
    /// spelling the request arrives in; a request to another route matches none of them.
    #[test]
    fn the_zone_half_of_a_keys_address_is_read_off_the_route() {
        /// One request: what it is, how it arrives, and the zone it addresses.
        struct Row {
            case: &'static str,
            method: &'static str,
            uri: &'static str,
            zone: Option<&'static str>,
        }

        let rows = [
            Row {
                case: "the activate",
                method: "POST",
                uri: "/2013-04-01/keysigningkey/Z1D633PJN98FT9/ksk_one/activate",
                zone: Some("Z1D633PJN98FT9"),
            },
            Row {
                case: "the deactivate",
                method: "POST",
                uri: "/2013-04-01/keysigningkey/Z1D633PJN98FT9/kk/deactivate",
                zone: Some("Z1D633PJN98FT9"),
            },
            Row {
                case: "the delete",
                method: "DELETE",
                uri: "/2013-04-01/keysigningkey/Z1D633PJN98FT9/ksk_two",
                zone: Some("Z1D633PJN98FT9"),
            },
            Row {
                case: "an absolute request target, as an SDK sends it",
                method: "POST",
                uri: "https://route53.amazonaws.com/2013-04-01/keysigningkey/%2Fhostedzone%2FZ9/k/activate",
                zone: Some("/hostedzone/Z9"),
            },
            Row {
                case: "another operation",
                method: "GET",
                uri: "/2013-04-01/hostedzone/Z1D633PJN98FT9/dnssec",
                zone: None,
            },
            Row {
                case: "the create, which addresses no key in its route",
                method: "POST",
                uri: "/2013-04-01/keysigningkey",
                zone: None,
            },
        ];

        for row in &rows {
            let case = row.case;
            let req = request(row.method, row.uri);
            let addressed = Addressed::of(&req)
                .and_then(|addressed| {
                    label_value(&req, addressed.input_schema(), HOSTED_ZONE_ID_LABEL)
                });
            assert_eq!(
                addressed.as_deref(),
                row.zone,
                "case {case:?}: expected the zone {:?}, got {addressed:?}",
                row.zone
            );
        }
    }
}
