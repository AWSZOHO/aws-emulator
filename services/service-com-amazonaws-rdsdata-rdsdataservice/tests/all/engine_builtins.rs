// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN FUNCTIONS of the engine a Data API cluster runs, over the real wire: the
//! string and digest functions a statement computes with, and the one that makes the session
//! WAIT — which is how a statement outruns what one call may spend and earns the modelled
//! `StatementTimeoutException`.
//!
//! Every call goes through the router, so routing, restJson1 deserialization, the handler and
//! serialization are all exercised; the client harness is the one `sql_data_api` builds.

use std::time::Duration;

use serde_json::json;

use crate::sql_data_api::{error_code, number, parameter, DataApi};

/// RULE: a statement runs in the dialect of the engine the addressed cluster RUNS, so a
/// function that engine's own reference documents as a built-in is a function the statement
/// may CALL — its value computed by the engine from the arguments the statement passed — and
/// not an undefined function.
///
/// The rows span the string and digest built-ins the engine behind this data plane does not
/// carry: the ones that slice a value, the one that measures where a substring is, the ones
/// that pad, trim, reverse, split and capitalise, and the digest. Each case is one input of
/// the class the rule generalises over, over a value the DATABASE holds as well as over a
/// literal.
#[tokio::test]
async fn a_statement_calls_the_builtins_the_clusters_engine_documents() {
    let api = DataApi::new();
    api.run(json!({"sql": "CREATE TABLE payload (id INT PRIMARY KEY, body TEXT NOT NULL)"}))
        .await;
    api.run(json!({
        "sql": "INSERT INTO payload (id, body) VALUES (:id, :body)",
        "parameters": [
            parameter("id", json!({"longValue": 1})),
            parameter("body", json!({"stringValue": "abcdef"})),
        ],
    }))
    .await;

    // (case, the statement, the records it must answer with)
    // The digest is checked against a PUBLISHED vector — the MD5 of "abc" from RFC 1321's own
    // test suite — so the value is the digest and not whatever this emulator computes.
    let rows = [
        (
            "the first characters of a stored value",
            "SELECT left(body, 3) AS head FROM payload WHERE id = 1",
            json!([[{"stringValue": "abc"}]]),
        ),
        (
            "the last characters of a stored value",
            "SELECT right(body, 2) AS tail FROM payload WHERE id = 1",
            json!([[{"stringValue": "ef"}]]),
        ),
        (
            "all but the last characters of a stored value",
            "SELECT left(body, -4) AS head FROM payload WHERE id = 1",
            json!([[{"stringValue": "ab"}]]),
        ),
        (
            "the digest of a stored value's first characters",
            "SELECT md5(left(body, 3)) AS digest FROM payload WHERE id = 1",
            json!([[{"stringValue": "900150983cd24fb0d6963f7d28e17f72"}]]),
        ),
        (
            "the length of a stored value beside its digest",
            "SELECT length(body) AS size, md5(left(body, 3)) AS digest FROM payload \
             WHERE id = 1",
            json!([[
                {"longValue": 6},
                {"stringValue": "900150983cd24fb0d6963f7d28e17f72"},
            ]]),
        ),
        (
            "a value padded to a width",
            "SELECT lpad('7', 3, '0') AS padded",
            json!([[{"stringValue": "007"}]]),
        ),
        (
            "a value padded with the default fill",
            "SELECT rpad('7', 3) AS padded",
            json!([[{"stringValue": "7  "}]]),
        ),
        (
            "a value trimmed at both ends",
            "SELECT btrim('xxhixx', 'x') AS trimmed",
            json!([[{"stringValue": "hi"}]]),
        ),
        (
            "a value reversed",
            "SELECT reverse('abc') AS backwards",
            json!([[{"stringValue": "cba"}]]),
        ),
        (
            "a field of a delimited value",
            "SELECT split_part('a,b,c', ',', 2) AS field",
            json!([[{"stringValue": "b"}]]),
        ),
        (
            "where a substring starts",
            "SELECT strpos('high', 'ig') AS found",
            json!([[{"longValue": 2}]]),
        ),
        (
            "a value's words capitalised",
            "SELECT initcap('hi THERE') AS titled",
            json!([[{"stringValue": "Hi There"}]]),
        ),
        (
            "the character a code point names",
            "SELECT chr(65) AS named",
            json!([[{"stringValue": "A"}]]),
        ),
        (
            "a number in hexadecimal",
            "SELECT to_hex(255) AS digits",
            json!([[{"stringValue": "ff"}]]),
        ),
    ];
    for (case, sql, expected) in rows {
        let answered = api.run(json!({"sql": sql})).await;
        assert_eq!(
            answered["records"], expected,
            "case {case}: expected {expected} from {sql:?}, got {answered}"
        );
    }

    // And the stored value is exactly what it was: every one of those functions READ it.
    let stored = api
        .run(json!({"sql": "SELECT body FROM payload WHERE id = 1"}))
        .await;
    assert_eq!(
        stored["records"],
        json!([[{"stringValue": "abcdef"}]]),
        "case after the reads: the stored value must be unchanged, got {stored}"
    );
}

/// RULE: a statement that outruns what ONE CALL may spend on the engine is refused with the
/// modelled `StatementTimeoutException` (HTTP 400), carrying the server's own cancellation
/// sentence for a statement its statement timeout cancelled — and a BATCH refused that way
/// applies none of its parameter sets, a batch being one unit of work.
///
/// The rows differ along the operation the statement reaches the data plane through — one
/// statement, a batch of parameter sets, and a statement inside a transaction — the statement
/// being the engine's own waiting built-in, which is what a client uses to hold a session
/// open.
#[tokio::test]
async fn a_statement_that_outruns_the_calls_budget_is_the_modelled_timeout() {
    const CANCELLED: &str =
        service_com_amazonaws_rdsdata_rdsdataservice::state::STATEMENT_TIMEOUT_MESSAGE;
    // Far longer than any budget one call has, so only the limit can end it.
    const WAIT_SECONDS: i64 = 70;

    let api = DataApi::new();
    // The limit a call is terminated at is the API's own documented one; these cases are about
    // a statement that outruns it, so the suite shortens it rather than waiting for it.
    api.shorten_the_call_limit(Duration::from_secs(2));
    api.run(json!({"sql": "CREATE TABLE ledger_rows (id INT)"}))
        .await;

    // One statement that waits.
    let (status, cancelled) = api
        .execute(json!({
            "sql": "SELECT :id AS id FROM (SELECT pg_sleep(:pause)) AS wait",
            "parameters": [
                parameter("id", json!({"longValue": 1})),
                parameter("pause", json!({"longValue": WAIT_SECONDS})),
            ],
        }))
        .await;
    assert_eq!(
        (status, error_code(&cancelled), cancelled["message"].clone()),
        (400, "StatementTimeoutException", json!(CANCELLED)),
        "case a single waiting statement: expected 400 StatementTimeoutException and \
         {CANCELLED:?}, got {status} {cancelled}"
    );

    // A batch whose parameter sets wait: refused the same way, and NOTHING of it applied.
    let (status, batch) = api
        .batch(json!({
            "sql": "INSERT INTO ledger_rows (id) SELECT :id FROM (SELECT pg_sleep(:pause)) AS wait",
            "parameterSets": [
                [
                    parameter("id", json!({"longValue": 1})),
                    parameter("pause", json!({"longValue": 0})),
                ],
                [
                    parameter("id", json!({"longValue": 2})),
                    parameter("pause", json!({"longValue": WAIT_SECONDS})),
                ],
            ],
        }))
        .await;
    assert_eq!(
        (status, error_code(&batch), batch["message"].clone()),
        (400, "StatementTimeoutException", json!(CANCELLED)),
        "case a waiting batch: expected 400 StatementTimeoutException and {CANCELLED:?}, got \
         {status} {batch}"
    );
    let counted = api
        .run(json!({"sql": "SELECT count(*) AS stored FROM ledger_rows"}))
        .await;
    assert_eq!(
        counted["records"],
        json!([[{"longValue": 0}]]),
        "case a waiting batch: no row of a cancelled batch may be committed, got {counted}"
    );

    // And a statement of a TRANSACTION: the same refusal, the transaction's own statement
    // having failed.
    let transaction = api.begin_transaction(None).await;
    let (status, inside) = api
        .execute(json!({
            "transactionId": transaction,
            "sql": "SELECT pg_sleep(:pause) AS waited",
            "parameters": [parameter("pause", json!({"longValue": WAIT_SECONDS}))],
        }))
        .await;
    assert_eq!(
        (status, error_code(&inside), inside["message"].clone()),
        (400, "StatementTimeoutException", json!(CANCELLED)),
        "case a waiting statement in a transaction: expected 400 StatementTimeoutException and \
         {CANCELLED:?}, got {status} {inside}"
    );

    // The data plane is still there afterwards: nothing was left holding it.
    let served = api.run(json!({"sql": "SELECT 1 AS one"})).await;
    assert_eq!(
        served["records"],
        json!([[{"longValue": 1}]]),
        "case after the cancellations: the data plane must still answer, got {served}"
    );
}

/// RULE: a wait SHORTER than what one call may spend on the engine is served, the statement
/// answering with the value the engine's own built-in answers for a wait that finished — so
/// the built-in is a function a client can use and not one that always fails.
#[tokio::test]
async fn a_wait_inside_the_calls_budget_is_served() {
    let api = DataApi::new();
    let waited = api
        .run(json!({
            "sql": "SELECT count(*) AS waits FROM (SELECT pg_sleep(:pause)) AS wait",
            "parameters": [parameter("pause", json!({"doubleValue": 0.01}))],
        }))
        .await;
    assert_eq!(
        waited["records"],
        json!([[{"longValue": 1}]]),
        "case a wait inside the budget: the statement must be served, got {waited}"
    );
}

/// RULE: a SET-RETURNING function the cluster's engine documents is read in the `FROM` clause
/// like a relation, so the rows it generates are the values between its bounds — under the
/// name the engine puts the relation and its column in scope by.
///
/// The rows span what a client builds a series for: counting it, reading its values, filling a
/// table from it and sizing a value with it, over both the bare name and an alias.
#[tokio::test]
async fn a_statement_reads_rows_from_the_series_the_engine_generates() {
    let api = DataApi::new();
    api.run(json!({"sql": "CREATE TABLE numbered (n INT)"}))
        .await;

    // (case, the statement, the records it must answer with)
    let rows = [
        (
            "the values of a series",
            "SELECT generate_series FROM generate_series(1, 3)",
            json!([
                [{"longValue": 1}],
                [{"longValue": 2}],
                [{"longValue": 3}],
            ]),
        ),
        (
            "how many values a series has",
            "SELECT count(*) AS n FROM generate_series(1, 100)",
            json!([[{"longValue": 100}]]),
        ),
        (
            "a series under an alias of its own",
            "SELECT sum(s.i) AS total FROM generate_series(1, 4) AS s(i)",
            json!([[{"longValue": 10}]]),
        ),
        (
            "a series with a step of its own",
            "SELECT count(*) AS n FROM generate_series(0, 10, 5)",
            json!([[{"longValue": 3}]]),
        ),
    ];
    for (case, sql, expected) in rows {
        let answered = api.run(json!({"sql": sql})).await;
        assert_eq!(
            answered["records"], expected,
            "case {case}: expected {expected} from {sql:?}, got {answered}"
        );
    }

    // What a client builds a series FOR: rows of a table, and a value sized by one — the shape
    // the Data API's own 1 MB result limit is reached with.
    let filled = api
        .run(json!({
            "sql": "INSERT INTO numbered (n) SELECT generate_series FROM generate_series(1, 50)",
        }))
        .await;
    assert_eq!(
        number(&filled, "numberOfRecordsUpdated"),
        50,
        "case a table filled from a series: expected 50 rows stored, got {filled}"
    );
    let sized = api
        .run(json!({
            "sql": "SELECT length(string_agg(md5(CAST(generate_series AS TEXT)), '')) AS size \
                    FROM generate_series(1, 64)",
        }))
        .await;
    assert_eq!(
        sized["records"],
        // 64 digests of 32 hexadecimal digits each.
        json!([[{"longValue": 2048}]]),
        "case a value sized by a series: got {sized}"
    );
}

/// RULE: a session that is WAITING holds no database — both engines' built-in "makes the
/// current session's process sleep", and the server goes on serving every other session — so a
/// statement of another call is served while one call's statement sleeps, rather than queueing
/// behind it.
#[tokio::test]
async fn a_sleeping_session_holds_no_database() {
    let api = std::sync::Arc::new(DataApi::new());
    // The sleeping call is ended by the call limit, which the suite shortens rather than
    // waiting for the documented one.
    api.shorten_the_call_limit(Duration::from_secs(2));
    api.run(json!({"sql": "CREATE TABLE pets (id INT)"})).await;

    let sleeping = {
        let api = std::sync::Arc::clone(&api);
        tokio::spawn(async move {
            api.execute(json!({"sql": "SELECT pg_sleep(70) AS waited"}))
                .await
        })
    };
    // Let the sleeping call reach the data plane before the other one asks for it.
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }

    let served = api
        .run(json!({"sql": "SELECT count(*) AS stored FROM pets"}))
        .await;
    assert_eq!(
        served["records"],
        json!([[{"longValue": 0}]]),
        "case a statement beside a sleeping one: it must be served, got {served}"
    );
    assert!(
        !sleeping.is_finished(),
        "case a statement beside a sleeping one: it must be served WHILE the other call is \
         still sleeping, not after it"
    );

    let (status, cancelled) = sleeping
        .await
        .unwrap_or_else(|joined| panic!("the sleeping call: {joined}"));
    assert_eq!(
        (status, error_code(&cancelled)),
        (400, "StatementTimeoutException"),
        "case the sleeping call itself: expected the modelled timeout, got {status} {cancelled}"
    );
}

/// RULE: `continueAfterTimeout` asks for the statement to "continue running … after the call
/// times out", so the work a statement was performing SURVIVES the refusal the call limit
/// earned, and what the refusal reports is the CALL having timed out rather than the engine
/// cancelling the statement — while the member's default stops the statement, which is the
/// cancellation, leaving nothing of it behind.
///
/// The rows are the member's two values, over a statement that DEFINES something (what the
/// member's own documentation recommends continuing) and outruns the limit.
#[tokio::test]
async fn a_statement_goes_on_past_the_timeout_where_the_request_asks() {
    const CANCELLED: &str =
        service_com_amazonaws_rdsdata_rdsdataservice::state::STATEMENT_TIMEOUT_MESSAGE;
    const TIMED_OUT: &str =
        service_com_amazonaws_rdsdata_rdsdataservice::state::CALL_TIMED_OUT_MESSAGE;

    let api = DataApi::new();
    // As above: the case is about a statement that outruns the call limit, so the suite
    // shortens it rather than waiting for the documented one.
    api.shorten_the_call_limit(Duration::from_secs(2));

    // (case, what the request asks for, the table the definition creates, whether it survives,
    //  the sentence the refusal carries)
    for (case, carries_on, table, survives, message) in [
        (
            "the statement stops when the call times out",
            false,
            "stopped_short",
            false,
            CANCELLED,
        ),
        (
            "the statement goes on after the call times out",
            true,
            "carried_on",
            true,
            TIMED_OUT,
        ),
    ] {
        let (status, cancelled) = api
            .execute(json!({
                "sql": format!("CREATE TABLE {table} AS SELECT pg_sleep(70) AS waited"),
                "continueAfterTimeout": carries_on,
            }))
            .await;
        assert_eq!(
            (status, error_code(&cancelled), cancelled["message"].clone()),
            (400, "StatementTimeoutException", json!(message)),
            "case {case}: expected 400 StatementTimeoutException and {message:?}, got {status} \
             {cancelled}"
        );

        // What the definition was performing: there, or not, according to the member.
        let (status, read) = api
            .execute(json!({"sql": format!("SELECT count(*) AS rows FROM {table}")}))
            .await;
        assert_eq!(
            status == 200,
            survives,
            "case {case}: expected the defined table to {}, got {status} {read}",
            match survives {
                true => "survive the refusal",
                false => "be left undefined",
            }
        );
    }
}
