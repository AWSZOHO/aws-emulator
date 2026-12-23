// SPDX-License-Identifier: CC0-1.0

//! What a statement's time is filed under, end to end over a PostgreSQL session on a DB
//! instance's published endpoint.
//!
//! RULE: a statement's session time is recorded as the ACTIVE SESSION HISTORY the monitoring
//! services report on, split by what the session was waiting for while it ran — the time it
//! spent waiting for the clock inside the statement itself (a `pg_sleep` call) under the wait
//! event PostgreSQL publishes for a sleeping backend, which is the `Timeout` type and its
//! `PgSleep` event, and the rest under the event both engines report for a session that was
//! waiting for nothing, `CPU`. Performance Insights composes a wait event's two halves into
//! one `<type>:<event>` name, so a client grouping load by `db.wait_event` reads
//! `Timeout:PgSleep` for the time a session spent sleeping and `db.wait_event.type` reads
//! `Timeout`.
//!
//! The rows differ along what the rule generalises over: how long the statement waits,
//! whether the wait is the whole statement or part of its predicate, and a statement that
//! waits for nothing at all — whose time is the engine's and is reported as such.
//!
//! The samples are read from the SHARED activity store the data planes write and the
//! monitoring services read ([`::service_common::db_activity_samples`]), which is where those
//! facts exist at all.

use std::time::Duration;

use crate::db_instance_engine_endpoint::{available_instance, master_session, must_run};
use crate::db_instances::{call, emulator_with_engine, expect_ok, text};

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The wait event a sleeping backend's time is filed under, as Performance Insights composes
/// the two halves PostgreSQL publishes for it.
const SLEEPING: (&str, &str) = ("Timeout:PgSleep", "Timeout");

/// The event a session that was waiting for nothing is filed under.
const WORKING: (&str, &str) = ("CPU", "CPU");

/// The table the predicate row below reads.
const SEED: [&str; 2] = [
    "CREATE TABLE waited_rows (id integer PRIMARY KEY, n integer NOT NULL)",
    "INSERT INTO waited_rows (id, n) VALUES (1, 10)",
];

/// One row: a statement, how long of it is a wait for the clock, and the wait event its time
/// must be filed under.
struct Row {
    case: &'static str,
    sql: &'static str,
    /// The seconds the statement asks `pg_sleep` for, zero for a statement that asks for no
    /// wait at all.
    sleeps: f64,
    /// The `(name, type)` of the event the statement's own time is filed under.
    event: (&'static str, &'static str),
}

const ROWS: &[Row] = &[
    Row {
        case: "a statement whose whole value is a wait",
        sql: "SELECT pg_sleep(2)",
        sleeps: 2.0,
        event: SLEEPING,
    },
    Row {
        case: "a shorter wait",
        sql: "SELECT pg_sleep(1)",
        sleeps: 1.0,
        event: SLEEPING,
    },
    Row {
        case: "a wait inside the predicate of a query over a table",
        sql: "SELECT n FROM waited_rows WHERE pg_sleep(1) IS NULL",
        sleeps: 1.0,
        event: SLEEPING,
    },
    Row {
        case: "a statement that waits for nothing",
        sql: "SELECT 1",
        sleeps: 0.0,
        event: WORKING,
    },
];

#[tokio::test]
async fn the_time_a_statement_spends_sleeping_is_filed_under_the_sleeping_backends_wait_event() {
    let (router, engine) = emulator_with_engine();
    let identifier = "emu-timedwait-postgres";
    let (address, port) = available_instance(
        &router,
        identifier,
        "postgres",
        &[("EngineVersion", "16.4".to_string())],
    )
    .await;
    // The data source the samples are keyed by is the instance's own immutable resource id,
    // which is the id a monitoring request names.
    let described = expect_ok(
        identifier,
        call(
            &router,
            "DescribeDBInstances",
            &params!["DBInstanceIdentifier" => identifier],
        )
        .await,
    );
    let resource_id = text(&described, "DbiResourceId");
    assert!(
        !resource_id.is_empty(),
        "the instance must publish a DbiResourceId to key its activity by, got {described}"
    );

    let mut client = master_session("seed", &address, port).await;
    for statement in SEED {
        must_run("seed", &mut client, statement).await;
    }

    for row in ROWS {
        let case = row.case;
        must_run(case, &mut client, row.sql).await;

        let samples = recorded(&engine, &resource_id, row.sql);
        assert!(
            !samples.is_empty(),
            "case {case:?}: the statement's own time must be recorded, got no sample for \
             {:?}",
            row.sql
        );
        let (name, event_type) = row.event;
        let charged: f64 = samples
            .iter()
            .filter(|sample| sample.wait_event.name == name)
            .map(|sample| sample.active_seconds)
            .sum();
        assert!(
            charged > 0.0,
            "case {case:?}: expected the statement's time under {name}, got {:?}",
            samples
                .iter()
                .map(|sample| (sample.wait_event.name.clone(), sample.active_seconds))
                .collect::<Vec<_>>()
        );
        for sample in samples.iter().filter(|sample| sample.wait_event.name == name) {
            assert_eq!(
                sample.wait_event.event_type, event_type,
                "case {case:?}: expected the event's own type, got {:?}",
                sample.wait_event
            );
        }
        // A statement that waited for the clock has at least that wait filed under the
        // sleeping event: the time was really spent, not estimated.
        if row.sleeps > 0.0 {
            assert!(
                charged >= row.sleeps - TOLERANCE.as_secs_f64(),
                "case {case:?}: expected at least the {}s it slept under {name}, got \
                 {charged}s",
                row.sleeps
            );
            // ... and no sample of it claims the session was working for that whole time.
            let working: f64 = samples
                .iter()
                .filter(|sample| sample.wait_event.name == WORKING.0)
                .map(|sample| sample.active_seconds)
                .sum();
            assert!(
                working < row.sleeps,
                "case {case:?}: the time spent sleeping must not be reported as time the \
                 engine was working, got {working}s under {}",
                WORKING.0
            );
        }
    }
}

/// How much less than the wait it asked for a recorded sleep may carry: the clock the
/// sampler reads has its own resolution, and the wait is measured inside the statement.
const TOLERANCE: Duration = Duration::from_millis(100);

/// The samples the shared store holds for the statement `sql` of the data source
/// `resource_id`.
fn recorded(
    engine: &engine::InMemoryEngine,
    resource_id: &str,
    sql: &str,
) -> Vec<::service_common::db_activity_samples::ActivitySample> {
    let store = service_com_amazonaws_rds_amazonrdsv19::state::data_plane::activity_samples::sample_store(engine)
        .expect("the shared activity store is reachable from the engine");
    let guard = store.lock();
    guard
        .in_window(resource_id, f64::MIN, f64::MAX)
        .into_iter()
        .filter(|sample| sample.statement == sql)
        .cloned()
        .collect()
}
