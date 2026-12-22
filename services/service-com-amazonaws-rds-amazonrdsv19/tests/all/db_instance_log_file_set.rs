// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the LOG FILE SET a DB instance reports: what
//! `DescribeDBLogFiles` lists for an available instance, and the properties a client
//! enumerating or tailing those files relies on.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on, and every assertion reads the XML the emulator answered with.
//!
//! The rule under test: an available DB instance's log file set is the set of files its
//! engine's own RDS log configuration writes — the engine's log, and, for a family whose log
//! Amazon RDS ROTATES into a generation file of its own, the generation the server is currently
//! writing beside it plus the generation retained for each earlier hour of the clock that log
//! holds lines in — so an instance of such a family has MORE THAN ONE describable file
//! from the moment its engine has logged a line. That set is stable: two reads of the same
//! instance report the same files, no file's `LastWritten` ever moves backwards, and a page
//! of the report — `MaxRecords` publishes no window on this operation, so a client may ask
//! for a page of any size — reproduces, over its marker, exactly the set one unpaginated call
//! reports.
//!
//! The rows span what the rule generalises over: the engine families whose log rotates (MySQL
//! and MariaDB) and the families whose published naming is one file (PostgreSQL, Microsoft SQL
//! Server, Oracle and Db2), each read at its own `DBInstanceClass`. The published file names
//! come from `crate::state::engine_log`, which cites the per-engine pages of "Monitoring Amazon
//! RDS log files" they are taken from.
//!
//! Nothing here waits on the clock, and nothing here assumes WHERE in the clock it runs: the
//! instance reaching `available` is waited for by polling a REPORTING call through the one poll
//! loop this test target has (`crate::lifecycle_poll_loops::poll_until`), so what ends a wait is
//! the CONDITION; and the set a rotating family publishes is the set the rule names for the
//! hours the instance's lines really fall in, read off those lines, since a create and the
//! transition it owes can land either side of an hour boundary and the rule then publishes the
//! retained generation of the earlier hour beside the running one.

use std::sync::Arc;

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use service_com_amazonaws_rds_amazonrdsv19::state::engine_log;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, emulator_with_engine, expect_error, expect_ok, optional_text, subtrees, text,
    texts, REGION,
};
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// One row: an instance to create, and the log files its engine publishes.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    class: &'static str,
    /// Whether this engine's log is one Amazon RDS rotates into a generation file of its own,
    /// so the instance has that file beside the engine's log.
    rotates: bool,
}

/// The rows differ along the engine family, which is what decides the published file set.
const ROWS: &[Row] = &[
    Row {
        case: "mysql",
        identifier: "emu-logset-mysql",
        engine: "mysql",
        class: "db.t3.micro",
        rotates: true,
    },
    Row {
        case: "mariadb",
        identifier: "emu-logset-mariadb",
        engine: "mariadb",
        class: "db.m5.large",
        rotates: true,
    },
    Row {
        case: "postgres",
        identifier: "emu-logset-postgres",
        engine: "postgres",
        class: "db.t3.micro",
        rotates: false,
    },
    Row {
        case: "sqlserver-ex",
        identifier: "emu-logset-sqlserver",
        engine: "sqlserver-ex",
        class: "db.m5.large",
        rotates: false,
    },
    Row {
        case: "oracle-ee",
        identifier: "emu-logset-oracle",
        engine: "oracle-ee",
        class: "db.m5.large",
        rotates: false,
    },
    Row {
        case: "db2-se",
        identifier: "emu-logset-db2",
        engine: "db2-se",
        class: "db.m5.large",
        rotates: false,
    },
];

/// How many hours of the clock a day has, which a retained generation's own suffix counts
/// within: Amazon RDS retains the MySQL family's generations under the HOUR OF DAY they hold
/// (`error/mysql-error-running.log.0` through `.23`), as `crate::state::engine_log` cites.
const HOURS_PER_DAY: i64 = 24;

impl Row {
    /// The files this row's engine publishes for a log holding lines in `hours`, in the order
    /// the report pages them in.
    ///
    /// For a family whose log rotates that is one generation per hour the log holds lines in:
    /// the hour the server is writing now as the running file, every earlier one as the
    /// generation retained under its hour of day. A family whose published naming is one file
    /// has that file whichever hours its lines fall in.
    fn expected_files(&self, hours: &[i64]) -> Vec<String> {
        let mut files = vec![engine_log::log_file_name(self.engine).to_string()];
        if self.rotates {
            for (index, hour) in hours.iter().enumerate() {
                files.push(match index + 1 == hours.len() {
                    true => engine_log::MYSQL_RUNNING_LOG_FILE.to_string(),
                    false => format!(
                        "{}.{}",
                        engine_log::MYSQL_RUNNING_LOG_FILE,
                        hour.rem_euclid(HOURS_PER_DAY)
                    ),
                });
            }
        }
        files.sort();
        files
    }
}

/// The hours of the clock, counted from the epoch, the instance's stored log lines fall in,
/// oldest first: the generations an hourly rotation puts those lines in.
///
/// Read off the LINES themselves — the instants this service stamped each of them with, held on
/// the instance's own record — rather than off the report under test, so the expected set below
/// is the one the rule names for the lines the instance really holds however the run of the
/// clock placed them.
fn logged_hours(engine: &Arc<engine::InMemoryEngine>, case: &str, identifier: &str) -> Vec<i64> {
    /// How many seconds one hourly generation covers.
    const SECONDS_PER_HOUR: f64 = 60.0 * 60.0;

    let state = st::service_state(&**engine).expect("this service's store");
    let store = state.lock();
    let record = store
        .db_instances
        .get(&(REGION.to_string(), identifier.to_string()))
        .unwrap_or_else(|| panic!("case {case:?}: the create must have stored {identifier}"));
    let mut hours: Vec<i64> = Vec::new();
    for entry in &record.engine_log.entries {
        let hour = (entry.at.as_secs_f64() / SECONDS_PER_HOUR).floor() as i64;
        if hours.last() != Some(&hour) {
            hours.push(hour);
        }
    }
    hours
}

/// What `DownloadDBLogFilePortion` serves from one of the instance's log files, from its
/// beginning.
async fn download(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    log_file_name: &str,
) -> String {
    let served = expect_ok(
        case,
        call(
            router,
            "DownloadDBLogFilePortion",
            &[
                ("DBInstanceIdentifier", identifier),
                ("LogFileName", log_file_name),
            ],
        )
        .await,
    );
    // A file with nothing in it is served as an empty element, which is a portion of no lines
    // rather than a missing member: the caller below is what says whether that is a failure.
    optional_text(&served, "LogFileData").unwrap_or_default()
}

/// `DescribeDBLogFiles` for one instance, with the extra members the shape names.
async fn describe_log_files(
    router: &MultiServiceRouter,
    identifier: &str,
    extra: &[(&str, &str)],
) -> (u16, String) {
    let mut members = vec![("DBInstanceIdentifier", identifier)];
    members.extend_from_slice(extra);
    call(router, "DescribeDBLogFiles", &members).await
}

/// The `(file name, last written)` pairs one report carries, in the order it reports them.
fn reported_files(body: &str) -> Vec<(String, i64)> {
    subtrees(body, "DescribeDBLogFilesDetails")
        .iter()
        .map(|entry| {
            (
                text(entry, "LogFileName"),
                text(entry, "LastWritten")
                    .parse()
                    .expect("the reported timestamp is a number"),
            )
        })
        .collect()
}

/// Create the row's instance and poll it to `available`.
async fn available_instance(router: &MultiServiceRouter, row: &Row) {
    expect_ok(
        row.case,
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", row.identifier),
                ("Engine", row.engine),
                ("DBInstanceClass", row.class),
            ],
        )
        .await,
    );
    poll_until(
        row.case,
        &format!("{} reaching available", row.identifier),
        || read_instance(router, row.identifier),
        |status, body| {
            status == 200 && optional_text(body, "DBInstanceStatus").as_deref() == Some("available")
        },
    )
    .await;
}

#[tokio::test]
async fn an_available_instance_reports_the_log_file_set_its_engine_writes() {
    let (router, engine) = emulator_with_engine();

    for row in ROWS {
        available_instance(&router, row).await;
        let reported = expect_ok(row.case, describe_log_files(&router, row.identifier, &[]).await);
        let files = reported_files(&reported);
        let names: Vec<String> = files.iter().map(|(name, _)| name.clone()).collect();
        let hours = logged_hours(&engine, row.case, row.identifier);
        assert_eq!(
            names,
            row.expected_files(&hours),
            "case {:?}: expected the file set this engine publishes for the {} hour(s) of the \
             clock its lines fall in ({hours:?}), got {names:?} in {reported}",
            row.case,
            hours.len()
        );
        for (name, last_written) in &files {
            assert!(
                *last_written > 0,
                "case {:?}: {name} reports when its last line was written, got {last_written}",
                row.case
            );
        }
        // Every file the report lists is one the download serves, which is what makes the set a
        // set of files that exist rather than a list of names. The engine's own log holds every
        // line the instance has logged — the create that minted it under its own identifier
        // among them — and each rotated generation is a window over those same lines, so a file
        // the report lists serves lines, and serves only lines this instance logged.
        let whole = download(
            &router,
            row.case,
            row.identifier,
            engine_log::log_file_name(row.engine),
        )
        .await;
        assert!(
            whole.contains(row.identifier),
            "case {:?}: the engine's log holds this instance's own lines: {whole:?}",
            row.case
        );
        for (name, _) in &files {
            let served = download(&router, row.case, row.identifier, name).await;
            assert!(
                !served.is_empty(),
                "case {:?}: {name} serves the lines it holds, got nothing",
                row.case
            );
            for line in served.lines() {
                assert!(
                    whole.lines().any(|held| held == line),
                    "case {:?}: {name} serves only lines of this instance's own log, got \
                     {line:?}, which is not one of {whole:?}",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn the_reported_set_is_the_same_on_a_second_read_and_its_timestamps_never_move_back() {
    let router = emulator();

    for row in ROWS {
        available_instance(&router, row).await;
        let first = reported_files(&expect_ok(
            row.case,
            describe_log_files(&router, row.identifier, &[]).await,
        ));
        let second = reported_files(&expect_ok(
            row.case,
            describe_log_files(&router, row.identifier, &[]).await,
        ));
        let first_names: Vec<&String> = first.iter().map(|(name, _)| name).collect();
        let second_names: Vec<&String> = second.iter().map(|(name, _)| name).collect();
        assert_eq!(
            first_names, second_names,
            "case {:?}: two reads of one instance report the same files, got {first:?} then \
             {second:?}",
            row.case
        );
        for ((name, before), (_, after)) in first.iter().zip(second.iter()) {
            assert!(
                after >= before,
                "case {:?}: {name}'s LastWritten never moves backwards, got {before} then \
                 {after}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_paged_report_reproduces_the_set_one_unpaginated_call_reports() {
    let router = emulator();

    for row in ROWS {
        available_instance(&router, row).await;
        let whole = reported_files(&expect_ok(
            row.case,
            describe_log_files(&router, row.identifier, &[]).await,
        ));
        assert!(
            optional_text(
                &expect_ok(
                    row.case,
                    describe_log_files(&router, row.identifier, &[]).await,
                ),
                "Marker",
            )
            .is_none(),
            "case {:?}: a report that fits in one page hands out no marker",
            row.case
        );

        // `MaxRecords` publishes no window on this operation, so a page of ONE record is a
        // page it serves: the pages walked over its marker are exactly the set above, in the
        // same order.
        let mut paged: Vec<(String, i64)> = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let mut extra = vec![("MaxRecords", "1")];
            let held = marker.clone();
            if let Some(token) = held.as_deref() {
                extra.push(("Marker", token));
            }
            let page = expect_ok(
                row.case,
                describe_log_files(&router, row.identifier, &extra).await,
            );
            let entries = reported_files(&page);
            assert!(
                entries.len() <= 1,
                "case {:?}: a page of one carries at most one record, got {page}",
                row.case
            );
            paged.extend(entries);
            marker = optional_text(&page, "Marker");
            if marker.is_none() {
                break;
            }
            assert!(
                paged.len() <= whole.len(),
                "case {:?}: the pages cannot carry more files than the whole report: \
                 {paged:?} against {whole:?}",
                row.case
            );
        }
        let paged_names: Vec<&String> = paged.iter().map(|(name, _)| name).collect();
        let whole_names: Vec<&String> = whole.iter().map(|(name, _)| name).collect();
        assert_eq!(
            paged_names, whole_names,
            "case {:?}: the paged report reproduces the unpaginated set, got {paged:?} against \
             {whole:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_page_size_that_names_no_page_at_all_is_refused() {
    let router = emulator();
    let row = &ROWS[0];
    available_instance(&router, row).await;

    // The member publishes no window for this operation, so neither a page of one nor a page
    // far larger than every other describe of this front door pages at is a bad request; what
    // it does refuse is a value that names no page at all.
    for (case, max_records, served) in [
        ("a page of one", "1", true),
        ("the page size every other describe pages at", "100", true),
        ("a page far larger than that", "1000", true),
        ("a page of none", "0", false),
        ("a negative page", "-1", false),
    ] {
        let answer = describe_log_files(&router, row.identifier, &[("MaxRecords", max_records)])
            .await;
        if served {
            let body = expect_ok(case, answer);
            assert!(
                !texts(&body, "LogFileName").is_empty(),
                "case {case:?}: the page carries the instance's files: {body}"
            );
        } else {
            expect_error(case, answer, 400, "InvalidParameterValue");
        }
    }
}
