// SPDX-License-Identifier: CC0-1.0

//! The TRANSPORT of a custom domain name: the core-owned socket each `DomainName` of this
//! account is reached at.
//!
//! `DomainNameConfiguration$ApiGatewayDomainName` is "the domain name associated with the
//! regional endpoint for this custom domain name" — the value a CLIENT points its own DNS record
//! at and then DIALS. A name under API Gateway's own zone resolves nowhere near this process, and
//! nothing on the machine a client outside this process runs on resolves a name of this
//! emulator's own either, so what a record publishes is an address of THIS EMULATOR's: the
//! `host:port` of a socket of its own, opened through the core
//! (`engine.listeners().tcp_plaintext(..)`, which owns the socket, the bind interface, the port
//! range and the connection caps) and read as the workspace's one reading of the address a
//! service publishes for a plane it serves on a core listener of its own
//! ([`::service_common::data_plane_addressing::published_listener_authority`]).
//!
//! A record this emulator could open NO socket for has no address of its OWN to hand out, and
//! publishes the address of this emulator's own FRONT DOOR instead
//! ([`super::api_gateway_domain_address`]), which answers the record for a client that states its
//! name there. Whichever of the two a record publishes is announced as one this emulator answers
//! at, beside the socket's own `host:port`
//! ([`super::listener_registry::ListenerRegistry::announces`]).
//!
//! The socket is the ADDRESS, not the data plane: what a request it accepts is answered BY —
//! the api and stage its api mapping names, that stage's routes, authorizers, throttles and
//! integrations — stays in [`crate::service::invoke`], which serves the same request however
//! it was addressed ([`crate::service::domain_name_socket`]).
//!
//! The socket's life is the domain name's: the handle is held on this service's own store
//! under the record's own key ([`super::listener_registry`], the one registry both kinds of
//! core-owned socket of this service are kept in), and dropping it (a delete) closes the port
//! and severs every connection in flight on it.

/// The `host:port` a core listener is addressed by — re-exported from the one registry both
/// kinds of socket of this service share, so a caller of this module reads an address the same
/// way the WEBSOCKET transport does.
pub use super::listener_registry::authority_of;

/// The listener each custom domain name of this account is reached at, keyed by the
/// `DomainName` the record is stored under.
///
/// A field of [`crate::state::ComAmazonawsApigatewayv2Apigatewayv2State`] rather than a store
/// of its own, for the reason the WebSocket transport is one
/// ([`crate::state::websocket_transport`]): the records that say which domain names exist and
/// the sockets those domain names are reached at are read under ONE lock and cannot drift
/// apart.
pub type DomainNameTransport = super::listener_registry::ListenerRegistry;

/// The SHARED certificate key-material directory in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// What a custom domain name PRESENTS on the wire is the certificate Certificate Manager
/// holds for its endpoint's `CertificateArn` — that service's resource, in that service's
/// store, which this one cannot see. The material a handshake needs (the leaf, its chain and
/// the private key that matches it) is held in ONE directory under one shared type
/// ([`::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory`]),
/// written by the service that holds the certificate and read by the socket that terminates
/// the connection ([`crate::service::domain_name_socket`]). The engine keys state by TYPE, so
/// a copy of its own in this service's state would be invisible to the writer.
///
/// LOCK ORDER: a reader takes [`crate::state::service_state`] first and this directory
/// second, and nothing holds this one while taking another store, so the order cannot invert.
///
/// `None` on an engine carrying no directory, which presents no certificate of the account's.
pub fn certificate_key_material_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::acm_certificate_key_material::CertificateKeyMaterialDirectory,
            >,
        )
}
