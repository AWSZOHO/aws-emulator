// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a messaging session is opened on, composed here and nowhere else.
//!
//! `MessagingSessionEndpoint` is "the websocket endpoint used to connect to Amazon Chime SDK
//! messaging" and its `Url` is "the endpoint to which you establish a websocket connection"
//! (`smithy_query(query="shape", shape="MessagingSessionEndpoint")`), so the value is an
//! address a client then DIALS rather than a label it stores: its SCHEME is the one that
//! session speaks (`wss`), and its HOST is the `host[:port]` of the one endpoint this
//! emulator serves its whole surface at ([`announced_authority`]). A value naming a host
//! outside this process would send a client — holding credentials this emulator minted — off
//! this emulator entirely, where nothing knows this deployment's channels.
//!
//! The address is COMPOSED per request from the base this emulator is served at and nothing
//! else: it is not a property of any resource, so nothing about it is stored, no caller can
//! change it, and two callers that ask are told the same address. It does not depend on the
//! host the asking request carried either, so a client pointed at the emulator and an
//! in-process caller are told the one address this process answers on.
//!
//! Nothing here ever CONNECTS: this module formats a string out of one of this process's own
//! inbound addresses, and holds no client, socket or resolver.

/// The scheme a messaging session is opened with. `wss`, not `ws`: this emulator serves TLS
/// on the endpoint this address names, and the modelled member is the endpoint "to which you
/// establish a websocket connection".
const WEBSOCKET_SCHEME: &str = "wss";

/// The path a messaging session is dialled at, under the authority above.
///
/// A client reads the published value apart — the authority says WHERE this deployment
/// answers, the rest of the string says WHICH session plane was dialled — so the path is part
/// of the endpoint's identity rather than of the deployment's, and it is stated once here.
pub const MESSAGING_SESSION_PATH: &str = "/connect";

/// The address `GetMessagingSessionEndpoint` publishes to the request in `ctx`.
///
/// Composed from [`announced_authority`] and [`MESSAGING_SESSION_PATH`], so every caller is
/// told one address and a repeated call is told the same one.
#[must_use]
pub fn messaging_session_endpoint_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    session_url_on(&announced_authority(ctx))
}

/// The published URL on one `host[:port]`, which is the whole form of the value: the scheme
/// the session speaks, the authority this emulator answers on, and the path the session is
/// dialled at.
fn session_url_on(authority: &str) -> String {
    format!("{WEBSOCKET_SCHEME}://{authority}{MESSAGING_SESSION_PATH}")
}

/// The `host[:port]` the published address is reached at: the ONE endpoint this emulator
/// serves its whole surface at.
///
/// Read through the tree's one statement of that address
/// ([`::service_common::data_plane_addressing::emulator_endpoint_authority`], "the
/// `host[:port]` of the ONE endpoint this emulator serves its whole surface at … what a
/// DISCOVERY operation publishes for a plane the client then DIALS"), because that is exactly
/// what this operation is.
fn announced_authority(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published form is the scheme, the authority this emulator answers on, and the
    /// session path — whatever shape that authority takes.
    ///
    /// The rows span the bases the core publishes a served emulator at: a loopback host with
    /// a port, a bracketed IPv6 literal, a named host with a port, and a host with no port at
    /// all.
    #[test]
    fn the_published_url_carries_the_authority_this_emulator_answers_on() {
        let cases = [
            ("127.0.0.1:9297", "wss://127.0.0.1:9297/connect"),
            ("[::1]:8443", "wss://[::1]:8443/connect"),
            ("emulator.test:443", "wss://emulator.test:443/connect"),
            ("emulator.invalid", "wss://emulator.invalid/connect"),
        ];
        for (authority, expected) in cases {
            let actual = session_url_on(authority);
            assert_eq!(
                actual, expected,
                "case {authority:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
