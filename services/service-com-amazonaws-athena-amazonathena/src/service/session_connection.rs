// SPDX-License-Identifier: CC0-1.0

//! Serves the CONNECTION endpoint `GetSessionEndpoint` hands out for a session.
//!
//! `GetSessionEndpointResponse$EndpointUrl` is "The endpoint for connecting to the session", an
//! absolute URL a client opens next (`crate::state::session_connection_url`): the address this
//! emulator answers on, carrying the path of ONE session's connection. This route answers a
//! `GET` of it with the session that connection is for, read out of the store
//! (`crate::state::session_connection_at_address`). Nothing a client is handed leaves the
//! endpoint it is already talking to.
//!
//! The model binds no operation to that address — a connection endpoint is the address an API
//! member points at rather than an API call — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table, exactly as the notebook open beside it is ([`super::notebook_editor`]).
//!
//! WHICH session an open reaches is decided by TWO things that have to agree: the session the
//! ADDRESS names (`crate::state::session_in_connection_path`), and the GRANT's own
//! authentication token, the one the answering call reports in `$AuthToken` beside the endpoint
//! and this request presents through the channel's own parameter ([`AUTH_TOKEN_QUERY_FIELD`]).
//! So one session's endpoint opened with another session's grant opens nothing, and an open is
//! served for as long as the grant it presents lasts. The request itself is authenticated before
//! this route runs, as every request this emulator serves is.
//!
//! How the address's path and query are read, and how one fetch of it is answered, are the
//! readings every published address of this service shares ([`super::published_address`]).

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::published_address::{
    answer, decoded_segments, query_field, FETCH_METHOD, PLAIN_MEDIA_TYPE,
};
use crate::state::{
    session_connection_at_address, session_in_connection_path, AUTH_TOKEN_QUERY_FIELD,
    SESSION_CONNECTION_MEDIA_TYPE,
};

/// What this route answers a request that opens no connection of this emulator's: the endpoint
/// is opened by a client of the connection rather than by an AWS SDK, so the answer is the
/// status itself with a one-line reason, and no API error envelope.
const NO_CONNECTION: &str = "no session connection at this location\n";

/// One open of a session's connection endpoint: the session its ADDRESS names and the GRANT
/// token it presents, which are the two things that have to agree for a connection to be served
/// (see the module docs).
pub struct OpenedConnection {
    /// The session the address opened names.
    pub session: String,
    /// The grant token the request presents through the channel's own parameter.
    pub token: String,
}

/// Serves the connection endpoint a session's grant opens.
///
/// Owns the shared engine, as this service's operations do, because the session it reports is
/// the one that store holds: nothing is copied aside, so a read of the session and an open of
/// the connection a grant handed out cannot disagree about its state.
pub struct SessionConnectionRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> SessionConnectionRoute<Eng> {
    /// Build the route from the shared engine, as the service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The open this request makes of a session's connection endpoint — the session its address
    /// names and the grant token it presents — or `None` when the request is not an open this
    /// route serves.
    ///
    /// Two things make it one: the ADDRESS, read the way the endpoint publishes it — its
    /// segments percent-decoded, this service's session prefix, the session's own id and the
    /// connection segment — and the grant token the request presents through the channel's own
    /// parameter. Whether that token is one this emulator MINTED for a connection, and for
    /// WHICH session, is decided where the store is, so a request carrying none is answered
    /// exactly as one presenting a token no grant stands behind.
    pub fn claims(&self, req: &RtRequest) -> Option<OpenedConnection> {
        if req.method() != FETCH_METHOD {
            return None;
        }
        let session = session_in_connection_path(&decoded_segments(req.uri()))?.to_string();
        let token = query_field(req.uri(), AUTH_TOKEN_QUERY_FIELD)?;
        Some(OpenedConnection { session, token })
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for SessionConnectionRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The context is not consulted: WHICH session an open reaches is decided by the store
        // that minted the grant, against the connection token the request presents — not by
        // the caller the request speaks for, which is not what a connection grant names.
        let answered = match self.claims(req) {
            Some(opening) => {
                let opened = session_connection_at_address(
                    &*self.engine,
                    &opening.session,
                    &opening.token,
                    ::std::time::SystemTime::now(),
                );
                match opened {
                    Some(connection) => {
                        answer(200, SESSION_CONNECTION_MEDIA_TYPE, connection.into_bytes())
                    }
                    // The request opens no connection of this emulator's: its token is not one
                    // this store minted for a connection, or it was minted for another session
                    // than the one the address names, or the session it was minted for is gone,
                    // or that session's resources are not up. Each is answered the same way:
                    // there is nothing at this location.
                    None => answer(404, PLAIN_MEDIA_TYPE, NO_CONNECTION.as_bytes().to_vec()),
                }
            }
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answered })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: a request that opens this
        // endpoint is authenticated like every other request this emulator serves, and nothing
        // here may weaken that.
        None
    }
}
