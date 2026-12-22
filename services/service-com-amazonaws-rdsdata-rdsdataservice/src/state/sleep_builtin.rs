// SPDX-License-Identifier: CC0-1.0

//! The built-in that makes a session WAIT, defined on the engine behind this data plane, and
//! the STATEMENT DEADLINE that bounds the wait.
//!
//! Both engines this API serves document a built-in that sleeps — PostgreSQL's
//! `pg_sleep(seconds)` ("makes the current session's process sleep until the given number of
//! seconds have elapsed", answering `void`) and the MySQL family's `SLEEP(duration)` ("sleeps
//! (pauses) for the number of seconds given by the duration argument, then returns 0") — and a
//! statement calling one is a statement those engines RUN. So it is run here too, rather than
//! refused as a function the engine behind this data plane does not have: the session really
//! waits, which is what makes a statement able to outrun the call's own budget and be answered
//! with the modelled `StatementTimeoutException`.
//!
//! WHO waits: the wait belongs to the SESSION, so it is served on the thread the request is on
//! ([`serve_the_waits`], for every call whose duration the statement settles) before the engine
//! runs the statement — see [`super::postgres::waited_value_reader`] for why a wait the engine
//! would have to evaluate an expression to serve is not left to it. A call whose duration only
//! a row settles is served by the definition below, when the engine evaluates it.
//!
//! BOUNDED: a wait is engine work like any other, so it may not outlive the deadline
//! [`super::RequestBudget`] gives one request's statements. The connection carries that
//! deadline ([`StatementDeadline`], set by [`super::Database::run_within`] before each
//! statement) and the wait watches it, stopping at whichever comes first: the seconds the
//! call asked for, or the deadline. A wait the deadline stopped answers the engine's own
//! INTERRUPTED code, which is the condition this data plane reports as that modelled timeout,
//! so no statement is ever reported as having finished a wait it did not finish.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ::rusqlite::functions::{Context, FunctionFlags};
use ::rusqlite::types::{Value, ValueRef};
use ::rusqlite::Connection;
use ::service_common::sql_dialect_time::{SqlEngineFamily, UNDEFINED_FUNCTION_PREFIX};

use super::{EngineFamily, REQUEST_TIME_BUDGET};

/// PostgreSQL's own name for the built-in that waits, and the MySQL family's.
const POSTGRESQL_SLEEP: &str = "pg_sleep";
const MYSQL_SLEEP: &str = "sleep";

/// How long one step of a wait lasts at most, so the deadline the connection carries is read
/// again while the session is waiting rather than once at the start of it.
const WAIT_STEP: Duration = Duration::from_millis(25);

/// The longest a wait can last whatever the call asked for: the outer budget one request's
/// whole unit of engine work is bounded by ([`super::REQUEST_TIME_BUDGET`]), so a wait is
/// bounded even on a connection carrying no statement deadline at all. The deadline normally
/// stops it well before this.
const LONGEST_WAIT: Duration = REQUEST_TIME_BUDGET;

/// When the statement running on a connection must be over, shared with the built-in that
/// waits so no wait can outlive it.
///
/// One cell per database, set by [`super::Database::run_within`] from the REQUEST's budget
/// before each statement and cleared when it returns — so a wait is bounded by the budget of
/// the request that asked for it and never by one an earlier request left behind.
#[derive(Debug, Clone, Default)]
pub(super) struct StatementDeadline(Arc<Mutex<Option<Instant>>>);

impl StatementDeadline {
    /// Bound the statement about to run by `deadline`.
    pub(super) fn set(&self, deadline: Instant) {
        *self
            .0
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner) = Some(deadline);
    }

    /// Forget it, the statement having returned.
    pub(super) fn clear(&self) {
        *self
            .0
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner) = None;
    }

    /// The deadline in force, and `None` while no statement of a request is running.
    fn in_force(&self) -> Option<Instant> {
        *self
            .0
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner)
    }
}

/// Whether `function` is the built-in this module defines, whichever family documents it —
/// which is what admits it through the data plane's own function allow-list
/// ([`super::confine_to_data_plane`]), a call the family does not document being refused by
/// the definition itself rather than by that list.
/// Whether `function` is the built-in this module defines, whichever family documents it, or
/// the data plane's own reader of a wait the session has already served — which is what admits
/// it through the data plane's own function allow-list ([`super::confine_to_data_plane`]), a
/// call the family does not document being refused by the definition itself rather than by
/// that list.
#[must_use]
pub(super) fn is_sleep_builtin(function: &str) -> bool {
    function.eq_ignore_ascii_case(POSTGRESQL_SLEEP)
        || function.eq_ignore_ascii_case(MYSQL_SLEEP)
        || function.eq_ignore_ascii_case(super::postgres::waited_value_reader())
}

/// Define the waiting built-in of the engine `engine` on `conn`, watching `deadline`.
///
/// Called from the one entry point every family's built-ins are defined from
/// ([`super::dialect_builtins::register_engine_builtins`]), so a connection carries exactly
/// one family's at a time: the other family's name is refused as the engine refuses a function
/// it does not have.
pub(super) fn register_sleep_builtin(
    conn: &Connection,
    engine: EngineFamily,
    deadline: &StatementDeadline,
) -> ::rusqlite::Result<()> {
    let dialect = engine.dialect();
    for (name, documented_by) in [
        (POSTGRESQL_SLEEP, SqlEngineFamily::PostgreSql),
        (MYSQL_SLEEP, SqlEngineFamily::MySql),
    ] {
        let deadline = deadline.clone();
        conn.create_scalar_function(
            name,
            1,
            // NOT deterministic: the value of a call is the time it takes, so the engine may
            // not answer a second call from the first one's result.
            FunctionFlags::SQLITE_UTF8,
            move |context| {
                if documented_by != dialect {
                    return Err(::rusqlite::Error::UserFunctionError(
                        format!("{UNDEFINED_FUNCTION_PREFIX}{name}").into(),
                    ));
                }
                wait(context, documented_by, &deadline)
            },
        )?;
    }
    // And the reader of a wait the SESSION has already served, which is what every call whose
    // duration the statement settled is rendered as ([`super::postgres::waited_value_reader`]):
    // it answers the value the family's own built-in answers with and waits no further.
    conn.create_scalar_function(
        super::postgres::waited_value_reader(),
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        move |context| {
            Ok(match context.get_raw(0) {
                ValueRef::Null => Value::Null,
                _ => finished(dialect),
            })
        },
    )?;
    Ok(())
}

/// Serve the waits a statement asks for ([`super::postgres::Wait`]) in the session that asked
/// for them, before the engine runs it.
///
/// BOUNDED by `deadline`, which is what the REQUEST may spend on the engine: a wait that would
/// outrun it waits until it and the statement is then the timeout it is, never a statement
/// reported as having finished a wait it did not finish. A wait a parameter carries is read
/// from the request's own `parameters`, and one no parameter answers for waits not at all — the
/// statement's own binding fault is reported by the binding, not by this.
pub(super) fn serve_the_waits(
    waits: &[super::postgres::Wait],
    parameters: &[super::SqlParameter],
    deadline: Instant,
) -> Result<(), super::SqlError> {
    for asked_for in waits {
        let seconds = match asked_for {
            super::postgres::Wait::Seconds(seconds) => *seconds,
            super::postgres::Wait::Parameter(name) => match seconds_of(parameters, name) {
                Some(seconds) => seconds,
                None => continue,
            },
        };
        let until = Instant::now() + bounded_wait(seconds);
        loop {
            let now = Instant::now();
            if now >= until {
                break;
            }
            if now >= deadline {
                return Err(super::SqlError::Timeout);
            }
            // One step at a time, so the deadline is read again while the session waits.
            std::thread::sleep(WAIT_STEP.min(until.saturating_duration_since(now)));
        }
    }
    Ok(())
}

/// The seconds the parameter `name` of the request carries, and `None` for one it does not
/// carry a number in.
fn seconds_of(parameters: &[super::SqlParameter], name: &str) -> Option<f64> {
    let carried = parameters.iter().find(|parameter| {
        parameter
            .name
            .as_deref()
            .is_some_and(|candidate| candidate == name)
    })?;
    match super::sql_value_for(carried).ok()? {
        super::SqlValue::Integer(number) => Some(number as f64),
        super::SqlValue::Real(number) => Some(number),
        super::SqlValue::Text(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// How long a wait of `seconds` really lasts: nothing at all for a duration that is not
/// positive, and at most [`LONGEST_WAIT`] — the bound that holds however long the call asked
/// for.
fn bounded_wait(seconds: f64) -> Duration {
    match seconds.is_finite() && seconds > 0.0 {
        true => Duration::try_from_secs_f64(seconds)
            .unwrap_or(LONGEST_WAIT)
            .min(LONGEST_WAIT),
        false => Duration::ZERO,
    }
}

/// Wait the seconds the call asked for, or until the deadline the connection carries, and
/// answer what the family's own built-in answers for a wait that finished.
fn wait(
    context: &Context<'_>,
    family: SqlEngineFamily,
    deadline: &StatementDeadline,
) -> ::rusqlite::Result<Value> {
    let seconds = match context.get_raw(0) {
        // A NULL duration is no duration at all, which is the value every function of the
        // database's library answers for a NULL argument.
        ValueRef::Null => return Ok(Value::Null),
        ValueRef::Integer(number) => number as f64,
        ValueRef::Real(number) => number,
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => String::from_utf8_lossy(bytes)
            .trim()
            .parse()
            .unwrap_or_default(),
    };
    let asked_for = bounded_wait(seconds);
    let until = Instant::now() + asked_for;
    loop {
        let now = Instant::now();
        if now >= until {
            return Ok(finished(family));
        }
        if deadline.in_force().is_some_and(|over_by| now >= over_by) {
            // The statement outran what the request may spend on the engine, which is the
            // engine's own INTERRUPTED condition — reported as the modelled statement timeout
            // ([`super::SqlError::from_engine`]), never as a wait that finished. The condition
            // carries no message of its own: the engine's own code is what this data plane
            // reads, and a message would replace it with a plain error.
            return Err(::rusqlite::Error::SqliteFailure(
                ::rusqlite::ffi::Error::new(::rusqlite::ffi::SQLITE_INTERRUPT),
                None,
            ));
        }
        // One step at a time, so the deadline is read again while the session waits.
        std::thread::sleep(WAIT_STEP.min(until.saturating_duration_since(now)));
    }
}

/// What a wait that finished answers: PostgreSQL's `pg_sleep` has no value to report (`void`,
/// which the database displays as the empty string) and the MySQL family's `SLEEP` "returns
/// 0".
fn finished(family: SqlEngineFamily) -> Value {
    match family {
        SqlEngineFamily::PostgreSql => Value::Text(String::new()),
        SqlEngineFamily::MySql => Value::Integer(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the waiting built-in of the engine the cluster RUNS makes the session wait, and
    /// stops at the deadline the connection carries — answering the engine's interrupted
    /// condition rather than a wait that finished — while the other family's name is refused
    /// as a function the engine does not have.
    ///
    /// The rows span both families, a wait inside the deadline and one the deadline has
    /// already passed for, and the call of the other family's name. A case that must be
    /// refused carries a deadline that is ALREADY over, so nothing here waits for a clock.
    #[test]
    fn a_wait_is_served_by_the_engines_own_builtin_and_stops_at_the_deadline() {
        // (case, the engine the cluster runs, the call, how much of the connection's deadline
        //  is left, whether the call must answer)
        let rows: &[(&str, EngineFamily, &str, Option<Duration>, bool)] = &[
            (
                "a wait PostgreSQL's own built-in serves",
                EngineFamily::PostgreSql,
                "SELECT pg_sleep(0.01)",
                Some(Duration::from_secs(300)),
                true,
            ),
            (
                "a wait the MySQL family's own built-in serves",
                EngineFamily::MySql,
                "SELECT sleep(0.01)",
                Some(Duration::from_secs(300)),
                true,
            ),
            (
                "a wait past the deadline the request may spend",
                EngineFamily::PostgreSql,
                "SELECT pg_sleep(300)",
                Some(Duration::ZERO),
                false,
            ),
            (
                "a wait of no time at all, on a connection with no deadline",
                EngineFamily::PostgreSql,
                "SELECT pg_sleep(0)",
                None,
                true,
            ),
            (
                "PostgreSQL's name on a MySQL cluster",
                EngineFamily::MySql,
                "SELECT pg_sleep(0)",
                Some(Duration::from_secs(300)),
                false,
            ),
            (
                "the MySQL family's name on a PostgreSQL cluster",
                EngineFamily::PostgreSql,
                "SELECT sleep(0)",
                Some(Duration::from_secs(300)),
                false,
            ),
        ];
        for (case, engine, sql, deadline_in, answers) in rows {
            let conn = Connection::open_in_memory().expect("the engine opens");
            let deadline = StatementDeadline::default();
            register_sleep_builtin(&conn, *engine, &deadline).expect("the built-in defines");
            if let Some(left) = deadline_in {
                deadline.set(Instant::now() + *left);
            }
            let answered: ::rusqlite::Result<Value> = conn.query_row(sql, [], |row| row.get(0));
            assert_eq!(
                answered.is_ok(),
                *answers,
                "case {case:?}: expected {} from {sql:?}, got {answered:?}",
                match answers {
                    true => "a value",
                    false => "a refusal",
                }
            );
        }
    }

    /// RULE: the wait a statement asks for is served by the SESSION, bounded by what the
    /// request may spend on the engine: a wait the budget has room for is served, and one the
    /// deadline cuts short is the modelled timeout rather than a statement that ran.
    ///
    /// The rows span where the duration comes from — the statement's own text and a named
    /// parameter of the request — the forms that duration arrives in, and a duration past what
    /// the budget has left. A case that must be refused carries a deadline that is ALREADY
    /// over, so nothing here waits for a clock.
    #[test]
    fn the_session_serves_the_wait_a_statement_asks_for_under_the_budget() {
        use super::super::postgres::Wait;
        use crate::ops::types::{Field, SqlParameter};

        /// One row of the table below: the case, the waits the statement asks for, the
        /// request's parameters, how much of the budget is left, and whether they are served.
        type Row = (&'static str, Vec<Wait>, Vec<SqlParameter>, Duration, bool);

        let parameter = |name: &str, value: Field| SqlParameter {
            name: Some(name.to_string()),
            value: Some(value),
            type_hint: None,
        };
        // (case, the waits the statement asks for, the request's parameters, how much of the
        //  budget is left, whether the waits are served)
        let rows: Vec<Row> = vec![
            (
                "no wait at all",
                Vec::new(),
                Vec::new(),
                Duration::ZERO,
                true,
            ),
            (
                "a duration the statement names",
                vec![Wait::Seconds(0.01)],
                Vec::new(),
                Duration::from_secs(300),
                true,
            ),
            (
                "a duration that is not positive",
                vec![Wait::Seconds(0.0)],
                Vec::new(),
                Duration::ZERO,
                true,
            ),
            (
                "a duration a whole-number parameter carries",
                vec![Wait::Parameter("pause".to_string())],
                vec![parameter("pause", Field::longValue(0))],
                Duration::ZERO,
                true,
            ),
            (
                "a duration a fractional parameter carries",
                vec![Wait::Parameter("pause".to_string())],
                vec![parameter("pause", Field::doubleValue(0.01))],
                Duration::from_secs(300),
                true,
            ),
            (
                "a duration a parameter carries as text",
                vec![Wait::Parameter("pause".to_string())],
                vec![parameter("pause", Field::stringValue("0.01".to_string()))],
                Duration::from_secs(300),
                true,
            ),
            (
                "a duration no parameter of the request answers for",
                vec![Wait::Parameter("pause".to_string())],
                Vec::new(),
                Duration::ZERO,
                true,
            ),
            (
                "a duration past what the budget has left",
                vec![Wait::Seconds(300.0)],
                Vec::new(),
                Duration::ZERO,
                false,
            ),
            (
                "a duration a parameter carries, past what the budget has left",
                vec![Wait::Parameter("pause".to_string())],
                vec![parameter("pause", Field::longValue(300))],
                Duration::ZERO,
                false,
            ),
        ];
        for (case, waits, parameters, left, served) in rows {
            let answered = serve_the_waits(&waits, &parameters, Instant::now() + left);
            assert_eq!(
                answered.is_ok(),
                served,
                "case {case:?}: expected the waits to be {}, got {answered:?}",
                match served {
                    true => "served",
                    false => "the modelled timeout",
                }
            );
            if !served {
                assert!(
                    matches!(answered, Err(super::super::SqlError::Timeout)),
                    "case {case:?}: a wait the deadline cut short is the modelled timeout, got \
                     {answered:?}"
                );
            }
        }
    }
}
