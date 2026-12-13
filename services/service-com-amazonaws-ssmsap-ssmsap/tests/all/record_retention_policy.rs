// SPDX-License-Identifier: CC0-1.0

//! The ONE retention policy both of this service's record stores are bounded by, driven
//! over the wire.
//!
//! A Region retains records of two kinds — the `Operation`s a control call files and the
//! `ConfigurationCheckOperation`s a check run files — and each store is bounded at
//! `MAX_RETAINED_OPERATIONS` records.
//!
//! RULE under test: when a full store has to give a record up, the record that goes is
//! the one with the smallest `(still running, start time)` rank — so a record whose work
//! has already reached a terminal status is dropped before ANY record still running, and
//! among those the oldest goes first. One policy, both kinds of record: a caller polling
//! a record it was just handed an id for can always still resolve it, however long a
//! finished record has been sitting in the store.
//!
//! Both phases drive the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the eviction happens where it happens in the emulator binary: inside the
//! handler that files the record — `StartApplication` for the operation store,
//! `StartConfigurationChecks` for the configuration check store — and every expectation
//! about a record is made over the wire, through `GetOperation` and
//! `GetConfigurationCheckOperation`.
//!
//! The ceiling is 10_000 records per store, which no API call sequence a test can make
//! reaches, so the records that fill the store up to it are filed through the store's own
//! recorders ([`RegionState::record_operation`],
//! [`RegionState::record_configuration_check`]) — the very functions those two handlers
//! call. What the phases then drive is the real call.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONFIGURATION_CHECK_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    RegionState, StoredApplication, APPLICATION_STATUS_ACTIVATED, MAX_RETAINED_OPERATIONS,
    OPERATION_TYPE_START_APPLICATION,
};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::validation_message_rendering::VALIDATION_EXCEPTION;

/// `OperationStatus$INPROGRESS`, as the model spells it — the status a record carries
/// while the work it tracks is still running.
const INPROGRESS: &str = "INPROGRESS";

/// How long a poll for a status the clock owes may go on before the test fails. Generous
/// by design: the loop waits for the CONDITION, and only a store that never settles can
/// run it out.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// How far ahead of the call a record that is STILL RUNNING has its terminal status due:
/// comfortably beyond anything this test does, so such a record is running for every
/// assertion below however fast or slow the host is.
const STILL_RUNNING: Duration = Duration::from_secs(3_600);

/// How long before the call the oldest record of all was started — a record still
/// running, so the policy has to keep it even though nothing in the store is older.
const RUNNING_OLDEST_AGE: Duration = Duration::from_secs(3 * 3_600);

/// How long before the call the oldest FINISHED record was started: the one the policy
/// gives up first.
const FINISHED_OLDEST_AGE: Duration = Duration::from_secs(2 * 3_600);

/// How long before the call the second-oldest finished record was started: the one that
/// goes next, so it has to still be there after a single eviction.
const FINISHED_NEWER_AGE: Duration = Duration::from_secs(3_600);

/// How long before the call the records that merely fill the store up to the ceiling were
/// started. Younger than every record the rows are about, so the rank decides the victim
/// and not the filling.
const FILLER_AGE: Duration = Duration::from_secs(1_800);

/// Whether the work a filed record tracks is over.
#[derive(Clone, Copy, Debug)]
enum Work {
    /// The record's terminal status fell due long ago, so the clock already owes it one
    /// and the next call to the service materialises it.
    Finished,
    /// The record's terminal status is not due for [`STILL_RUNNING`] yet, so the record
    /// is one a caller is still polling.
    Running,
}

/// What a read of a record must answer once the store has given one up.
#[derive(Clone, Copy, Debug)]
enum Expected {
    /// The record is the one the policy gave up: the id names no record any more, which
    /// both readers refuse rather than answer with a synthesized success.
    Evicted,
    /// The record is one the policy kept, so it still resolves by its own id.
    Retained,
}

/// One record the phase is about: what it is called in a failure message, the id the
/// service filed it under, and what a read of it must answer after the eviction.
struct Row {
    label: &'static str,
    id: String,
    expected: Expected,
}

/// The records both phases are built around, in the order the policy ranks them.
struct Designated {
    /// The oldest record in the store, still running.
    running_oldest: String,
    /// The oldest record whose work is over: the victim.
    finished_oldest: String,
    /// The next finished record after it.
    finished_newer: String,
}

/// Look at `GetApplication` until the application `id` names is `ACTIVATED`, which is
/// when a control call on it is served rather than refused as a conflict.
///
/// The clock is what completes a registration, so this looks AGAIN rather than waiting a
/// fixed time, and fails only if the registration never settles.
async fn await_activated(emulator: &Emulator, id: &str) {
    let started_at = Instant::now();
    loop {
        let reply = emulator
            .send("/get-application", json!({"ApplicationId": id}))
            .await;
        if reply.status == 200 && reply.app_str("Status") == APPLICATION_STATUS_ACTIVATED {
            return;
        }
        assert!(
            started_at.elapsed() < POLL_DEADLINE,
            "application {id:?}: expected it to reach {APPLICATION_STATUS_ACTIVATED}, got \
             {reply:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Register one HANA application and wait out its registration.
async fn register_activated(emulator: &Emulator, id: &str) {
    let reply = emulator
        .send("/register-application", valid_registration(id, "HANA"))
        .await;
    assert_eq!(
        reply.status, 200,
        "application {id:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    await_activated(emulator, id).await;
}

/// The instant a record filed against `base` reaches its terminal status, given what its
/// work is doing, and `None` when the span the recorder gave it already stands.
fn due_at(base: SystemTime, work: Work) -> Option<SystemTime> {
    match work {
        // Every record here is filed in the past, so a finished one's own span is long
        // over and the clock already owes it a terminal status: nothing to override.
        Work::Finished => None,
        Work::Running => Some(base + STILL_RUNNING),
    }
}

/// File ONE operation record against `application`, started `age` before `base`, through
/// the recorder `StartApplication` and every other control call file theirs through.
fn file_operation(
    region: &mut RegionState,
    application: &StoredApplication,
    base: SystemTime,
    age: Duration,
    work: Work,
) -> String {
    let started_at = base - age;
    let id = region.record_operation(
        OPERATION_TYPE_START_APPLICATION,
        application,
        HashMap::new(),
        started_at,
    );
    if let Some(due) = due_at(base, work) {
        region
            .operations
            .get_mut(&id)
            .expect("the record just filed")
            .terminal_due_at = due;
    }
    id
}

/// File ONE configuration check record against `application`, started `age` before
/// `base`, through the recorder `StartConfigurationChecks` files its runs through.
fn file_check(
    region: &mut RegionState,
    application: &StoredApplication,
    base: SystemTime,
    age: Duration,
    work: Work,
) -> String {
    let started_at = base - age;
    // Any catalogued check will do: the policy reads a record's status and start time and
    // nothing else, so which check a run performs is no part of its rank.
    let check = CONFIGURATION_CHECK_TYPE_VALUES
        .first()
        .expect("the model catalogues at least one configuration check");
    let id = region
        .record_configuration_check(application, check, started_at)
        .id;
    if let Some(due) = due_at(base, work) {
        region
            .configuration_check_operations
            .get_mut(&id)
            .expect("the record just filed")
            .terminal_due_at = due;
    }
    id
}

/// How many records of each kind a Region holds.
fn held(emulator: &Emulator) -> (usize, usize) {
    let mut counts = (0, 0);
    emulator.with_state(|state| {
        let region = state.region(REGION);
        counts = (
            region.operations.len(),
            region.configuration_check_operations.len(),
        );
    });
    counts
}

/// Read every row's record back over the wire at `path` and hold it to what the policy
/// says: the one record the store gave up resolves for nobody, and every record it kept
/// still resolves by its own id.
async fn assert_reads(emulator: &Emulator, phase: &str, path: &str, rows: &[Row]) {
    for row in rows {
        let Row {
            label,
            id,
            expected,
        } = row;
        let reply = emulator.send(path, json!({"OperationId": id})).await;
        match expected {
            Expected::Evicted => assert_eq!(
                (reply.status, reply.code()),
                (400, VALIDATION_EXCEPTION),
                "{phase}, record {label:?} ({id:?}): the record the full store gave up must \
                 resolve for nobody, got {reply:?}"
            ),
            Expected::Retained => assert_eq!(
                reply.status,
                200,
                "{phase}, record {label:?} ({id:?}): the policy keeps this record, so it must \
                 still resolve, got {reply:?}"
            ),
        }
    }
}

#[tokio::test]
async fn a_full_store_gives_up_the_oldest_finished_record_of_either_kind() {
    let emulator = Emulator::new();
    // The application the two real calls act on, and the one the records filling the
    // stores are filed against — so what fills a store is no part of what the call under
    // test does to the application it names.
    let subject = "HDB-SUBJECT";
    let filler = "HDB-FILLER";
    register_activated(&emulator, subject).await;
    register_activated(&emulator, filler).await;

    let base = SystemTime::now();
    let mut operations = Designated {
        running_oldest: String::new(),
        finished_oldest: String::new(),
        finished_newer: String::new(),
    };
    let mut checks = Designated {
        running_oldest: String::new(),
        finished_oldest: String::new(),
        finished_newer: String::new(),
    };
    emulator.with_state(|state| {
        let region = state.region_entry(REGION);
        let application = region
            .applications
            .get(filler)
            .cloned()
            .expect("the application the filling records are filed against");

        operations = Designated {
            running_oldest: file_operation(
                region,
                &application,
                base,
                RUNNING_OLDEST_AGE,
                Work::Running,
            ),
            finished_oldest: file_operation(
                region,
                &application,
                base,
                FINISHED_OLDEST_AGE,
                Work::Finished,
            ),
            finished_newer: file_operation(
                region,
                &application,
                base,
                FINISHED_NEWER_AGE,
                Work::Finished,
            ),
        };
        checks = Designated {
            running_oldest: file_check(
                region,
                &application,
                base,
                RUNNING_OLDEST_AGE,
                Work::Running,
            ),
            finished_oldest: file_check(
                region,
                &application,
                base,
                FINISHED_OLDEST_AGE,
                Work::Finished,
            ),
            finished_newer: file_check(
                region,
                &application,
                base,
                FINISHED_NEWER_AGE,
                Work::Finished,
            ),
        };

        // Up to the ceiling with records that are still running, so the next record filed
        // by either handler is the one record over it.
        while region.operations.len() < MAX_RETAINED_OPERATIONS {
            file_operation(region, &application, base, FILLER_AGE, Work::Running);
        }
        while region.configuration_check_operations.len() < MAX_RETAINED_OPERATIONS {
            file_check(region, &application, base, FILLER_AGE, Work::Running);
        }
    });
    assert_eq!(
        held(&emulator),
        (MAX_RETAINED_OPERATIONS, MAX_RETAINED_OPERATIONS),
        "both stores start the phases exactly at the ceiling of {MAX_RETAINED_OPERATIONS}"
    );

    // PHASE 1 — the configuration check store, filled by `StartConfigurationChecks`.
    // One check named, so the call files exactly one run and the store goes one over.
    let check = CONFIGURATION_CHECK_TYPE_VALUES
        .first()
        .expect("the model catalogues at least one configuration check");
    let started = emulator
        .send(
            "/start-configuration-checks",
            json!({"ApplicationId": subject, "ConfigurationCheckIds": [check]}),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "expected 200 from StartConfigurationChecks, got {started:?}"
    );
    let started_run = started
        .member("ConfigurationCheckOperations")
        .and_then(|operations| operations.as_array())
        .and_then(|operations| operations.first())
        .and_then(|operation| operation.get("Id"))
        .and_then(|id| id.as_str())
        .unwrap_or_default()
        .to_string();
    assert!(
        !started_run.is_empty(),
        "StartConfigurationChecks reports the id of the run it filed, got {started:?}"
    );
    assert_eq!(
        held(&emulator).1,
        MAX_RETAINED_OPERATIONS,
        "the configuration check store stays at the ceiling: one run filed, one record \
         given up"
    );
    assert_reads(
        &emulator,
        "the configuration check store",
        "/get-configuration-check-operation",
        &[
            Row {
                label: "the oldest finished run",
                id: checks.finished_oldest.clone(),
                expected: Expected::Evicted,
            },
            Row {
                label: "the oldest run of all, still running",
                id: checks.running_oldest.clone(),
                expected: Expected::Retained,
            },
            Row {
                label: "the next finished run after the one given up",
                id: checks.finished_newer.clone(),
                expected: Expected::Retained,
            },
            Row {
                label: "the run the call just filed",
                id: started_run.clone(),
                expected: Expected::Retained,
            },
        ],
    )
    .await;
    let running = emulator
        .send(
            "/get-configuration-check-operation",
            json!({"OperationId": checks.running_oldest}),
        )
        .await;
    assert_eq!(
        running
            .member("ConfigurationCheckOperation")
            .and_then(|operation| operation.get("Status"))
            .and_then(|status| status.as_str())
            .unwrap_or_default(),
        INPROGRESS,
        "the run the store kept over a finished one is kept BECAUSE it is still running, \
         got {running:?}"
    );

    // PHASE 2 — the operation store, filled by `StartApplication`. The same policy, the
    // other kind of record.
    let start = emulator
        .send("/start-application", json!({"ApplicationId": subject}))
        .await;
    assert_eq!(
        start.status, 200,
        "expected 200 from StartApplication, got {start:?}"
    );
    let filed = start
        .member("OperationId")
        .and_then(|id| id.as_str())
        .unwrap_or_default()
        .to_string();
    assert!(
        !filed.is_empty(),
        "StartApplication reports the id of the record it filed, got {start:?}"
    );
    assert_eq!(
        held(&emulator).0,
        MAX_RETAINED_OPERATIONS,
        "the operation store stays at the ceiling: one record filed, one record given up"
    );
    assert_reads(
        &emulator,
        "the operation store",
        "/get-operation",
        &[
            Row {
                label: "the oldest finished record",
                id: operations.finished_oldest.clone(),
                expected: Expected::Evicted,
            },
            Row {
                label: "the oldest record of all, still running",
                id: operations.running_oldest.clone(),
                expected: Expected::Retained,
            },
            Row {
                label: "the next finished record after the one given up",
                id: operations.finished_newer.clone(),
                expected: Expected::Retained,
            },
            Row {
                label: "the record the call just filed",
                id: filed.clone(),
                expected: Expected::Retained,
            },
        ],
    )
    .await;
    let still_running = emulator
        .send("/get-operation", json!({"OperationId": operations.running_oldest}))
        .await;
    assert_eq!(
        still_running.op_str("Status"),
        INPROGRESS,
        "the record the store kept over a finished one is kept BECAUSE it is still \
         running, got {still_running:?}"
    );
}
