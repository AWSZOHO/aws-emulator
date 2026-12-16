// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetSessionEndpoint`: the Spark Connect endpoint of one interactive
//! session.
//!
//! THE RULE UNDER TEST: the operation reports a session's `SparkConnect` endpoint — "The Spark
//! Connect endpoint URL and authentication token for an interactive session" — as a connection
//! string whose authority is the address THIS emulator is reached at and which names the
//! session it belongs to, together with a token drawn afresh for the call and the instant that
//! token expires. An endpoint exists only while the session's remote Spark runtime environment
//! is running, so a session in any `SessionStatus` other than `READY` — one still being
//! provisioned, one being taken down, and one that has ENDED — is refused with the modelled
//! `IllegalSessionStateException` naming the session and the status it is in, judged on the
//! status the CLOCK had already reached; a session whose `SessionType` is not the Spark Connect
//! one exposes no such interface and is refused as invalid input; and an `Id` this endpoint
//! holds no session under is the modelled entity miss. The read leaves the session exactly as
//! the next caller would have found it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the form and the length of the `Id`
//! (both published bounds of `NameString` included, and one whose characters have to be encoded
//! into a connection string), the runtime the session was created with, the Region the call is
//! served in, which of the modelled `SessionStatus` values a refused read lands on and how that
//! status was reached (the clock, a stop of this emulator's own, or a status nothing but a
//! caller reaches), which `SessionType` the session is, and how a requested id misses.
//!
//! Nothing here waits for a fixed span: a test that needs a status the clock owes makes that
//! transition DUE in the store, so no outcome depends on how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{messages, SPARK_CONNECT_AUTH_TOKEN_VALIDITY};
use smithy_server_runtime::{MultiServiceRouter, UNSERVED_URL_BASE};

use crate::job_runs::already_past;
use crate::statements::{create_session, force_session_status, set_session_due, stored_session};
use crate::wire::{call, call_in_region, emulator_on, error_code, error_message, ok, REGION};

/// The operation under test.
const OPERATION: &str = "GetSessionEndpoint";

/// The modelled `SessionType` values (`LIVY`, `SPARK_CONNECT`, from
/// `smithy_query shape=SessionType`), written out as literals rather than read from the
/// service's own constants, so this suite pins the VALUES the wire carries.
const TYPE_SPARK_CONNECT: &str = "SPARK_CONNECT";
const TYPE_LIVY: &str = "LIVY";

/// The modelled `SessionStatus` values this suite observes (`PROVISIONING`, `READY`, `FAILED`,
/// `TIMEOUT`, `STOPPING`, `STOPPED`, from `smithy_query shape=SessionStatus`), as literals for
/// the same reason.
const STATUS_PROVISIONING: &str = "PROVISIONING";
const STATUS_READY: &str = "READY";
const STATUS_FAILED: &str = "FAILED";
const STATUS_TIMEOUT: &str = "TIMEOUT";
const STATUS_STOPPING: &str = "STOPPING";
const STATUS_STOPPED: &str = "STOPPED";

/// The published bounds of the members this operation answers, from
/// `smithy_query shape=SessionEndpoint`: `SparkConnectEndpointUrl` is "len 0..2048" and
/// `SensitiveString` "len 0..16384".
const MAX_URL_LENGTH: usize = 2048;
const MAX_AUTH_TOKEN_LENGTH: usize = 16384;

/// The longest `Id` the model accepts: `NameString`, "len 1..255"
/// (`smithy_query operation=CreateSession`).
const MAX_ID_LENGTH: usize = 255;

/// The scheme a Spark Connect connection string is written in, which the modelled
/// `SparkConnectEndpointUrl` also requires of the value (`pattern ^sc://.*$`).
const SPARK_CONNECT_SCHEME: &str = "sc://";

/// An emulator and the engine behind it, so a suite can reach a stored session's record and
/// make a transition the clock owes due instead of waiting for it.
fn harness() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    (router, engine)
}

/// Create the session `id` with `extra` merged over the required members, as a Spark Connect
/// session whose provisioning the clock has already finished.
async fn ready_spark_connect_session(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    id: &str,
    extra: Value,
) {
    let mut body = json!({ "SessionType": TYPE_SPARK_CONNECT });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    create_session(router, id, body).await;
    set_session_due(engine, id, already_past());
}

/// The `SparkConnect` member of a served read of the session `id`'s endpoint.
async fn session_endpoint(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let body = ok(router, OPERATION, &json!({ "SessionId": id })).await;
    body.get("SparkConnect")
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: the answer must report SparkConnect, got {body}"))
}

/// The authority of the base this emulator is reached at in a test: the unserved base with its
/// scheme taken off, which is what a connection string carries under its own scheme.
fn served_authority() -> String {
    UNSERVED_URL_BASE
        .split_once("://")
        .map(|(_scheme, authority)| authority.to_string())
        .unwrap_or_else(|| panic!("the emulator's base names a scheme, got {UNSERVED_URL_BASE}"))
}

/// The session a connection string names, read back out of it: the `session_id` parameter of a
/// `sc://<authority>/;name=value` address, percent-decoded.
///
/// Read from the address itself rather than compared against the service's own rendering, so
/// what is asserted is that a client parsing the value finds the session it asked about.
fn session_in(case: &str, url: &str) -> String {
    let authority = served_authority();
    let parameters = url
        .strip_prefix(&format!("{SPARK_CONNECT_SCHEME}{authority}/;"))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a Spark Connect address on this emulator \
                 ({SPARK_CONNECT_SCHEME}{authority}/), got {url:?}"
            )
        });
    let (name, value) = parameters
        .split_once('=')
        .unwrap_or_else(|| panic!("case {case}: expected name=value parameters, got {url:?}"));
    assert_eq!(
        name, "session_id",
        "case {case}: the address must name the session it belongs to, got {url:?}"
    );
    smithy_server_runtime::percent_decode(value)
}

/// THE RULE's address half, asserted on one answer: the endpoint leads back to this emulator
/// under the Spark Connect scheme, names the session it was asked about, and stays inside the
/// published bound of the member that carries it.
fn assert_addresses_this_session(case: &str, endpoint: &Value, id: &str) {
    let url = endpoint
        .get("Url")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: the endpoint must report a Url, got {endpoint}"));
    assert!(
        url.starts_with(SPARK_CONNECT_SCHEME),
        "case {case}: expected a {SPARK_CONNECT_SCHEME} address, got {url:?}"
    );
    assert!(
        url.chars().count() <= MAX_URL_LENGTH,
        "case {case}: the Url must stay inside {MAX_URL_LENGTH} characters, got {} in {url:?}",
        url.chars().count()
    );
    let named = session_in(case, url);
    assert_eq!(
        named, id,
        "case {case}: the address must name the session {id:?} it is the endpoint of, got \
         {named:?} in {url:?}"
    );
}

/// THE RULE's credential half, asserted on one answer: a token was issued, it stays inside the
/// published bound of the member that carries it, and it expires the validity this service
/// gives such a token after the call that issued it.
///
/// `issued_between` are the instants the call was made between, so the expiry is judged against
/// the window the call itself happened in and never against how long anything took.
fn assert_token_expires_after_the_call(
    case: &str,
    endpoint: &Value,
    issued_between: (SystemTime, SystemTime),
) -> String {
    let token = endpoint
        .get("AuthToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case}: the endpoint must report an AuthToken, got {endpoint}")
        });
    assert!(
        !token.is_empty() && token.chars().count() <= MAX_AUTH_TOKEN_LENGTH,
        "case {case}: the AuthToken must be a secret inside {MAX_AUTH_TOKEN_LENGTH} characters, \
         got {} characters",
        token.chars().count()
    );

    let expires_at = endpoint
        .get("AuthTokenExpirationTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the endpoint must report an AuthTokenExpirationTime, got {endpoint}"
            )
        });
    let (before, after) = issued_between;
    let epoch_seconds = |at: SystemTime| {
        at.duration_since(SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs_f64()
    };
    let validity = SPARK_CONNECT_AUTH_TOKEN_VALIDITY.as_secs_f64();
    // Whole milliseconds are the finest resolution this API's wire form carries, so an expiry
    // stamped at the instant the call was made may read one millisecond below it.
    let resolution = Duration::from_millis(1).as_secs_f64();
    let (earliest, latest) = (
        epoch_seconds(before) + validity - resolution,
        epoch_seconds(after) + validity,
    );
    assert!(
        (earliest..=latest).contains(&expires_at),
        "case {case}: the token must expire {validity}s after the call that issued it \
         ({earliest}..={latest}), got {expires_at}"
    );
    token.to_string()
}

// ---------------------------------------------------------------------------
// A session whose runtime is up
// ---------------------------------------------------------------------------

/// A READY Spark Connect session reports an endpoint on THIS emulator naming that session, a
/// token to connect with, and when that token expires — whatever the session's id is made of
/// and whatever runtime it was created with.
#[tokio::test]
async fn a_ready_spark_connect_session_is_issued_an_endpoint() {
    let longest_id = "e".repeat(MAX_ID_LENGTH);
    let rows: [(&str, &str, Value); 5] = [
        ("the shortest id", "s", json!({})),
        ("the longest id", longest_id.as_str(), json!({})),
        (
            "an id whose characters a connection string delimits with",
            "spark connect;endpoint=1",
            json!({}),
        ),
        (
            "a named runtime",
            "sized-session",
            json!({
                "GlueVersion": "5.0",
                "WorkerType": "G.2X",
                "NumberOfWorkers": 5,
                "Description": "a Spark Connect session",
            }),
        ),
        (
            "a DPU capacity",
            "capacity-session",
            json!({ "MaxCapacity": 2.0, "IdleTimeout": 30 }),
        ),
    ];

    for (case, id, extra) in rows {
        let (router, engine) = harness();
        ready_spark_connect_session(&router, &engine, id, extra).await;

        let before = SystemTime::now();
        let endpoint = session_endpoint(&router, case, id).await;
        let after = SystemTime::now();

        assert_addresses_this_session(case, &endpoint, id);
        assert_token_expires_after_the_call(case, &endpoint, (before, after));

        // The read reports an endpoint and changes nothing: the next caller finds the session
        // in the status the clock had put it in, with the same endpoint waiting.
        let read = ok(&router, "GetSession", &json!({ "Id": id })).await;
        assert_eq!(
            read["Session"]["Status"].as_str(),
            Some(STATUS_READY),
            "case {case}: the session must still be {STATUS_READY} after the read, got {read}"
        );
    }
}

/// Two reads of one session report ONE address and a FRESH token each: the address is the
/// session's, so it does not move between reads, while the token is a secret drawn per call.
#[tokio::test]
async fn one_session_keeps_one_address_and_takes_a_fresh_token_per_read() {
    let (router, engine) = harness();
    let id = "repeat-reads";
    ready_spark_connect_session(&router, &engine, id, json!({})).await;

    let case = "two reads of one session";
    let before = SystemTime::now();
    let first = session_endpoint(&router, case, id).await;
    let second = session_endpoint(&router, case, id).await;
    let after = SystemTime::now();

    assert_eq!(
        first["Url"], second["Url"],
        "case {case}: the address of one session must not move between reads, got {first} then \
         {second}"
    );
    let first_token = assert_token_expires_after_the_call(case, &first, (before, after));
    let second_token = assert_token_expires_after_the_call(case, &second, (before, after));
    assert_ne!(
        first_token, second_token,
        "case {case}: every read must issue a token of its own"
    );
}

/// The Region a session was created in is the only one that serves its endpoint: the same id is
/// an entity miss through another Region's endpoint, and the address served names that Region's
/// own session.
#[tokio::test]
async fn an_endpoint_is_served_only_where_the_session_was_created() {
    let (router, engine) = harness();
    let id = "regional-session";
    ready_spark_connect_session(&router, &engine, id, json!({})).await;

    let case = "the Region that holds the session";
    let endpoint = session_endpoint(&router, case, id).await;
    assert_addresses_this_session(case, &endpoint, id);

    let elsewhere = "eu-west-1";
    let (code, body) = call_in_region(&router, elsewhere, OPERATION, &json!({ "SessionId": id }))
        .await;
    assert_eq!(
        code, 400,
        "a session of {REGION} must not be served through {elsewhere}, got {code} with {body}"
    );
    assert!(
        error_code(&body).ends_with("EntityNotFoundException"),
        "expected EntityNotFoundException through {elsewhere}, got {} in {body}",
        error_code(&body)
    );
}

// ---------------------------------------------------------------------------
// A session with no runtime up
// ---------------------------------------------------------------------------

/// A session in any status other than `READY` has no runtime for a client to connect to, so the
/// read is refused with the modelled `IllegalSessionStateException` naming the session and the
/// status it is in, and the record survives the refusal.
///
/// The rows differ along the status and along HOW it was reached: the one a create leaves a
/// session in, the two a stop of this emulator's own takes it through, and the two nothing but
/// a caller's own forcing reaches.
#[tokio::test]
async fn a_session_with_no_running_runtime_has_no_endpoint() {
    for (case, id, status) in [
        ("still being provisioned", "provisioning-session", STATUS_PROVISIONING),
        ("being taken down", "stopping-session", STATUS_STOPPING),
        ("already taken down", "stopped-session", STATUS_STOPPED),
        ("ended by its own timeout", "timed-out-session", STATUS_TIMEOUT),
        ("whose runtime never came up", "failed-session", STATUS_FAILED),
    ] {
        let (router, engine) = harness();
        create_session(&router, id, json!({ "SessionType": TYPE_SPARK_CONNECT })).await;
        match status {
            // A create leaves the session being provisioned, with the status the clock owes it
            // still ahead: nothing is made due.
            STATUS_PROVISIONING => {}
            // A stop of a session whose runtime is up takes it down: it reports being taken
            // down until the instant the clock owes it the status it comes to rest in, so the
            // read of a stopped session is the SAME stop with that instant already past.
            STATUS_STOPPING | STATUS_STOPPED => {
                set_session_due(&engine, id, already_past());
                ok(&router, "StopSession", &json!({ "Id": id })).await;
                if status == STATUS_STOPPED {
                    set_session_due(&engine, id, already_past());
                }
            }
            // The statuses nothing but a caller reaches, so the rule is asserted over the whole
            // modelled enum and not only over the statuses a create and a stop reach.
            _ => force_session_status(&engine, id, status),
        }

        let (code, body) = call(&router, OPERATION, &json!({ "SessionId": id })).await;
        assert_eq!(
            code, 400,
            "case {case}: a session in {status} has no endpoint, got {code} with {body}"
        );
        assert!(
            error_code(&body).ends_with("IllegalSessionStateException"),
            "case {case}: expected IllegalSessionStateException for a {status} session, got {} \
             in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::session_not_ready(id, status),
            "case {case}: the refusal must name the session and the status it is in, got {body}"
        );
        assert!(
            stored_session(&engine, REGION, id),
            "case {case}: the refusal must leave the session {id} stored"
        );
        let read = ok(&router, "GetSession", &json!({ "Id": id })).await;
        assert_eq!(
            read["Session"]["Status"].as_str(),
            Some(status),
            "case {case}: the session must still report {status} after the refusal, got {read}"
        );
    }
}

/// The very same read is refused while the session is still being provisioned and served once
/// the clock has finished provisioning it: what the read is judged on is the status the clock
/// had already reached, not the one the record was written with.
#[tokio::test]
async fn the_clock_decides_when_an_endpoint_is_issued() {
    let (router, engine) = harness();
    let id = "settling-session";
    create_session(&router, id, json!({ "SessionType": TYPE_SPARK_CONNECT })).await;

    let (code, body) = call(&router, OPERATION, &json!({ "SessionId": id })).await;
    assert_eq!(
        code, 400,
        "a session still being provisioned has no endpoint, got {code} with {body}"
    );
    assert_eq!(
        error_message(&body),
        messages::session_not_ready(id, STATUS_PROVISIONING),
        "the refusal must name the session and the status it is in, got {body}"
    );

    set_session_due(&engine, id, already_past());
    let case = "once provisioning has finished";
    let endpoint = session_endpoint(&router, case, id).await;
    assert_addresses_this_session(case, &endpoint, id);
}

// ---------------------------------------------------------------------------
// A session of the other type
// ---------------------------------------------------------------------------

/// A session that is not a Spark Connect session exposes no such interface, so the read is
/// refused as invalid input naming the type the session IS — whether the create named that type
/// or left it to the default.
#[tokio::test]
async fn a_session_of_the_other_type_has_no_spark_connect_endpoint() {
    for (case, id, extra) in [
        ("the type the create named", "livy-session", json!({ "SessionType": TYPE_LIVY })),
        ("the type a create naming none is given", "default-session", json!({})),
    ] {
        let (router, engine) = harness();
        create_session(&router, id, extra).await;
        set_session_due(&engine, id, already_past());

        let (code, body) = call(&router, OPERATION, &json!({ "SessionId": id })).await;
        assert_eq!(
            code, 400,
            "case {case}: a {TYPE_LIVY} session has no Spark Connect endpoint, got {code} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException for a {TYPE_LIVY} session, got {} in \
             {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::session_has_no_spark_connect_endpoint(TYPE_LIVY),
            "case {case}: the refusal must name the type the session is, got {body}"
        );
        // The session itself is untouched: it is a session of the other kind, not a broken one.
        let read = ok(&router, "GetSession", &json!({ "Id": id })).await;
        assert_eq!(
            read["Session"]["SessionType"].as_str(),
            Some(TYPE_LIVY),
            "case {case}: the session must still report its own type, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// An id holding no session
// ---------------------------------------------------------------------------

/// An `Id` this endpoint resolves no session from is refused as the modelled entity miss,
/// worded as this surface words a `SessionId` that resolved to nothing, rather than handed an
/// address for a session that is not there.
#[tokio::test]
async fn an_id_holding_no_session_is_a_miss() {
    let (router, engine) = harness();
    // A session this endpoint DOES hold throughout, so each refusal below is about the id the
    // request carried and not about an endpoint holding no sessions at all.
    ready_spark_connect_session(&router, &engine, "endpoint-held", json!({})).await;
    // One that was created and then deleted, so its id resolves to nothing again.
    ready_spark_connect_session(&router, &engine, "endpoint-deleted", json!({})).await;
    ok(&router, "DeleteSession", &json!({ "Id": "endpoint-deleted" })).await;

    let longest_absent = "m".repeat(MAX_ID_LENGTH);
    for (case, id) in [
        ("an id nothing created", "endpoint-absent"),
        ("an id whose session was deleted", "endpoint-deleted"),
        ("an id of the longest form", longest_absent.as_str()),
    ] {
        let (code, body) = call(&router, OPERATION, &json!({ "SessionId": id })).await;
        assert_eq!(
            code, 400,
            "case {case}: an id holding no session must be a miss, got {code} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::session_not_found(id),
            "case {case}: the refusal must name the session that resolved to nothing, got \
             {body}"
        );
    }
}
