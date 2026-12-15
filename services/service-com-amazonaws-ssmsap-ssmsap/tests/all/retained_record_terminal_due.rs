// SPDX-License-Identifier: CC0-1.0

//! The ONE test both of this service's retained record kinds decide "the clock already
//! owes this record its terminal status" by, driven over the wire.
//!
//! A Region retains records of two kinds — the `Operation`s a control call files, which
//! `GetOperation` reads, and the `ConfigurationCheckOperation`s a check run files, which
//! `GetConfigurationCheckOperation` reads — and both are polled the same way: the caller
//! was handed an id and reads the record back until the work it tracks has finished.
//!
//! RULE under test: a retained record is owed its terminal status exactly when it is
//! still reported as running AND the instant that status falls due has been REACHED — the
//! due instant itself included, so a record settled at exactly its own due instant has
//! already finished. Both kinds of record answer that test the same way, so an instant at
//! which one of them reports work as finished is an instant at which the other does too.
//!
//! Each row is driven through BOTH readers: one `Operation` record and one
//! `ConfigurationCheckOperation` record are filed with their terminal status due at the
//! row's offset from ONE observation instant, the Region is brought up to exactly that
//! instant, and each record is then read back over the wire. Every due instant lies in the
//! FUTURE of the reads themselves ([`OBSERVATION_LEAD`]), so a record that reports a
//! terminal status can only have been settled by that observation — which is what makes
//! the rows about the due test and nothing else.
//!
//! The records the rows are about are filed through the store's own recorders
//! (`RegionState::record_operation` and `RegionState::record_configuration_check`, the
//! very functions `StartApplication` and `StartConfigurationChecks` call), because no API
//! call can place a record whose terminal status falls due at an instant the row names.
//! What each row then asserts is the real call: the two readers, over the wire.
//!
//! Nothing here waits for a fixed time: the one wait looks again for the CONDITION until
//! it holds or a generous deadline passes.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONFIGURATION_CHECK_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    APPLICATION_STATUS_ACTIVATED, OPERATION_TYPE_START_APPLICATION,
};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};

/// `OperationStatus$INPROGRESS` and `OperationStatus$SUCCESS`, as the model spells them.
const INPROGRESS: &str = "INPROGRESS";
const SUCCESS: &str = "SUCCESS";

/// How far ahead of the test's own calls the instant the Region is observed at lies.
///
/// Every record a row files falls due within a fraction of that instant, so each due
/// instant is still in the future when the readers are driven: whatever a reader reports
/// as finished was finished by the observation and not by the clock running on during the
/// test. Generous on purpose — it bounds nothing about how fast the host runs.
const OBSERVATION_LEAD: Duration = Duration::from_secs(2 * 3_600);

/// How far from the observation instant a row's "long before"/"long after" record falls
/// due. Shorter than [`OBSERVATION_LEAD`], so both sides stay in the future of the reads.
const WELL_CLEAR: Duration = Duration::from_secs(3_600);

/// The smallest step there is to either side of the due instant: what tells a due test
/// that INCLUDES its instant from one that excludes it.
const ONE_STEP: Duration = Duration::from_nanos(1);

/// How long a poll for the registration to settle may go on before the test fails.
/// Generous by design: the loop waits for the CONDITION, and only a store that never
/// settles can run it out.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// Where a row's record has its terminal status fall due, relative to the instant the
/// Region is observed at.
#[derive(Clone, Copy, Debug)]
enum Due {
    /// That far BEFORE the observation.
    Before(Duration),
    /// At exactly the observation instant.
    At,
    /// That far AFTER it.
    After(Duration),
}

/// One row: where the terminal status falls due, and whether the clock owes it by the
/// instant the Region is observed at.
#[derive(Clone, Copy, Debug)]
struct Case {
    label: &'static str,
    due: Due,
    /// Whether a record due then has already reached its terminal status at the
    /// observation.
    settled: bool,
}

/// The rows, spanning the due instant: well to either side of the observation, one step to
/// either side of it, and the instant itself.
const CASES: &[Case] = &[
    Case {
        label: "the terminal status fell due well before the observation",
        due: Due::Before(WELL_CLEAR),
        settled: true,
    },
    Case {
        label: "it fell due one step before the observation",
        due: Due::Before(ONE_STEP),
        settled: true,
    },
    Case {
        label: "it falls due at exactly the observation",
        due: Due::At,
        settled: true,
    },
    Case {
        label: "it falls due one step after the observation",
        due: Due::After(ONE_STEP),
        settled: false,
    },
    Case {
        label: "it falls due well after the observation",
        due: Due::After(WELL_CLEAR),
        settled: false,
    },
];

/// Which reader a record is read back through, which is also which kind of record it is.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// The `Operation` record a control call files, read by `GetOperation`.
    Operation,
    /// The `ConfigurationCheckOperation` a check run files, read by
    /// `GetConfigurationCheckOperation`.
    ConfigurationCheck,
}

impl Kind {
    /// The request URI of this kind's reader.
    fn path(self) -> &'static str {
        match self {
            Kind::Operation => "/get-operation",
            Kind::ConfigurationCheck => "/get-configuration-check-operation",
        }
    }

    /// The response member that reader reports the record in.
    fn member(self) -> &'static str {
        match self {
            Kind::Operation => "Operation",
            Kind::ConfigurationCheck => "ConfigurationCheckOperation",
        }
    }
}

/// The instant a row's record has its terminal status fall due.
fn due_at(observed: SystemTime, due: Due) -> SystemTime {
    match due {
        Due::Before(gap) => observed - gap,
        Due::At => observed,
        Due::After(gap) => observed + gap,
    }
}

/// Look at `GetApplication` until the application `id` names is `ACTIVATED`, so the rows
/// file their records against a registration that has already settled.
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
            "application {id:?}: expected it to reach {APPLICATION_STATUS_ACTIVATED}, got {reply:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The record `kind` holds under `id`, read back over the wire.
async fn read_record(emulator: &Emulator, case: &str, kind: Kind, id: &str) -> Value {
    let reply = emulator.send(kind.path(), json!({"OperationId": id})).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?} ({kind:?}): the record {id:?} must still resolve, got {reply:?}"
    );
    reply
        .member(kind.member())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?} ({kind:?}): expected a record, got {reply:?}"))
}

/// The `OperationStatus` a read record reports.
fn status_of(record: &Value) -> String {
    record
        .get("Status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: both kinds of retained record are owed their terminal status by exactly the same
/// test — still running, and the instant that status falls due reached, the due instant
/// itself included — so `GetOperation` and `GetConfigurationCheckOperation` report work
/// the clock has finished as finished at the very same instant.
#[tokio::test]
async fn both_retained_record_kinds_fall_due_at_the_same_instant() {
    let emulator = Emulator::new();
    let application_id = "HDB-DUE";
    let registered = emulator
        .send(
            "/register-application",
            valid_registration(application_id, "HANA"),
        )
        .await;
    assert_eq!(
        registered.status, 200,
        "expected 200 from RegisterApplication, got {registered:?}"
    );
    await_activated(&emulator, application_id).await;

    // Any catalogued check will do: when a run is owed its outcome is no part of which
    // rules it evaluates.
    let check = CONFIGURATION_CHECK_TYPE_VALUES
        .first()
        .expect("the model catalogues at least one configuration check");

    let observed = SystemTime::now() + OBSERVATION_LEAD;
    // One record of each kind per row, keyed by the row it belongs to and the reader it is
    // read back through.
    let mut filed: Vec<(usize, Kind, String)> = Vec::new();
    emulator.with_state(|state| {
        let region = state.region_entry(REGION);
        let application = region
            .applications
            .get(application_id)
            .cloned()
            .expect("the registration the rows file their records against");
        for (index, case) in CASES.iter().enumerate() {
            let due = due_at(observed, case.due);
            let operation = region.record_operation(
                OPERATION_TYPE_START_APPLICATION,
                &application,
                HashMap::new(),
                observed,
            );
            region
                .operations
                .get_mut(&operation)
                .expect("the operation record just filed")
                .terminal_due_at = due;
            filed.push((index, Kind::Operation, operation));

            let run = region
                .record_configuration_check(&application, check, observed)
                .id;
            region
                .configuration_check_operations
                .get_mut(&run)
                .expect("the configuration check record just filed")
                .terminal_due_at = due;
            filed.push((index, Kind::ConfigurationCheck, run));
        }
    });

    // The premise: every record is still running before the observation, whichever side of
    // it its terminal status falls due on — so what a row observes below is the due test
    // and not a record that was finished all along.
    for (index, kind, id) in &filed {
        let case = CASES[*index].label;
        let record = read_record(&emulator, case, *kind, id).await;
        assert_eq!(
            status_of(&record),
            INPROGRESS,
            "case {case:?} ({kind:?}): a record whose terminal status is not due yet is \
             {INPROGRESS}, got {record:?}"
        );
        assert!(
            record.get("EndTime").is_none_or(Value::is_null),
            "case {case:?} ({kind:?}): a record that has not finished reports no EndTime, got \
             {record:?}"
        );
    }

    // ONE observation, at ONE instant, for every record of both kinds.
    emulator.with_state(|state| state.region_entry(REGION).settle(observed));

    for (index, kind, id) in &filed {
        let Case { label, settled, .. } = CASES[*index];
        let record = read_record(&emulator, label, *kind, id).await;
        let status = status_of(&record);
        if settled {
            assert_eq!(
                status, SUCCESS,
                "case {label:?} ({kind:?}): the clock owes this record its terminal status by \
                 the observation, so it reports {SUCCESS}, got {record:?}"
            );
            assert!(
                record.get("EndTime").is_some_and(|end| !end.is_null()),
                "case {label:?} ({kind:?}): a record that has finished reports the instant it \
                 ended, got {record:?}"
            );
        } else {
            assert_eq!(
                status, INPROGRESS,
                "case {label:?} ({kind:?}): the terminal status of this record is not due at the \
                 observation, so it is still {INPROGRESS}, got {record:?}"
            );
            assert!(
                record.get("EndTime").is_none_or(Value::is_null),
                "case {label:?} ({kind:?}): a record that has not finished reports no EndTime, \
                 got {record:?}"
            );
        }
    }
}
