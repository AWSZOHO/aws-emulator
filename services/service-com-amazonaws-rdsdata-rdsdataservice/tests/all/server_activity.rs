// SPDX-License-Identifier: CC0-1.0

//! The view of the SERVER'S OWN ACTIVITY a statement can read, over the real wire: which
//! backends the database reports as running something, and what it reports about each.
//!
//! Every call goes through the router, so routing, restJson1 deserialization, the handler and
//! serialization are all exercised; the client harness is the one `sql_data_api` builds.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::sql_data_api::{parameter, DataApi};

/// RULE: a relation name of `pg_catalog` names a VIEW OF THE SERVER rather than a table the
/// caller created, so `pg_stat_activity` — "one row per server process, showing information
/// related to the current activity of that process" — is served from the sessions this front
/// door is SERVING: the one asking, and every other call still in flight, with the database its
/// call addressed, the backend serving it and the statement it is running. A call that has been
/// answered is in no row of it.
///
/// The rows span the forms the name is written in (bare, qualified, delimited, aliased) and
/// what a client reads the view for: how many backends are running, and whether one of them is
/// running a statement an earlier call left behind.
#[tokio::test]
async fn the_view_of_the_servers_activity_reports_the_backends_there_are() {
    let api = DataApi::new();
    api.run(json!({"sql": "CREATE TABLE pets (id INT, name VARCHAR(32))"}))
        .await;

    // (case, the statement, the count it must answer with)
    let rows = [
        (
            "the bare name of the view",
            "SELECT COUNT(*) AS backends FROM pg_stat_activity",
            1,
        ),
        (
            "the name qualified by the catalog schema",
            "SELECT COUNT(*) AS backends FROM pg_catalog.pg_stat_activity",
            1,
        ),
        (
            "the name delimited",
            "SELECT COUNT(*) AS backends FROM pg_catalog.\"pg_stat_activity\"",
            1,
        ),
        (
            "the view under an alias of its own",
            "SELECT COUNT(*) AS backends FROM pg_stat_activity AS running \
             WHERE running.state = 'active'",
            1,
        ),
        (
            "a backend running a statement of an earlier call",
            "SELECT COUNT(*) AS backends FROM pg_stat_activity \
             WHERE query LIKE 'INSERT INTO pets%'",
            0,
        ),
        (
            "a backend of another database",
            "SELECT COUNT(*) AS backends FROM pg_stat_activity WHERE datname = 'absent'",
            0,
        ),
        (
            "every backend but the one asking",
            "SELECT COUNT(*) AS backends FROM pg_stat_activity WHERE pid <> pg_backend_pid()",
            0,
        ),
    ];
    for (case, sql, expected) in rows {
        let answered = api.run(json!({"sql": sql})).await;
        assert_eq!(
            answered["records"],
            json!([[{"longValue": expected}]]),
            "case {case}: expected {expected} from {sql:?}, got {answered}"
        );
    }

    // What the view reports ABOUT the backend asking: the database the call addressed, the
    // statement the session is running — this one — and the state a session running a statement
    // is in.
    let reported = api
        .run(json!({
            "sql": "SELECT datname, state, query, backend_type FROM pg_stat_activity",
        }))
        .await;
    let row = reported["records"][0].clone();
    assert_eq!(
        (
            row[0]["stringValue"].clone(),
            row[1]["stringValue"].clone(),
            row[3]["stringValue"].clone(),
        ),
        (
            json!("postgres"),
            json!("active"),
            json!("client backend"),
        ),
        "case the asking backend's row: expected the addressed database, an active state and a \
         client backend, got {reported}"
    );
    assert_eq!(
        row[2]["stringValue"],
        json!("SELECT datname, state, query, backend_type FROM pg_stat_activity"),
        "case the asking backend's row: the query it reports is the statement it is running, \
         got {reported}"
    );

    // And the row belongs to the database the call addressed, which a call naming another
    // database reports as its own.
    let elsewhere = api
        .run(json!({
            "database": "shop",
            "sql": "SELECT datname FROM pg_stat_activity",
        }))
        .await;
    assert_eq!(
        elsewhere["records"],
        json!([[{"stringValue": "shop"}]]),
        "case a call naming a database: the backend serves that database, got {elsewhere}"
    );

    // A relation of the catalog schema the server does NOT have is still the relation the
    // database holds none of, so nothing here serves a name by accident.
    let (status, absent) = api
        .execute(json!({"sql": "SELECT * FROM pg_catalog.pg_stat_absent"}))
        .await;
    assert_eq!(
        (status, absent["message"].clone()),
        (
            400,
            json!(
                "ERROR: relation \"pg_catalog.pg_stat_absent\" does not exist; Position: 15; \
                 SQLState: 42P01"
            )
        ),
        "case a catalog relation the server does not have: got {status} {absent}"
    );
}

/// RULE: the view reports the sessions there ARE, so a call still in flight is a row of it for
/// as long as it is being served and no row of it once it has been answered — which is what a
/// client reads it for.
///
/// The case the rule turns on: a second call reads the view WHILE a first call's statement is
/// waiting, so the view must carry both backends and must name the statement the other one is
/// running; once that call has been answered the view carries the asker alone again.
#[tokio::test]
async fn a_call_still_in_flight_is_a_row_of_the_view() {
    let api = Arc::new(DataApi::new());
    // The sleeping call is ended by the call limit, which the suite shortens rather than
    // waiting for the documented one.
    api.shorten_the_call_limit(Duration::from_secs(2));

    let sleeping = {
        let api = Arc::clone(&api);
        tokio::spawn(async move {
            api.execute(json!({
                "sql": "SELECT pg_sleep(:pause) AS waited",
                "parameters": [parameter("pause", json!({"longValue": 70}))],
            }))
            .await
        })
    };
    // Let the sleeping call register its session before the other one reads the view.
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }

    let while_it_runs = api
        .run(json!({
            "sql": "SELECT COUNT(*) AS backends, \
                    COUNT(*) FILTER (WHERE pid <> pg_backend_pid()) AS others \
                    FROM pg_stat_activity WHERE query LIKE '%pg_sleep%'",
        }))
        .await;
    assert_eq!(
        while_it_runs["records"],
        // Both rows name a statement calling the waiting built-in — the other call is running
        // one and this one is asking about it — and exactly one of them is another backend.
        json!([[{"longValue": 2}, {"longValue": 1}]]),
        "case a call in flight: the view must carry the other backend and name the statement it \
         is running, got {while_it_runs}"
    );
    assert!(
        !sleeping.is_finished(),
        "case a call in flight: the view was read WHILE the other call was still being served"
    );

    let _ = sleeping
        .await
        .unwrap_or_else(|joined| panic!("the sleeping call: {joined}"));

    // Answered: its session is gone, so the view carries the asker alone.
    let after = api
        .run(json!({
            "sql": "SELECT COUNT(*) AS backends, \
                    COUNT(*) FILTER (WHERE pid <> pg_backend_pid()) AS others \
                    FROM pg_stat_activity WHERE query LIKE '%pg_sleep%'",
        }))
        .await;
    assert_eq!(
        after["records"],
        // This statement itself is the only row left naming the waiting built-in, and it is the
        // asker's own.
        json!([[{"longValue": 1}, {"longValue": 0}]]),
        "case a call that has been answered: it must be in no row of the view, got {after}"
    );
}

/// RULE: the view carries the columns PostgreSQL's own does, in its own order, so a statement
/// selecting all of them reads them by position as well as by name.
#[tokio::test]
async fn the_view_carries_the_columns_the_server_reports() {
    let api = DataApi::new();
    let selected = api
        .run(json!({
            "sql": "SELECT * FROM pg_stat_activity",
            "includeResultMetadata": true,
        }))
        .await;
    let labels: Vec<Value> = selected["columnMetadata"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|column| column["label"].clone())
        .collect();
    assert_eq!(
        labels,
        vec![
            json!("datname"),
            json!("pid"),
            json!("usename"),
            json!("application_name"),
            json!("wait_event_type"),
            json!("wait_event"),
            json!("state"),
            json!("query"),
            json!("backend_type"),
        ],
        "case every column of the view: expected the server's own columns in its own order, \
         got {selected}"
    );
}
