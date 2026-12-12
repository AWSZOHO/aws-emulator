// SPDX-License-Identifier: CC0-1.0

//! What a DEREGISTRATION leaves of the configuration check runs started against the
//! application, driven over the wire.
//!
//! RULE under test: a configuration check operation is the record of a call already
//! made, scoped to the registration it was started against — so an `OperationId`
//! `StartConfigurationChecks` handed out keeps naming a record once that registration has
//! ended (`GetConfigurationCheckOperation` resolves it, and a run that had finished keeps
//! the status, the `EndTime`, the `RuleStatusCounts` and the sub-check and rule results it
//! produced), a run that had NOT finished when the registration ended reaches the
//! modelled failure status explaining that the application it was started against stopped
//! being registered, and a later registration made under the same `ApplicationId` is a
//! NEW application whose own listing reports none of those runs.
//!
//! The rows span what the rule generalises over: the state the run is in when the
//! registration ends (still going, already finished), how many runs the start filed (one
//! check, the whole modelled `ConfigurationCheckType` catalogue) and whether the same
//! `ApplicationId` is registered again afterwards.
//!
//! Every call goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint validation, the handler and the response serialization all run exactly as
//! they do in the emulator binary. ONE thing is not done over the wire: the instant a
//! started run is DUE to finish is moved in the store, so a row whose registration ends
//! while a run is still going ends it strictly inside that run's span by construction
//! instead of racing a span measured in milliseconds. Nothing is placed and nothing is
//! settled by hand: every record under test is one a call of this service filed, and the
//! status each one ends in is the one the emulator's own clock brings it to.
//!
//! Nothing here waits for a fixed time: every wait looks again for the CONDITION until it
//! holds or a generous deadline passes.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONFIGURATION_CHECK_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    configuration_check_subject_gone_message, OPERATION_STATUS_ERROR,
    OPERATION_STATUS_INPROGRESS, OPERATION_STATUS_SUCCESS,
};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::configuration_checks::{field, read_record, started, string_field};

/// How long a poll for a change the clock owes may go on before the case fails. Generous
/// on purpose: nothing in the emulator sleeps, so every wait below looks again for the
/// CONDITION and this only stops a broken build polling forever. It pins nothing about
/// how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// How far ahead a run's due instant is moved to hold it open: longer than the whole
/// case takes, so the run cannot reach its terminal status until the case makes it due.
const HELD_OPEN: Duration = Duration::from_secs(3_600);

/// The `ApplicationId` every row registers, deregisters and — some rows — registers
/// again.
const APPLICATION: &str = "HDB-OUTLIVE";

/// The `ApplicationStatus` a registration whose discovery succeeded settles in.
const ACTIVATED: &str = "ACTIVATED";

/// The error code a listing scoped to an `ApplicationId` this account has not registered
/// is refused with (`smithy_query(query="operation",
/// operation="ListConfigurationCheckOperations")`: `ResourceNotFoundException`
/// `@httpError 404`).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The listings and readers this suite drives besides the ones the harness owns.
const LIST_OPERATIONS: &str = "/list-configuration-check-operations";
const SUB_CHECK_RESULTS: &str = "/list-sub-check-results";
const RULE_RESULTS: &str = "/list-sub-check-rule-results";

/// One run a start filed: the `OperationId` the response handed out and the
/// `ConfigurationCheckType` it was started for.
#[derive(Debug, Clone)]
struct Run {
    id: String,
    check: String,
}

/// The state the run is in when the registration it was started against ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WhenDeregistered {
    /// Still going: the registration ends strictly inside the run's span.
    StillGoing,
    /// Already finished, with the results its rules produced.
    AlreadyFinished,
}

/// One row.
struct Case {
    label: &'static str,
    /// The `ConfigurationCheckIds` the start carries; `None` leaves the member absent,
    /// which starts the whole modelled catalogue.
    checks: Option<&'static [&'static str]>,
    when: WhenDeregistered,
    /// Whether the same `ApplicationId` is registered again after the deregistration.
    reregister: bool,
}

/// The rows. The single-check rows name the catalogue's first value rather than a check
/// written out here, so a change to the model's `ConfigurationCheckType` enum keeps them
/// exercising the rule.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "one run still going when the registration ends",
            checks: Some(&CONFIGURATION_CHECK_TYPE_VALUES[..1]),
            when: WhenDeregistered::StillGoing,
            reregister: false,
        },
        Case {
            label: "every check of the catalogue still going when the registration ends",
            checks: None,
            when: WhenDeregistered::StillGoing,
            reregister: false,
        },
        Case {
            label: "a run still going, the id registered again before it is due",
            checks: Some(&CONFIGURATION_CHECK_TYPE_VALUES[..1]),
            when: WhenDeregistered::StillGoing,
            reregister: true,
        },
        Case {
            label: "a run that had already finished",
            checks: Some(&CONFIGURATION_CHECK_TYPE_VALUES[..1]),
            when: WhenDeregistered::AlreadyFinished,
            reregister: false,
        },
        Case {
            label: "every check of the catalogue finished, the id registered again",
            checks: None,
            when: WhenDeregistered::AlreadyFinished,
            reregister: true,
        },
    ]
}

/// Register `APPLICATION` and look at `GetApplication` until it reports `ACTIVATED`, so
/// a run is started against a registration that has settled.
async fn register_and_activate(emulator: &Emulator, case: &str) {
    let reply = emulator
        .send("/register-application", valid_registration(APPLICATION, "HANA"))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = emulator
            .send("/get-application", json!({"ApplicationId": APPLICATION}))
            .await;
        if read.app_str("Status") == ACTIVATED {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {APPLICATION} to reach {ACTIVATED}, last read {read:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Start the row's checks and answer the runs the response handed ids out for, each
/// asserted to start `INPROGRESS`.
async fn start_runs(emulator: &Emulator, case: &str, checks: Option<&[&str]>) -> Vec<Run> {
    let mut body = json!({"ApplicationId": APPLICATION});
    if let Some(checks) = checks {
        body.as_object_mut()
            .expect("the request body is a JSON object")
            .insert("ConfigurationCheckIds".to_string(), json!(checks));
    }
    let reply = emulator.start_checks(body).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from StartConfigurationChecks, got {reply:?}"
    );
    let expected = checks.map_or(CONFIGURATION_CHECK_TYPE_VALUES.len(), <[&str]>::len);
    let operations = started(&reply);
    assert_eq!(
        operations.len(),
        expected,
        "case {case:?}: expected {expected} started run(s), got {operations:?}"
    );
    operations
        .iter()
        .map(|operation| {
            assert_eq!(
                string_field(operation, "Status"),
                OPERATION_STATUS_INPROGRESS,
                "case {case:?}: a started run is {OPERATION_STATUS_INPROGRESS}, got \
                 {operation:?}"
            );
            Run {
                id: string_field(operation, "Id"),
                check: string_field(operation, "ConfigurationCheckId"),
            }
        })
        .collect()
}

/// Move the due instant of each of `runs` so none of them can finish before the case
/// makes it due.
///
/// The ONE thing this suite does not do over the wire, and the reason it can: nothing in
/// the emulator sleeps and no record settles on its own — a change the clock owes is
/// materialised by the next CALL — so a run is still `INPROGRESS` here however long the
/// host took to return from the start, whatever this then sets its due instant to.
fn hold_runs_open(emulator: &Emulator, case: &str, runs: &[Run]) {
    let held_until = SystemTime::now() + HELD_OPEN;
    emulator.with_state(|state| {
        let region = state.region_entry(REGION);
        for run in runs {
            let record = region
                .configuration_check_operations
                .get_mut(&run.id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the run {} the start just filed", run.id)
                });
            assert_eq!(
                record.status, OPERATION_STATUS_INPROGRESS,
                "case {case:?}: the run {} has not been settled by anything yet, got {:?}",
                run.id, record.status
            );
            record.terminal_due_at = held_until;
        }
    });
}

/// Make each of `runs` due to finish now, so the next call brings it to its terminal
/// status — the counterpart of [`hold_runs_open`].
fn make_runs_due(emulator: &Emulator, case: &str, runs: &[Run]) {
    let due_at = SystemTime::now();
    emulator.with_state(|state| {
        let region = state.region_entry(REGION);
        for run in runs {
            let record = region
                .configuration_check_operations
                .get_mut(&run.id)
                .unwrap_or_else(|| panic!("case {case:?}: the run {} is still held", run.id));
            record.terminal_due_at = due_at;
        }
    });
}

/// Look at `GetConfigurationCheckOperation` until the run `operation_id` names has left
/// `INPROGRESS`, and answer the record it then reports.
async fn wait_until_run_ends(emulator: &Emulator, case: &str, operation_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = emulator.get_check(operation_id).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from GetConfigurationCheckOperation for \
             {operation_id}, got {reply:?}"
        );
        let record = read_record(&reply);
        if string_field(&record, "Status") != OPERATION_STATUS_INPROGRESS {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected run {operation_id} to end, last read {record:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The `SubCheckResultId`s `ListSubCheckResults` reports for `operation_id`, in the order
/// it reports them.
async fn sub_check_ids(emulator: &Emulator, case: &str, operation_id: &str) -> Vec<String> {
    let reply = emulator
        .send(SUB_CHECK_RESULTS, json!({"OperationId": operation_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ListSubCheckResults for {operation_id}, got \
         {reply:?}"
    );
    reply
        .member("SubCheckResults")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| string_field(result, "Id"))
        .collect()
}

/// Every `OperationId` `ListConfigurationCheckOperations` reports for `APPLICATION` in
/// `ALL_OPERATIONS` mode — every record of the registration that id names now, nothing
/// collapsed.
async fn listed_run_ids(emulator: &Emulator, case: &str) -> Vec<String> {
    let reply = emulator
        .send(
            LIST_OPERATIONS,
            json!({"ApplicationId": APPLICATION, "ListMode": "ALL_OPERATIONS"}),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ListConfigurationCheckOperations, got {reply:?}"
    );
    reply
        .member("ConfigurationCheckOperations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|operation| string_field(operation, "Id"))
        .collect()
}

/// Drive one row.
async fn drive(case: &Case) {
    let label = case.label;
    let emulator = Emulator::new();
    register_and_activate(&emulator, label).await;
    let runs = start_runs(&emulator, label, case.checks).await;

    // What each run reports, and what its results are, BEFORE the registration ends: the
    // state the row puts it in, and the reading a finished run has to keep.
    match case.when {
        WhenDeregistered::StillGoing => hold_runs_open(&emulator, label, &runs),
        WhenDeregistered::AlreadyFinished => {
            for run in &runs {
                let record = wait_until_run_ends(&emulator, label, &run.id).await;
                assert_eq!(
                    string_field(&record, "Status"),
                    OPERATION_STATUS_SUCCESS,
                    "case {label:?}: a run whose rules ran ends in {OPERATION_STATUS_SUCCESS}, \
                     got {record:?}"
                );
            }
        }
    }
    let mut before: Vec<(Value, Vec<String>)> = Vec::with_capacity(runs.len());
    for run in &runs {
        let reply = emulator.get_check(&run.id).await;
        assert_eq!(
            reply.status, 200,
            "case {label:?}: the run {} must resolve while its registration lives, got \
             {reply:?}",
            run.id
        );
        let results = sub_check_ids(&emulator, label, &run.id).await;
        before.push((read_record(&reply), results));
    }

    let deregistered = emulator
        .send(
            "/deregister-application",
            json!({"ApplicationId": APPLICATION}),
        )
        .await;
    assert_eq!(
        deregistered.status, 200,
        "case {label:?}: expected 200 from DeregisterApplication, got {deregistered:?}"
    );

    if case.reregister {
        register_and_activate(&emulator, label).await;
    }
    if case.when == WhenDeregistered::StillGoing {
        make_runs_due(&emulator, label, &runs);
    }

    for (run, (before, before_results)) in runs.iter().zip(before) {
        let record = wait_until_run_ends(&emulator, label, &run.id).await;
        assert_eq!(
            (
                string_field(&record, "Id"),
                string_field(&record, "ApplicationId"),
                string_field(&record, "ConfigurationCheckId"),
            ),
            (
                run.id.clone(),
                APPLICATION.to_string(),
                run.check.clone(),
            ),
            "case {label:?}: the record must still be the run the start filed, got {record:?}"
        );
        match case.when {
            WhenDeregistered::StillGoing => {
                assert_eq!(
                    string_field(&record, "Status"),
                    OPERATION_STATUS_ERROR,
                    "case {label:?}: a run whose subject stopped being registered ends in \
                     {OPERATION_STATUS_ERROR}, got {record:?}"
                );
                assert_eq!(
                    string_field(&record, "StatusMessage"),
                    configuration_check_subject_gone_message(APPLICATION),
                    "case {label:?}: the record must explain that status, got {record:?}"
                );
                assert!(
                    field(&record, "EndTime").is_some(),
                    "case {label:?}: a run that ended reports the instant it ended, got \
                     {record:?}"
                );
                assert!(
                    field(&record, "RuleStatusCounts").is_none(),
                    "case {label:?}: a run whose rules were not evaluated has no results to \
                     count, got {record:?}"
                );
                let results = sub_check_ids(&emulator, label, &run.id).await;
                assert!(
                    results.is_empty(),
                    "case {label:?}: a run whose rules were not evaluated produced no \
                     sub-check result, got {results:?}"
                );
            }
            WhenDeregistered::AlreadyFinished => {
                assert_eq!(
                    record, before,
                    "case {label:?}: the record of a finished run must not change when the \
                     registration ends, expected {before:?}, got {record:?}"
                );
                let results = sub_check_ids(&emulator, label, &run.id).await;
                assert!(
                    !results.is_empty() && results == before_results,
                    "case {label:?}: the run must keep the results it produced \
                     ({before_results:?}), got {results:?}"
                );
                let rules = emulator
                    .send(RULE_RESULTS, json!({"SubCheckResultId": results[0]}))
                    .await;
                assert_eq!(
                    rules.status, 200,
                    "case {label:?}: the rule results of {} must still resolve, got {rules:?}",
                    results[0]
                );
            }
        }
    }

    // The LISTING is scoped to the application the request names, which is the
    // registration that id names NOW: an id no registration answers for is refused as not
    // found, and a registration made again under the same id reports none of the dead
    // one's runs — only the runs started against itself.
    let dead_ids: Vec<String> = runs.iter().map(|run| run.id.clone()).collect();
    if case.reregister {
        let listed = listed_run_ids(&emulator, label).await;
        assert!(
            listed.is_empty(),
            "case {label:?}: a new registration inherits none of the dead registration's \
             runs ({dead_ids:?}), got {listed:?}"
        );
        let fresh = start_runs(&emulator, label, Some(&CONFIGURATION_CHECK_TYPE_VALUES[..1])).await;
        let listed = listed_run_ids(&emulator, label).await;
        assert_eq!(
            listed,
            vec![fresh[0].id.clone()],
            "case {label:?}: the listing reports the runs of this registration alone, got \
             {listed:?}"
        );
    } else {
        let refused = emulator
            .send(LIST_OPERATIONS, json!({"ApplicationId": APPLICATION}))
            .await;
        assert_eq!(
            (refused.status, refused.code()),
            (404, RESOURCE_NOT_FOUND),
            "case {label:?}: a listing scoped to an id no registration answers for is \
             refused, got {refused:?}"
        );
    }
}

/// RULE: deregistering an application does not retract the configuration check operations
/// it was the subject of — each keeps naming a record resolvable by the id the start
/// handed out, a run that had finished keeps what it reported and produced, a run that had
/// not finished ends in the modelled failure status saying its subject stopped being
/// registered, and a registration made again under the same id reports none of those runs
/// as its own.
#[tokio::test]
async fn a_configuration_check_run_outlives_the_registration_it_inspected() {
    for case in cases() {
        drive(&case).await;
    }
}
