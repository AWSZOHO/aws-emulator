// SPDX-License-Identifier: CC0-1.0

//! SERVER-SIDE SCRIPTING on the endpoint the control plane publishes for a cache: the
//! `SCRIPT` / `EVAL` / `EVALSHA` family, driven over a real RESP socket.
//!
//! The rule under test: a cache node this service publishes an endpoint for serves the
//! scripting family of the engine it runs — `SCRIPT LOAD` answers a BULK STRING carrying the
//! SHA-1 of the body it was handed and keeps that body under that digest, `SCRIPT EXISTS`
//! reports what the node holds, `EVALSHA` RUNS the body a digest names against the node's own
//! keyspace (and is refused `NOSCRIPT` for a digest the node does not hold), `EVAL` carries
//! the body itself and leaves the node holding it, `SCRIPT FLUSH` leaves it holding none, the
//! READ-ONLY form of `EVAL` / `EVALSHA` refuses the writes a body calls, and the value a body
//! returns is answered as the reply its own type converts to.
//!
//! The rows span the ENGINE the cache runs, because the family belongs to the engine and not
//! to one of them, and the arms within a row span what the rule generalises over: a body
//! submitted by content against one named by digest, a digest the node holds against one it
//! does not, a body that compiles against one that does not, each type a body can return, and
//! the two counts a request can get wrong. What each value converts to, what a script can and
//! cannot reach, and the bounds one run is held to are pinned beside the interpreter itself
//! (the unit tests of the cache data plane's scripting module); what this suite adds is that a
//! CLIENT of the published endpoint reaches all of it.
//!
//! Every assertion goes over the socket the core opened for the cache, dialled at the address
//! the control plane published. Nothing here sleeps and nothing reaches into the service's
//! state.

use sha1::{Digest, Sha1};

use crate::cache_data_plane::{command, endpoint_of, open_in_vpc, Resp};
use crate::harness::{cluster_create_params, params, poll_until, Emulator, REGION};

/// The body the flow loads and runs: it writes both keys it was handed and returns one value
/// of each of the three shapes the engine's conversion has to tell apart — a number, a string
/// and an error table.
const BODY: &str = "redis.call('SET', KEYS[1], ARGV[1]) \
                    redis.call('SET', KEYS[2], ARGV[2]) \
                    return {1, 'two', {err='boom'}}";

/// A second body, never loaded by digest, which is what proves that running one by content
/// leaves the node holding it.
const COUNTING_BODY: &str = "return redis.call('INCR', KEYS[1])";

/// A body that is not a script at all: it does not compile.
const NOT_A_SCRIPT: &str = "return (";

/// The digest of `body`, as a client of a cache computes it for itself: the SHA-1 of the
/// body's bytes, in lowercase hexadecimal. A client that loaded a script addresses it by this,
/// so it is computed here rather than read off the reply under test.
fn digest_of(body: &str) -> String {
    let mut hash = Sha1::new();
    hash.update(body.as_bytes());
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Create one cache cluster, wait until the clock has made it `available`, and answer the
/// endpoint it publishes for its one node.
async fn available_cache(emulator: &Emulator, id: &str, engine: &str) -> (String, String) {
    let created = emulator
        .call(
            "CreateCacheCluster",
            &cluster_create_params(id, &[("Engine", engine)]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {engine:?}: the cluster {id} must be created, got {} {}",
        created.status, created.body
    );
    let described = poll_until(
        emulator,
        REGION,
        id,
        "the cluster reaching available with its node provisioned",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", id), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some("available"),
    )
    .await;
    endpoint_of(
        &described,
        "CacheNodes/CacheNode/Endpoint/Address",
        "CacheNodes/CacheNode/Endpoint/Port",
        id,
    )
}

/// Drive the whole scripting flow against the cache `id` runs on `engine`.
async fn scripting_on(emulator: &Emulator, id: &str, engine: &str) {
    let (address, port) = available_cache(emulator, id, engine).await;
    let case = engine;
    // Opened through the register of the data planes this emulator serves, as a client inside
    // the cache's VPC reaches it.
    let mut session = open_in_vpc(emulator, case, &address, &port).await;

    // A body a client loads is NAMED by its content: the reply is a bulk string carrying the
    // SHA-1 of the bytes the client sent, which is the name the client itself computed.
    let named = command(case, &mut session, &["SCRIPT", "LOAD", BODY]).await;
    let expected = digest_of(BODY);
    assert_eq!(
        named,
        Resp::Bulk(expected.clone()),
        "case {case}: SCRIPT LOAD must answer the SHA-1 of the body as a bulk string, got \
         {named:?}"
    );
    assert!(
        expected.len() == 40
            && expected
                .chars()
                .all(|character| character.is_ascii_hexdigit() && !character.is_uppercase()),
        "case {case}: the digest must be 40 lowercase hexadecimal characters, got {expected:?}"
    );
    // Loading the same body again is the same script under the same name.
    let again = command(case, &mut session, &["SCRIPT", "LOAD", BODY]).await;
    assert_eq!(
        again,
        Resp::Bulk(expected.clone()),
        "case {case}: the same body must keep the same name, got {again:?}"
    );

    // What the node holds, and what it does not: one integer per digest asked about.
    let absent = "0".repeat(40);
    let holds = command(
        case,
        &mut session,
        &["SCRIPT", "EXISTS", &expected, &absent],
    )
    .await;
    assert_eq!(
        holds,
        Resp::Array(vec![Resp::Integer(1), Resp::Integer(0)]),
        "case {case}: SCRIPT EXISTS must report what the node holds, got {holds:?}"
    );

    // RUNNING it by name: the body's own writes land, and the value it returned is answered as
    // the reply each of its elements converts to.
    let ran = command(
        case,
        &mut session,
        &[
            "EVALSHA",
            &expected,
            "2",
            "script:first",
            "script:second",
            "one",
            "two",
        ],
    )
    .await;
    assert_eq!(
        ran,
        Resp::Array(vec![
            Resp::Integer(1),
            Resp::Bulk("two".to_string()),
            Resp::Error("boom".to_string()),
        ]),
        "case {case}: the value the body returned must be answered as the reply it converts \
         to, got {ran:?}"
    );
    for (key, written) in [("script:first", "one"), ("script:second", "two")] {
        let read = command(case, &mut session, &["GET", key]).await;
        assert_eq!(
            read,
            Resp::Bulk(written.to_string()),
            "case {case}: the write the script made to {key} must be what a client reads, got \
             {read:?}"
        );
    }

    // A digest the node does not hold runs nothing: the engine's own NOSCRIPT, which is what a
    // client's script-cache handling reloads on.
    let unknown = command(case, &mut session, &["EVALSHA", &absent, "0"]).await;
    assert_eq!(
        unknown.error_code(),
        Some("NOSCRIPT"),
        "case {case}: a digest the node does not hold must be refused NOSCRIPT, got {unknown:?}"
    );

    // A body submitted BY CONTENT runs too, and leaves the node holding it: the digest of a
    // body a client only ever EVALed names it afterwards.
    let counted = command(
        case,
        &mut session,
        &["EVAL", COUNTING_BODY, "1", "script:count"],
    )
    .await;
    assert_eq!(
        counted,
        Resp::Integer(1),
        "case {case}: EVAL must run the body it carries, got {counted:?}"
    );
    let counting = digest_of(COUNTING_BODY);
    let by_digest = command(
        case,
        &mut session,
        &["EVALSHA", &counting, "1", "script:count"],
    )
    .await;
    assert_eq!(
        by_digest,
        Resp::Integer(2),
        "case {case}: a body the node ran must be one it holds, got {by_digest:?}"
    );

    // A body that is not a script is refused, by either route, and the node holds nothing for
    // it.
    for verb in ["SCRIPT", "EVAL"] {
        let refused = match verb {
            "SCRIPT" => command(case, &mut session, &["SCRIPT", "LOAD", NOT_A_SCRIPT]).await,
            _eval => command(case, &mut session, &["EVAL", NOT_A_SCRIPT, "0"]).await,
        };
        let Resp::Error(message) = &refused else {
            panic!("case {case}: {verb} must refuse a body that does not compile, got {refused:?}");
        };
        assert!(
            message.starts_with("ERR Error compiling script"),
            "case {case}: {verb} must refuse it as a body that does not compile, got {message:?}"
        );
    }
    let never_held = command(
        case,
        &mut session,
        &["SCRIPT", "EXISTS", &digest_of(NOT_A_SCRIPT)],
    )
    .await;
    assert_eq!(
        never_held,
        Resp::Array(vec![Resp::Integer(0)]),
        "case {case}: a body that does not compile may not be held, got {never_held:?}"
    );

    // The counts a request can get wrong, each with the engine's own sentence.
    let gates: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "a negative count of keys",
            vec!["EVAL", "return 1", "-1"],
            "ERR Number of keys can't be negative",
        ),
        (
            "more keys than the request carries",
            vec!["EVAL", "return 1", "3", "only:one"],
            "ERR Number of keys can't be greater than number of args",
        ),
        (
            "a count that is not a number",
            vec!["EVAL", "return 1", "many"],
            "ERR value is not an integer or out of range",
        ),
    ];
    for (arm, sent, expected) in gates {
        let refused = command(case, &mut session, &sent).await;
        assert_eq!(
            refused,
            Resp::Error(expected.to_string()),
            "case {case}, {arm}: {sent:?} must be refused {expected:?}, got {refused:?}"
        );
    }

    // What a body returns, per type, over the wire: the conversion a client's parser reads.
    let returns: Vec<(&str, &str, Resp)> = vec![
        ("an integer", "return 7", Resp::Integer(7)),
        ("a string", "return 'text'", Resp::Bulk("text".to_string())),
        ("true", "return true", Resp::Integer(1)),
        ("false", "return false", Resp::Nil),
        (
            "a status reply",
            "return redis.status_reply('DONE')",
            Resp::Status("DONE".to_string()),
        ),
        (
            "a nested array",
            "return {{1, 2}, 'three'}",
            Resp::Array(vec![
                Resp::Array(vec![Resp::Integer(1), Resp::Integer(2)]),
                Resp::Bulk("three".to_string()),
            ]),
        ),
        (
            "the keys and arguments the request carried",
            "return {KEYS[1], ARGV[1]}",
            Resp::Array(vec![
                Resp::Bulk("script:first".to_string()),
                Resp::Bulk("one".to_string()),
            ]),
        ),
        (
            "a command the engine lets a script call and this cache does not serve to one",
            "return redis.call('INFO')",
            Resp::Error(
                "ERR this cache answers 'info' out of the session's own state, which a script \
                 does not have"
                    .to_string(),
            ),
        ),
        (
            "a command the engine itself does not let a script call",
            "return redis.call('MULTI')",
            Resp::Error("ERR This Redis command is not allowed from script".to_string()),
        ),
    ];
    for (arm, body, expected) in returns {
        let answered = command(
            case,
            &mut session,
            &["EVAL", body, "1", "script:first", "one"],
        )
        .await;
        assert_eq!(
            answered, expected,
            "case {case}, {arm}: {body:?} must be answered {expected:?}, got {answered:?}"
        );
    }

    // The READ-ONLY form of the same two commands: a body that only reads runs, and a write it
    // calls is refused whatever this node allows — by either route, the body itself or its
    // digest.
    let reading = command(
        case,
        &mut session,
        &["EVAL_RO", "return redis.call('GET', KEYS[1])", "1", "script:first"],
    )
    .await;
    assert_eq!(
        reading,
        Resp::Bulk("one".to_string()),
        "case {case}: a read-only run that only reads must run, got {reading:?}"
    );
    let writing_body = "return redis.call('SET', KEYS[1], 'rewritten')";
    let loaded = command(case, &mut session, &["SCRIPT", "LOAD", writing_body]).await;
    assert_eq!(
        loaded,
        Resp::Bulk(digest_of(writing_body)),
        "case {case}: the body under test must be loaded, got {loaded:?}"
    );
    for verb in ["EVAL_RO", "EVALSHA_RO"] {
        let submitted = if verb == "EVAL_RO" {
            writing_body.to_string()
        } else {
            digest_of(writing_body)
        };
        let refused = command(case, &mut session, &[verb, &submitted, "1", "script:first"]).await;
        assert_eq!(
            refused,
            Resp::Error("ERR Write commands are not allowed from read-only scripts.".to_string()),
            "case {case}: {verb} must refuse the write the body calls, got {refused:?}"
        );
    }
    let untouched = command(case, &mut session, &["GET", "script:first"]).await;
    assert_eq!(
        untouched,
        Resp::Bulk("one".to_string()),
        "case {case}: a refused write may leave nothing behind, got {untouched:?}"
    );

    // The two subcommands of the family this cache does not serve, each answered for what it
    // is rather than as a subcommand that does not exist: with no run in flight, a kill is the
    // engine's own NOTBUSY.
    let killed = command(case, &mut session, &["SCRIPT", "KILL"]).await;
    assert_eq!(
        killed.error_code(),
        Some("NOTBUSY"),
        "case {case}: SCRIPT KILL with nothing running must answer NOTBUSY, got {killed:?}"
    );
    let debugged = command(case, &mut session, &["SCRIPT", "DEBUG", "YES"]).await;
    let Resp::Error(message) = &debugged else {
        panic!("case {case}: SCRIPT DEBUG must be refused, got {debugged:?}");
    };
    assert!(
        message.contains("debugger"),
        "case {case}: SCRIPT DEBUG must say this cache does not serve it, got {message:?}"
    );

    // A flush leaves the node holding no script: the digests it answered before name nothing,
    let flushed = command(case, &mut session, &["SCRIPT", "FLUSH"]).await;
    assert_eq!(
        flushed,
        Resp::Status("OK".to_string()),
        "case {case}: SCRIPT FLUSH must answer OK, got {flushed:?}"
    );
    let after_flush = command(
        case,
        &mut session,
        &["SCRIPT", "EXISTS", &expected, &counting],
    )
    .await;
    assert_eq!(
        after_flush,
        Resp::Array(vec![Resp::Integer(0), Resp::Integer(0)]),
        "case {case}: a flushed node must hold no script, got {after_flush:?}"
    );
    let gone = command(
        case,
        &mut session,
        &["EVALSHA", &expected, "2", "script:first", "script:second", "one", "two"],
    )
    .await;
    assert_eq!(
        gone.error_code(),
        Some("NOSCRIPT"),
        "case {case}: a flushed script must be refused NOSCRIPT, got {gone:?}"
    );
    // And the keyspace the scripts wrote is untouched by the flush: a flush forgets bodies,
    // not data.
    let held = command(case, &mut session, &["GET", "script:first"]).await;
    assert_eq!(
        held,
        Resp::Bulk("one".to_string()),
        "case {case}: a script flush may not touch the keyspace, got {held:?}"
    );
}

#[tokio::test]
async fn a_published_cache_endpoint_serves_the_server_side_scripting_family() {
    let emulator = Emulator::new();
    // The rows: the engine the cache runs. Server-side scripting belongs to the engine the
    // node serves, so a cache of either engine this service offers serves it.
    for (id, engine) in [("scripts-redis", "redis"), ("scripts-valkey", "valkey")] {
        scripting_on(&emulator, id, engine).await;
    }
}

/// RULE, the other half: the family is served to EVERY client the published endpoint accepts a
/// connection from — a client dialling the pair the control plane published over an ordinary
/// socket of this machine reaches the same interpreter over the same keyspace as one inside the
/// cache's own VPC.
#[tokio::test]
async fn an_ordinary_client_of_the_published_endpoint_runs_a_script_too() {
    let emulator = Emulator::new();
    let id = "scripts-dialled";
    let (address, port) = available_cache(&emulator, id, "redis").await;
    let case = "an ordinary socket of this machine";
    let mut session = crate::cache_data_plane::open(case, &address, &port).await;
    let ran = command(case, &mut session, &["EVAL", "return 1", "0"]).await;
    assert_eq!(
        ran,
        Resp::Integer(1),
        "case {case}: a script submitted over the published pair must run, got {ran:?}"
    );
    let wrote = command(
        case,
        &mut session,
        &[
            "EVAL",
            "redis.call('SET', KEYS[1], ARGV[1]) return redis.call('GET', KEYS[1])",
            "1",
            "dialled:key",
            "written",
        ],
    )
    .await;
    assert_eq!(
        wrote,
        Resp::Bulk("written".to_string()),
        "case {case}: the run must reach this cache's own keyspace, got {wrote:?}"
    );
    let read = command(case, &mut session, &["GET", "dialled:key"]).await;
    assert_eq!(
        read,
        Resp::Bulk("written".to_string()),
        "case {case}: what the script wrote must be what a client reads, got {read:?}"
    );
}
