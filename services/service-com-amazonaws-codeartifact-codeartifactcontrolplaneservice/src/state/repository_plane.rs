// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS one domain publishes its repository endpoints at, and what keeps it open.
//!
//! `GetRepositoryEndpointResult$repositoryEndpoint` is "the URL of the returned endpoint":
//! not a label a caller reads back, but the address a package manager is CONFIGURED with.
//! AWS publishes it as `https://<domain>-<domainOwner>.d.codeartifact.<region>.<suffix>`
//! followed by the two documented segments `/<format>/<repository>/`, and a client appends
//! that format's own data-plane suffixes to it verbatim — so the qualification that tells
//! one domain's endpoint from another's is in the AUTHORITY, and the path is exactly those
//! two segments.
//!
//! No resolver on the machine this emulator runs on answers AWS's name, so the authority
//! published here is a socket of the DOMAIN'S OWN, opened through the core
//! (`service_common::http_plane::open_http`, which hands the core the one handler type this
//! tree compiles its HTTP stack for; the core owns the socket, the bind interface and the
//! TLS):
//! ONE listener per domain, so the address still identifies the domain and the account that
//! owns it while the whole path stays the client's. The emulator's own front door keeps
//! serving the same `/<format>/<repository>/` paths
//! ([`crate::service::repository_data_plane::resolve`]) for a client that reached it there.
//!
//! The handle lives in
//! [`super::ComAmazonawsCodeartifactCodeartifactcontrolplaneserviceState::domain_planes`]
//! under the domain's name, beside the records that say which domains exist: dropping it
//! closes the port, so a deleted domain stops answering. How many ports one store can hold
//! open is bounded by the domains a caller may create ([`super::MAX_DOMAINS`]).
//!
//! What the address answers is exactly what the front door answers for the same path, out of
//! the same records, because both go through
//! [`crate::service::repository_data_plane::serve_published`]: the credential is the bearer
//! token `GetAuthorizationToken` minted, the repository's own policy has its say, and the
//! package-version state changes a write commits are announced on the account's default
//! event bus the way every other path announces them.
//!
//! An emulator that can open no listener at all (a host driving it on a runtime with no IO)
//! publishes the front door's own base instead, so a repository is never left reporting an
//! address nothing serves.

use std::future::Future;
use std::pin::Pin;

use super::ComAmazonawsCodeartifactCodeartifactcontrolplaneserviceState as CaState;

/// One domain's repository-endpoint listener: the address it answers on, and the handle
/// that keeps it open.
pub struct DomainPlane {
    /// `https://<host:port>`, the base every repository endpoint of this domain is built on.
    base_url: String,
    /// The `host:port` of that base, which is how a request that arrived at this address
    /// resolves the domain it addressed
    /// ([`CaState::domain_at_authority`]).
    authority: String,
    /// Held only to keep the port open; the core owns the socket and its TLS. Dropping it
    /// closes the port and severs what is in flight.
    _listener: ::emulator_server::ResourceListener,
}

impl DomainPlane {
    /// The base URL a client dials this domain's repository endpoints at.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The `host:port` that base names.
    #[must_use]
    pub fn authority(&self) -> &str {
        &self.authority
    }
}

/// Written by hand rather than derived: a [`DomainPlane`] holds a core `ResourceListener`,
/// which is a live socket and carries no `Debug`. What is diagnosable is the address it
/// announced.
impl std::fmt::Debug for DomainPlane {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DomainPlane")
            .field("base_url", &self.base_url)
            .finish()
    }
}

/// Open the listener the domain `domain` publishes its repository endpoints on and record it
/// on the store, so every read of one of its endpoints reports the address this emulator
/// answers it at.
///
/// Called by the create that stored the domain, after the store's lock is released: a
/// create's own answer carries no endpoint (`DomainDescription` models none), so the first
/// read that can report one is a later call, and this has completed by then.
///
/// IDEMPOTENT, and checked BEFORE a socket is bound: a domain already published at an
/// address keeps that address, because a client may be dialling it. Nothing is recorded
/// either when no listener can be opened, or when the domain is already gone.
///
/// `reached` is the address the provisioning caller reached this emulator at, which is the
/// address published for a listener the core bound on EVERY interface
/// (`service_common::data_plane_addressing::published_listener_authority_reached_at`).
pub async fn publish<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    state: &::engine::ServiceState<CaState>,
    domain: &str,
    reached: Option<String>,
    served_through: ::smithy_server_runtime::EmbeddedEmulator,
) {
    if state.lock().domain_planes.contains_key(domain) {
        return;
    }
    let Some(plane) = open(engine, domain, reached, served_through).await else {
        return;
    };
    let mut store = state.lock();
    // The domain may have been deleted while the port was being bound; there is then no
    // domain to publish an address for, and the listener closes as this returns.
    if !store.domains.contains_key(domain) {
        return;
    }
    store.domain_planes.insert(domain.to_string(), plane);
}

/// Open one domain's listener, or `None` when this engine vends none, when there is no
/// runtime to bind a socket on, and when the socket cannot be bound at all. Each of those
/// leaves the domain's endpoints reported on the front door's own base rather than taking
/// the request down with it.
async fn open<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    domain: &str,
    reached: Option<String>,
    served_through: ::smithy_server_runtime::EmbeddedEmulator,
) -> Option<DomainPlane> {
    let listeners = shared_engine(&*engine)?.listeners();
    let handler = ::std::sync::Arc::new(RepositoryPlaneServer {
        engine,
        domain: domain.to_string(),
        served_through,
    });
    // The runtime is asked for rather than assumed, and the bind runs on a task of its OWN:
    // a host driving this emulator in process may poll a request on another executor, or on
    // a runtime built with no IO driver, and neither can open a socket.
    //
    // Opened through the tree's ONE handler type
    // (`service_common::http_plane::open_http`), so the generic HTTP stack the core builds
    // around a handler is compiled once for the whole workspace rather than once more here.
    let runtime = ::tokio::runtime::Handle::try_current().ok()?;
    let opened = runtime
        .spawn(async move {
            ::service_common::http_plane::open_http(
                &listeners,
                handler,
                ::emulator_server::HttpPolicy::default(),
            )
            .await
        })
        .await;
    let listener = match opened {
        Ok(Ok(listener)) => listener,
        // Reported rather than discarded, so a port range or a descriptor table that is
        // exhausted is told apart from a runtime that opens no sockets at all.
        Ok(Err(error)) => {
            ::tracing::warn!(
                %error,
                domain,
                "a domain's repository-endpoint address could not be opened"
            );
            return None;
        }
        Err(_cancelled) => return None,
    };
    // The one reading of the address a client dials a listener at: the core's own for a
    // socket bound on one address, and the address the caller reached this emulator at for a
    // bind that took every address of the machine.
    let authority = ::service_common::data_plane_addressing::published_listener_authority_reached_at(
        &listener,
        reached.as_deref(),
    );
    Some(DomainPlane {
        base_url: format!(
            "{}://{authority}",
            ::service_common::data_plane_addressing::ANNOUNCED_SCHEME
        ),
        authority,
        _listener: listener,
    })
}

/// The shared engine behind a handler's `Eng`, which is what vends the core's listeners.
fn shared_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<&::engine::InMemoryEngine> {
    (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()
}

/// Serves ONE domain's published address: whichever of its repositories' endpoints the
/// request addresses, in that format's own protocol.
///
/// The HANDLE onto the emulator serving these requests is held beside the engine because a
/// write made here announces its package-version state changes on the account's default
/// event bus, and this socket is not behind the front door: the in-process call that carries
/// the announcement is made through this handle.
struct RepositoryPlaneServer<Eng> {
    engine: ::std::sync::Arc<Eng>,
    /// The domain this socket is the address OF, which is what every request arriving here
    /// addresses a repository inside — read from the socket rather than from the request, so
    /// no `Host` a client wrote can move it to another domain.
    domain: String,
    served_through: ::smithy_server_runtime::EmbeddedEmulator,
}

impl<Eng: Send + Sync + 'static> ::emulator_server::HttpHandler for RepositoryPlaneServer<Eng> {
    fn handle(
        &self,
        req: ::http::Request<Vec<u8>>,
    ) -> Pin<Box<dyn Future<Output = ::http::Response<Vec<u8>>> + Send>> {
        let engine = ::std::sync::Arc::clone(&self.engine);
        let domain = self.domain.clone();
        let served_through = self.served_through.clone();
        Box::pin(async move {
            let answer =
                crate::service::repository_data_plane::serve_published(&*engine, &domain, &req)
                    .await;
            // Every change the answer committed is announced once the store's lock is
            // released, exactly as the front door's own operation announces it.
            super::package_version_events::publish_through(&served_through, &*engine).await;
            answer
        })
    }
}
