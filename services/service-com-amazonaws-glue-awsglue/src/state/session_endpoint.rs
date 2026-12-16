// SPDX-License-Identifier: CC0-1.0

//! The SPARK CONNECT endpoint of ONE interactive session: the address a client dials it at and
//! the authentication token it dials with.
//!
//! `GetSessionEndpoint` "Returns the Spark Connect endpoint URL and authentication token for an
//! interactive session" and answers one member, `SparkConnect` — "The Spark Connect endpoint
//! details for the session" — whose three required halves live here, as the halves of the
//! addresses this service hands out for a session's log and dashboard live beside it
//! ([`super::session_logs`], [`super::session_dashboard`]):
//!
//! * WHERE the session is dialled ([`spark_connect_endpoint_url`]): a Spark Connect connection
//!   string whose authority is the address THIS emulator is reached at, so a client that reads
//!   `SessionEndpoint$Url` and connects is led back to the process that answered rather than to
//!   a host AWS publishes its own endpoints at. It names the session it belongs to, so no two
//!   sessions of one endpoint share an address.
//! * WHAT it is dialled with ([`mint_spark_connect_auth_token`]): a fresh secret per call,
//!   drawn by the emulator's own credential store — nothing in a service constructs a secret
//!   itself — and held nowhere afterwards.
//! * HOW LONG that token lasts ([`SPARK_CONNECT_AUTH_TOKEN_VALIDITY`]): the span the answer
//!   stamps onto `SessionEndpoint$AuthTokenExpirationTime`, counted from the call that issued
//!   it.
//!
//! Nothing here writes to the session store: the address is a projection of the session's own
//! record, so handing it out leaves the store exactly as the next caller would have found it.

use super::*;

/// The `SessionType` whose interface is Spark Connect, of the modelled values (`LIVY`,
/// `SPARK_CONNECT`, from `smithy_query shape=SessionType`) — the kind of session that has a
/// Spark Connect endpoint at all, where the other kind's interface is the statement surface
/// ([`DEFAULT_SESSION_TYPE`]).
pub const SESSION_TYPE_SPARK_CONNECT: &str = "SPARK_CONNECT";

/// How long an authentication token issued for a session's Spark Connect endpoint stays valid:
/// the span `SessionEndpoint$AuthTokenExpirationTime` — "The time at which the authentication
/// token expires" — is stamped at, counted from the call that issued the token.
///
/// CHOSEN, not documented: Glue publishes no validity for this token, so this is the emulator's
/// own span, the same one it signs a session's own log and dashboard addresses for
/// ([`SESSION_LOGS_URL_VALIDITY`]) — every secret and address this service hands a caller to
/// use later is bounded, and bounded the same way.
pub const SPARK_CONNECT_AUTH_TOKEN_VALIDITY: Duration = SESSION_LOGS_URL_VALIDITY;

/// The scheme a Spark Connect connection string is written in, which is also what the modelled
/// `SparkConnectEndpointUrl` requires of the value (`pattern ^sc://.*$`,
/// `smithy_query shape=SessionEndpoint`).
const SPARK_CONNECT_SCHEME: &str = "sc://";

/// The parameter such a connection string names the session with. A Spark Connect connection
/// string is `sc://<authority>/` followed by `;name=value` parameters, so the session is stated
/// as one of those rather than as a path segment: a client parsing the value reads the session
/// where the connection-string grammar puts it.
const SPARK_CONNECT_SESSION_PARAMETER: &str = "session_id";

/// What is percent-encoded in a parameter value of such a connection string: the characters
/// that would otherwise end the value or start another parameter, plus the escape itself and
/// the control characters.
///
/// A session's `Id` is the CLIENT's own value and its modelled pattern admits almost every
/// character, so an id carrying one of these would otherwise be read back as two parameters or
/// as a different id.
const SPARK_CONNECT_PARAMETER_ESCAPED: &::percent_encoding::AsciiSet = &::percent_encoding::CONTROLS
    .add(b'%')
    .add(b';')
    .add(b'=')
    .add(b'/')
    .add(b'?')
    .add(b'#')
    .add(b'&')
    .add(b' ');

/// The Spark Connect connection string the session `session_id` is dialled at — what
/// `SessionEndpoint$Url`, "The Spark Connect endpoint URL for the session", reports for it.
///
/// A client reads this value and DIALS it, so it has to lead back to this emulator:
/// `served_base` is [`::smithy_server_runtime::OperationContext::endpoint`], "the base URL a
/// later request addresses", and the connection string carries that base's AUTHORITY under the
/// scheme Spark Connect is spoken over — nothing of the value is derived from a host AWS
/// publishes its own endpoints at, an address under one of which resolves nowhere near this
/// process or, worse, to genuine AWS infrastructure.
///
/// The session is named in the connection string's own parameter
/// ([`SPARK_CONNECT_SESSION_PARAMETER`]), percent-encoded where its characters need it, so
/// every call about one session reports the same address and two sessions never share one.
#[must_use]
pub fn spark_connect_endpoint_url(served_base: &str, session_id: &str) -> String {
    // The base is `scheme://host[:port]` with no path; what a connection string carries is the
    // authority under its own scheme, so the base's scheme is dropped rather than rewritten.
    let authority = served_base
        .split_once("://")
        .map_or(served_base, |(_scheme, authority)| authority)
        .trim_end_matches('/');
    let session =
        ::percent_encoding::utf8_percent_encode(session_id, SPARK_CONNECT_PARAMETER_ESCAPED);
    format!("{SPARK_CONNECT_SCHEME}{authority}/;{SPARK_CONNECT_SESSION_PARAMETER}={session}")
}

/// A fresh authentication token for connecting a client to one session's Spark Connect
/// endpoint, for `SessionEndpoint$AuthToken`.
///
/// The token authenticates to the SESSION's endpoint, not to this emulator, so it must never be
/// accepted as a SigV4 credential — but it is still a secret handed to a caller, and nothing in
/// a service may construct a secret itself. It is therefore drawn by the one component that
/// generates secrets, the emulator's credential store, and then removed from that store again:
/// the caller gets the secret, the emulator keeps no credential it would accept, and nothing
/// accumulates per call.
///
/// `None` when the store drew no session-token secret, which leaves the operation to refuse
/// rather than report a token it made up.
#[must_use]
pub fn mint_spark_connect_auth_token(
    store: &::emulator_server::CredentialStore,
) -> Option<String> {
    let minted = store.create(&::emulator_server::aws_credentials::AWS_SESSION);
    let token = minted
        .secret(::emulator_server::aws_credentials::SESSION_TOKEN)
        .map(str::to_string);
    // The token is not a credential of this emulator; see above.
    let _ = store.delete(&minted.id);
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address a session is dialled at carries the emulator's own authority under the Spark
    /// Connect scheme, and names the session whatever its id is made of.
    #[test]
    fn a_connection_string_names_this_emulator_and_the_session() {
        for (case, base, id, expected) in [
            (
                "the unserved base",
                "https://emulator.invalid",
                "analytics",
                "sc://emulator.invalid/;session_id=analytics",
            ),
            (
                "a served host and port",
                "https://127.0.0.1:9297",
                "analytics",
                "sc://127.0.0.1:9297/;session_id=analytics",
            ),
            (
                "a base with a trailing separator",
                "https://127.0.0.1:9297/",
                "analytics",
                "sc://127.0.0.1:9297/;session_id=analytics",
            ),
            (
                "an id carrying the parameter separators",
                "https://emulator.invalid",
                "a;b=c d",
                "sc://emulator.invalid/;session_id=a%3Bb%3Dc%20d",
            ),
        ] {
            let url = spark_connect_endpoint_url(base, id);
            assert_eq!(
                url, expected,
                "case {case:?}: expected {expected:?}, got {url:?}"
            );
        }
    }
}
