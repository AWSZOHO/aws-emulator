// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION one session serves, and what `GetSessionEndpoint` answers about it.
//!
//! `GetSessionEndpoint` "Gets a connection endpoint and authentication token for a given
//! session Id", and its response carries `$EndpointUrl` ("The endpoint for connecting to the
//! session"), `$AuthToken` ("Authentication token for the connection") and
//! `$AuthTokenExpirationTime` ("Expiration time of the auth token"). So one grant in two
//! parts, composed here from the session's own record:
//!
//! * the ADDRESS of the connection endpoint that session serves ([`session_connection_url`]):
//!   an endpoint URL that names THAT session and leads back to the address this emulator is
//!   reached at, so a client that was handed it dials it as it stands, keys a channel per
//!   endpoint, reads the session back out of it and checks it against the session it asked
//!   about. One session, one endpoint: no two sessions are handed the same address. The route
//!   that serves it is `crate::service::session_connection`, which answers the session the
//!   connection is for ([`session_connection_at_address`]);
//! * the AUTHENTICATOR of that connection
//!   ([`ComAmazonawsAthenaAmazonathenaState::session_connection_auth_token`]), a token of the
//!   connection grant's OWN kind — it resolves as a connection authenticator and as nothing
//!   else, so it is neither a notebook address's token
//!   ([`ComAmazonawsAthenaAmazonathenaState::notebook_auth_token`]) nor usable as one —
//!   together with the instant it stops working ([`session_connection_token_expiry`]).
//!
//! The two parts stay apart, which is why the response models them apart: the address carries
//! no credential material, and a connection is opened only by presenting the grant's token — so
//! an address that was logged or shared grants nothing on its own, and the grant stops working
//! when its token expires. The address does name WHICH session it reaches, and a request that
//! opens one session's endpoint with another session's token opens nothing: the two have to
//! agree.
//!
//! A client CONNECTS to what the call reports, and only a session whose resources are UP has
//! anything to connect to, which is the condition reported before any grant is composed: a
//! session still acquiring them, one shutting down and one whose resources are gone are
//! refused for their STATE, in the sentence Athena words for that class
//! ([`session_endpoint_unavailable`]) — the refusal a caller repairs by waiting or by starting
//! another session. Past that, whether a session has a connection to grant AT ALL follows the
//! engine LINE it was started on ([`session_line_grants_a_connection`]): only one of the two
//! lines this service publishes serves a connection, and a session of the other is refused as
//! a request this service will not act on.
//!
//! Nothing here writes: the token carries everything needed to resolve it and the address is
//! composed from the session's own record, so handing a grant out leaves the store exactly as
//! the next caller would have found it.

use std::time::{Duration, SystemTime};

use ::service_common::data_plane_addressing::announced_emulator_base;

use super::*;

/// How long one connection grant is good for: the lifetime of the authentication token
/// reported beside the endpoint, which is the whole grant — the address itself carries no
/// validity, being a bare endpoint rather than a signed one.
///
/// A CHOSEN bound — Athena publishes no validity for a session's connection endpoint — set to
/// the cadence this service's other grant over a session publishes for refreshing its token
/// ([`NOTEBOOK_AUTH_TOKEN_LIFETIME`]), so a client holding both refreshes them on one cadence.
pub const SESSION_CONNECTION_GRANT_VALIDITY: Duration = NOTEBOOK_AUTH_TOKEN_LIFETIME;

/// The kind of grant over a session a CONNECTION's authenticator is minted under; see
/// [`ComAmazonawsAthenaAmazonathenaState::minted_session_grant`].
const CONNECTION_GRANT_KIND: &str = "connectionauth";

/// The media type the connection endpoint's own answer is served as: the document
/// [`session_connection_at_address`] composes is JSON.
pub const SESSION_CONNECTION_MEDIA_TYPE: &str = "application/json";

/// The last path segment of the connection endpoint one session serves: the CONNECTION a
/// client opens, beside the two interfaces that session's dashboard addresses
/// ([`LIVE_UI_PATH`], [`PERSISTENCE_UI_PATH`]) under this service's own session prefix
/// ([`SESSIONS_PATH_PREFIX`]).
pub const CONNECT_PATH: &str = "connect";

/// The address of the connection endpoint the session `session_id` serves, as
/// `GetSessionEndpointResponse$EndpointUrl` reports it: the address this emulator answers on
/// for the caller being answered, and the path of THAT session's connection —
/// `https://<emulator endpoint>/sessions/<SessionId>/connect`, with no query parameter and no
/// signature.
///
/// `EndpointUrl` is "The endpoint for connecting to the session", so the value has to do two
/// things, and the two are what make it this session's endpoint rather than a shared one:
///
/// * it IDENTIFIES the session it was asked about — the `SessionId` is a component of the
///   address, so no two sessions are handed the same endpoint, a client can read the session
///   back out of the address it was given and check it against the session it asked about, and
///   a connection pool keyed per endpoint keeps two sessions apart;
/// * it is DIALABLE as it stands: the authority is the address this process answers on for the
///   caller being answered
///   (`service_common::data_plane_addressing::announced_emulator_base`, the endpoint that
///   caller's own request reached, else the address this process is served at), so a client
///   that opens it reaches the emulator that answered. The host AWS publishes a session's
///   endpoint at is a name of AWS's own: it resolves nowhere near this process or, worse, at
///   genuine AWS infrastructure, which would send the client that was just handed it out of the
///   emulated environment carrying the credential it holds. So the session's identity travels
///   in the PATH, which is the part of such an address left to carry it, and the route that
///   serves that path answers the session the connection is for
///   (`crate::service::session_connection`, [`session_in_connection_path`]).
///
/// The address carries no credential: the grant's token travels beside it in `$AuthToken`,
/// which is why the response models the two apart, and an open has to present it.
///
/// The `SessionId` is written as the path segment it is. A session id is measured against this
/// service's own charset before anything resolves it ([`SESSION_ID_PATTERN`], decimal digits,
/// lower-case letters, the hyphen and the underscore), which carries no path or authority
/// delimiter, so an id cannot move the published address to a path or an authority the caller
/// chose.
#[must_use]
pub fn session_connection_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    session_id: &str,
) -> String {
    format!(
        "{}/{SESSIONS_PATH_PREFIX}/{session_id}/{CONNECT_PATH}",
        announced_emulator_base(ctx.parts(), ctx.endpoint().as_str())
    )
}

/// The `SessionId` whose connection endpoint `segments` address, or `None` for a path that is
/// not one of those endpoints.
///
/// The reading of [`session_connection_url`]'s path back: this service's own session prefix,
/// the session's id and the connection segment, with a trailing separator admitted because a
/// client that was handed the address may dial it with one.
///
/// `segments` are the path's segments percent-DECODED, empty ones kept — the same view of a
/// path every other published address of this service is resolved by
/// (`crate::service::published_address`), so an id that had to be encoded names the same
/// session here as it does in the record.
#[must_use]
pub fn session_in_connection_path(segments: &[String]) -> Option<&str> {
    let (prefix, session_id, connect) = match segments {
        [prefix, session_id, connect] => (prefix, session_id, connect),
        [prefix, session_id, connect, trailing] if trailing.is_empty() => {
            (prefix, session_id, connect)
        }
        _ => return None,
    };
    (prefix == SESSIONS_PATH_PREFIX && connect == CONNECT_PATH && !session_id.is_empty())
        .then_some(session_id.as_str())
}

/// What this service answers a request that opens the connection endpoint of the session
/// `addressed_session` presenting `token`, or `None` where that request opens no connection of
/// this emulator's.
///
/// Both halves have to hold. The ADDRESS names the session whose endpoint it is
/// ([`session_in_connection_path`]) and the TOKEN is the grant: a request is served only where
/// the grant it presents is one this store minted for the very session the address names.
///
/// Every other request is answered the same way, telling a caller nothing about which it was: a
/// value no connection grant of this store stands behind, a notebook address's token or another
/// grant's over the same session, one session's endpoint opened with another session's grant, a
/// session this account no longer holds, a session whose resources are not up — which has
/// nothing behind it to connect to — and a session of the engine line whose sessions serve no
/// connection ([`session_line_grants_a_connection`]), exactly as the call that hands the grant
/// out reports.
///
/// What is served is the session the connection is FOR, read out of the one registry every
/// session-addressed operation reads: its id, the workgroup it runs in, the state its resources
/// are in, the engine behind it and the notebook it was started in — so what a client reads at
/// the endpoint cannot disagree with what `GetSession` reports. Nothing is computed here: the
/// work a session runs is submitted through this API's own `StartCalculationExecution` and read
/// back through it.
pub fn session_connection_at_address<Eng: Send + Sync + 'static>(
    engine: &Eng,
    addressed_session: &str,
    token: &str,
    now: SystemTime,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let store = state.lock();
    let session_id = store.session_connection_auth_token_session(token)?;
    // Compared EXACTLY: a session id is minted and measured against a charset of decimal
    // digits, lower-case letters, the hyphen and the underscore ([`SESSION_ID_PATTERN`]), and a
    // path segment is case-sensitive, so the id in the address is the id the grant names or it
    // names no session of this store.
    if session_id != addressed_session {
        return None;
    }
    let session = store.sessions.session(&session_id)?;
    if !session.is_ready_at(now)
        || !session_line_grants_a_connection(session.engine_version.as_deref())
    {
        return None;
    }
    Some(
        ::serde_json::json!({
            "sessionId": session.id,
            "workGroup": session.work_group,
            "state": store.session_state_at(session, now),
            "engineVersion": session.engine_version,
            "notebookId": session.notebook_id,
        })
        .to_string(),
    )
}

/// When the authentication token of a connection grant issued at `now` expires, as
/// `GetSessionEndpointResponse$AuthTokenExpirationTime` reports it.
///
/// An INSTANT, as the member's `Timestamp` type and its own prose ("Expiration time of the
/// auth token") both state — unlike the LIFETIME in seconds the notebook grant's own member
/// carries ([`auth_token_expiration_time`]) — and the instant the address this grant hands out
/// stops verifying at, the two being one grant.
#[must_use]
pub fn session_connection_token_expiry(now: SystemTime) -> ::aws_smithy_types::DateTime {
    reported_time(
        now.checked_add(SESSION_CONNECTION_GRANT_VALIDITY)
            .unwrap_or(now),
    )
}

impl ComAmazonawsAthenaAmazonathenaState {
    /// A FRESH authenticator for a connection to the session `session_id`: a token of the
    /// connection grant's own kind, from the one minting of a grant over a session this
    /// service has ([`Self::minted_session_grant`]).
    ///
    /// Each issue mints another one, and nothing is written — see that minting.
    pub fn session_connection_auth_token(&self, session_id: &str) -> String {
        self.minted_session_grant(CONNECTION_GRANT_KIND, session_id)
    }

    /// The `SessionId` a CONNECTION authenticator was issued for, or `None` for any value this
    /// store did not mint as one: a notebook address's token included, so one grant's token
    /// cannot be presented as the other's.
    pub fn session_connection_auth_token_session(&self, token: &str) -> Option<String> {
        self.session_of_grant(CONNECTION_GRANT_KIND, token)
    }
}

/// Whether a session started on the engine version `engine_version` has a CONNECTION a caller
/// may be granted at all.
///
/// The connection endpoint is the APACHE SPARK line's own surface
/// ([`is_apache_spark_line`]): RECORDED behaviour on both lines this service publishes — a
/// session of that line whose resources are up is handed the grant, while a session of the line
/// Athena runs its notebooks and their calculations on ([`runs_calculations`]) has no connection
/// anybody is authorized to open, however long it has been up and whatever work is in flight on
/// it, and the request is refused as one this service will not act on
/// ([`session_not_authorized`]) rather than answered with an address real Athena never issues
/// for that line.
///
/// So the grant turns on TWO things, and in this order: the session's own readiness, which is
/// what the state refusal above is about ([`session_endpoint_unavailable`]), and then the line
/// it runs on — a session of either line that is not up yet is refused for its STATE, because
/// that is the condition a caller repairs by waiting.
///
/// Read off the engine version the session was STARTED on — the version its workgroup had
/// selected then, which is the same value the FORM of the session's own id was minted from
/// ([`new_session_id`]) — so the answer cannot drift with a later change to the workgroup, and
/// a session whose record names no version (one no Spark workgroup started) grants none.
#[must_use]
pub fn session_line_grants_a_connection(engine_version: Option<&str>) -> bool {
    is_apache_spark_line(engine_version)
}

/// The message a request for the connection endpoint of a session whose resources are not UP
/// is refused with.
///
/// RECORDED wording for that class, which carries the state the session is in as its one
/// variable part: fixed text "Can not generate Session endpoint URL for Session in " plus the
/// state and " state". A session that is not running has nothing to connect to, and that is
/// what Athena says about it — so this operation words the class itself rather than borrowing
/// the sentence the other grant over a session states ([`NOTEBOOK_SESSION_NOT_OPEN`]), which
/// is the recorded wording of THAT operation.
///
/// The state is named as Athena's own session lifecycle names it, which is not always the
/// `SessionState` the API reports ([`session_lifecycle_state`]).
pub fn session_endpoint_unavailable(state: &str) -> String {
    format!(
        "Can not generate Session endpoint URL for Session in {} state",
        session_lifecycle_state(state)
    )
}

/// The refusal a request for the connection endpoint of a session whose resources are not UP
/// is answered with: HTTP 400 `InvalidRequestException`, the class
/// [`ERROR_CODE_INVALID_REQUEST`] and the sentence [`session_endpoint_unavailable`] states
/// for the state the session is in.
///
/// The class and the sentence are paired HERE, in the one place both are named: what the
/// refusal is about is the grant the request asks for in the state the session is in — the
/// `SessionId` is well formed and names a session this account holds, and a caller repairs it
/// by waiting or by starting another session — rather than a value to repair locally
/// ([`ERROR_CODE_INVALID_INPUT`]). Generic over the operation's modeled error, so each
/// handler returns it through its own error channel.
pub fn session_endpoint_not_available<E>(state: &str) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::invalid_request(
        ERROR_CODE_INVALID_REQUEST,
        session_endpoint_unavailable(state),
    )
}

/// The name Athena's session LIFECYCLE gives the state a session reporting the `SessionState`
/// `state` is in.
///
/// The lifecycle of the RESOURCES behind a session is named in its own vocabulary, which the
/// recordings of this refusal state and which the API's `SessionState` only partly shares: a
/// session whose resources are still being acquired — "CREATING - The session is being
/// started, including acquiring resources" — is being PROVISIONED, one shutting them down is
/// STOPPING and one whose resources are gone is STOPPED. A state the vocabulary shares with
/// the API is named by that one word.
fn session_lifecycle_state(state: &str) -> &str {
    match state {
        SESSION_STATE_CREATING => "PROVISIONING",
        SESSION_STATE_TERMINATING => "STOPPING",
        SESSION_STATE_TERMINATED => "STOPPED",
        named => named,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the only path this service reads as one of its connection endpoints is a session's
    /// own — this service's session prefix, that session's id and the connection segment — and
    /// the session it names is the id in it, so a request addressed to any other path opens no
    /// connection however it is authenticated.
    ///
    /// The rows span what the reading generalises over: the id's own form, a trailing
    /// separator, the paths of this service's other session-addressed addresses, a path one
    /// segment short or long, and an empty id.
    #[test]
    fn only_a_sessions_own_connection_path_names_a_session() {
        // (case, the path's segments percent-decoded, the session they name)
        let rows: [(&str, &[&str], Option<&str>); 11] = [
            (
                "a session's own connection endpoint",
                &["sessions", "s-6c40787ac4b44c3789b22f7886782923", "connect"],
                Some("s-6c40787ac4b44c3789b22f7886782923"),
            ),
            (
                "another session's",
                &["sessions", "s-0a1b2c3d", "connect"],
                Some("s-0a1b2c3d"),
            ),
            (
                "the same address dialled with a trailing separator",
                &["sessions", "s-0a1b2c3d", "connect", ""],
                Some("s-0a1b2c3d"),
            ),
            (
                "an id carrying an underscore, which the charset admits",
                &["sessions", "s-0a1b_2c3d", "connect"],
                Some("s-0a1b_2c3d"),
            ),
            ("the bare endpoint's own path", &[""], None),
            ("a request addressed to no path at all", &[], None),
            (
                "the modelled route that reports the endpoint",
                &["sessions", "s-1", "endpoint"],
                None,
            ),
            (
                "the live interface of the same session",
                &["sessions", "s-1", "live", ""],
                None,
            ),
            (
                "the notebook open's own path",
                &["notebook-editor", "s-1", "a.ipynb"],
                None,
            ),
            ("a path naming no session at all", &["sessions", "", "connect"], None),
            (
                "one segment past the endpoint",
                &["sessions", "s-1", "connect", "more"],
                None,
            ),
        ];
        for (case, segments, expected) in rows {
            let owned: Vec<String> = segments.iter().map(ToString::to_string).collect();
            let named = session_in_connection_path(&owned);
            assert_eq!(
                named, expected,
                "case {case:?}: expected the path to name {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: a session whose resources are not up is refused for the STATE it is in, named as
    /// the lifecycle of those resources names it — PROVISIONING while they are acquired,
    /// STOPPING while they shut down, STOPPED once they are gone — and by the API's own word
    /// for a state the two vocabularies share.
    #[test]
    fn the_state_refusal_names_the_state_the_session_is_in() {
        // (case, the `SessionState` a read reports, the name the lifecycle gives it)
        let rows = [
            (
                "a session acquiring its resources",
                SESSION_STATE_CREATING,
                "PROVISIONING",
            ),
            (
                "a session shutting down",
                SESSION_STATE_TERMINATING,
                "STOPPING",
            ),
            (
                "a session whose resources are gone",
                SESSION_STATE_TERMINATED,
                "STOPPED",
            ),
            (
                "a session that is still being created",
                SESSION_STATE_CREATED,
                SESSION_STATE_CREATED,
            ),
        ];
        for (case, state, named) in rows {
            let stated = session_endpoint_unavailable(state);
            assert_eq!(
                stated,
                format!("Can not generate Session endpoint URL for Session in {named} state"),
                "case {case:?}: expected the class's own sentence naming {named:?}, got \
                 {stated:?}"
            );
            let refused: crate::scaffolded::Scaffolded<()> = session_endpoint_not_available(state);
            let crate::scaffolded::Scaffolded::InvalidRequest(refusal) = &refused else {
                panic!("case {case:?}: expected the service's own refusal, got {refused:?}");
            };
            assert_eq!(
                refusal.error_code, ERROR_CODE_INVALID_REQUEST,
                "case {case:?}: expected the class {ERROR_CODE_INVALID_REQUEST:?}, got \
                 {refusal:?}"
            );
            assert_eq!(
                refusal.message, stated,
                "case {case:?}: expected the class's sentence beside its code, got {refusal:?}"
            );
        }
    }
}
