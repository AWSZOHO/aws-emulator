// SPDX-License-Identifier: CC0-1.0

//! What a `RuleResult$Metadata` entry of a configuration check run may carry, driven over
//! the wire.
//!
//! RULE under test: a reported metadata value is the longest run of WHOLE names, joined
//! the way the value joins them, that fits the modelled `RuleResultMetadataValue` length
//! of 1..1000 CHARACTERS (`smithy_query(query="shape", shape="RuleResultMetadataValue")`),
//! so a value that cannot carry one whole name contributes NO entry rather than an empty
//! or a halved one — while the rest of the result (its status, its message and the
//! entries that do fit) is reported as it always is.
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the restJson1 routing, the boundary constraint validation, the handler and
//! the response serialization all run exactly as they do in the emulator binary. Nothing
//! reaches into `crate::state` to place a record: every rule result under test is one a
//! `StartConfigurationChecks` call actually produced for a registration
//! `RegisterApplication` actually accepted.
//!
//! The rows span what the rule generalises over — how long the names a value lists are
//! and how many of them there are: one name exactly at the published bound, one a single
//! character past it, one past it whose only separator STARTS it (so no whole name is
//! reportable and nothing but the separator would fit), and a registration naming more
//! whole names than one value holds.
//!
//! Nothing here waits for a fixed time: every wait looks again for the CONDITION until it
//! holds or a generous deadline passes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::state::{
    ConfigurationRule, MAX_RULE_RESULT_METADATA_VALUE_LENGTH,
};

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::configuration_checks::{field, read_record, started, string_field};
use crate::resource_tags::database_arn;

/// How long a poll for a change the clock owes may go on before the case fails. Generous
/// on purpose: nothing in the emulator sleeps, so every wait below looks again for the
/// CONDITION and this only stops a broken build polling forever. It pins nothing about
/// how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// The `ApplicationStatus` a registration whose discovery succeeded settles in, and the
/// two `OperationStatus` values a configuration check run passes through.
const ACTIVATED: &str = "ACTIVATED";
const INPROGRESS: &str = "INPROGRESS";
const SUCCESS: &str = "SUCCESS";

/// The bound a `RuleResultMetadata` value is reported within, in characters — the
/// service's own statement of the modelled length, so a model that moves it moves these
/// rows with it.
const BOUND: usize = MAX_RULE_RESULT_METADATA_VALUE_LENGTH;

/// The longest `DatabaseName` an `ApplicationCredential` admits
/// (`smithy_query(query="shape", shape="ApplicationCredential")`: length 1..100), which
/// the row naming more databases than one metadata value holds is built on.
const MAX_DATABASE_NAME_LENGTH: usize = 100;

/// What joins the names a metadata value lists, as the value itself carries them.
const SEPARATOR: char = ',';

/// One row: a registration, and what the `HanaDatabaseRegistered` rule of a run against
/// it must report.
struct Case {
    label: &'static str,
    application_id: &'static str,
    /// The `RegisterApplication` body, which is what decides the names the rule lists.
    registration: Value,
    /// The `DatabaseNames` value the result must carry, or `None` when it must carry no
    /// such entry at all.
    database_names: Option<String>,
    /// The `DatabaseCount` of the same result, which is reported whatever becomes of
    /// `DatabaseNames`.
    database_count: String,
    /// A database name the result's `Message` names, so a row proves the service really
    /// holds the name its metadata could not carry.
    named_in_message: String,
}

/// A database name of `length` characters.
fn name_of_length(length: usize) -> String {
    "a".repeat(length)
}

/// A database name of `length` characters whose FIRST character is the separator a
/// metadata value joins names with: the form for which the only element boundary inside
/// the bound sits at the very front, so no whole name fits.
fn separator_leading_name(length: usize) -> String {
    format!("{SEPARATOR}{}", "a".repeat(length - 1))
}

/// `count` database names of the longest length a credential may name one by, in the
/// order their `DatabaseId`s put them in (the ids are the names upper-cased, so the
/// zero-padded numbering is that order).
fn long_names(count: usize) -> Vec<String> {
    (0..count)
        .map(|n| format!("TENANT{n:0>width$}", width = MAX_DATABASE_NAME_LENGTH - 6))
        .collect()
}

/// An `SAP_ABAP` registration naming its SAP HANA database by an ARN whose resource
/// segment is `database_name` — the way a registration that is not itself a HANA system
/// names the database it runs on, and the only way a database name longer than a
/// credential's may reach the rules.
fn registration_naming_database(application_id: &str, database_name: &str) -> Value {
    let mut body = valid_registration(application_id, "SAP_ABAP");
    body.as_object_mut()
        .expect("the registration builder answers a JSON object")
        .insert(
            "DatabaseArn".to_string(),
            json!(database_arn(REGION, application_id, database_name)),
        );
    body
}

/// The rows.
fn cases() -> Vec<Case> {
    let names = long_names(20);
    // Each name is 100 characters and costs one separator after the first, so nine whole
    // names is the longest run that fits: 9 * 100 + 8 = 908 characters, where a tenth
    // would make 1009.
    let whole_run = 9;
    let at_the_bound = name_of_length(BOUND);
    let past_the_bound = name_of_length(BOUND + 1);
    let separator_leading = separator_leading_name(BOUND + 1);
    vec![
        Case {
            label: "one name exactly at the bound",
            application_id: "METADATA-AT-BOUND",
            registration: registration_naming_database("METADATA-AT-BOUND", &at_the_bound),
            database_names: Some(at_the_bound.clone()),
            database_count: "1".to_string(),
            named_in_message: at_the_bound,
        },
        Case {
            label: "one name one character past the bound",
            application_id: "METADATA-PAST-BOUND",
            registration: registration_naming_database("METADATA-PAST-BOUND", &past_the_bound),
            database_names: None,
            database_count: "1".to_string(),
            named_in_message: past_the_bound,
        },
        Case {
            label: "one name past the bound whose only separator starts it",
            application_id: "METADATA-LEADING-SEPARATOR",
            registration: registration_naming_database(
                "METADATA-LEADING-SEPARATOR",
                &separator_leading,
            ),
            database_names: None,
            database_count: "1".to_string(),
            named_in_message: separator_leading,
        },
        Case {
            label: "more whole names than one value holds",
            application_id: "METADATA-MANY-NAMES",
            registration: json!({
                "ApplicationId": "METADATA-MANY-NAMES",
                "ApplicationType": "HANA",
                "Instances": ["i-0123456789abcdef0"],
                "Sid": "HDB",
                "SapInstanceNumber": "00",
                "Credentials": names
                    .iter()
                    .enumerate()
                    .map(|(n, name)| json!({
                        "DatabaseName": name,
                        "CredentialType": "ADMIN",
                        // `SecretId` is bounded at 1..100 characters, so it names the
                        // credential by its position rather than by the long name.
                        "SecretId": format!("sap/hdb/admin-{n}"),
                    }))
                    .collect::<Vec<Value>>(),
            }),
            database_names: Some(names[..whole_run].join(&SEPARATOR.to_string())),
            database_count: names.len().to_string(),
            named_in_message: names[0].clone(),
        },
    ]
}

/// Register the row's application and look at `GetApplication` until it reports
/// `ACTIVATED`, so a run is started against a registration that has settled.
async fn register_and_activate(emulator: &Emulator, case: &str, registration: &Value) {
    let application_id = string_field(registration, "ApplicationId");
    let reply = emulator
        .send("/register-application", registration.clone())
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = emulator
            .send("/get-application", json!({"ApplicationId": application_id}))
            .await;
        if read.app_str("Status") == ACTIVATED {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {application_id:?} to reach {ACTIVATED}, last read {read:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Look at `GetConfigurationCheckOperation` until the run `operation_id` names has left
/// `INPROGRESS`, which is when its rules have been evaluated.
async fn wait_until_run_succeeds(emulator: &Emulator, case: &str, operation_id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let record = read_record(&emulator.get_check(operation_id).await);
        let status = string_field(&record, "Status");
        if status != INPROGRESS {
            assert_eq!(
                status, SUCCESS,
                "case {case:?}: a run whose rules were evaluated ends in {SUCCESS}, got \
                 {record:?}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected run {operation_id:?} to end, last read {record:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The `Metadata` of a `RuleResult`, as the response reports it.
fn metadata_of(result: &Value) -> BTreeMap<String, String> {
    field(result, "Metadata")
        .and_then(Value::as_object)
        .map(|entries| {
            entries
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: every `RuleResult$Metadata` entry a run reports carries a value of 1..1000
/// characters listing only WHOLE names, and a value that cannot carry one whole name is
/// reported as no entry at all.
#[tokio::test]
async fn metadata_carries_only_whole_names_within_the_modelled_bound() {
    for case in cases() {
        let Case {
            label,
            application_id,
            registration,
            database_names,
            database_count,
            named_in_message,
        } = case;
        // One emulator per row: the rows are independent registrations, not a sequence.
        let emulator = Emulator::new();
        register_and_activate(&emulator, label, &registration).await;

        // The whole catalogue in one call, so every rule of every check reports for the
        // row and the bound is pinned on all of their metadata, not only one rule's.
        let start = emulator
            .start_checks(json!({"ApplicationId": application_id}))
            .await;
        assert_eq!(
            start.status, 200,
            "case {label:?}: expected 200 from StartConfigurationChecks, got {start:?}"
        );
        let operations = started(&start);
        assert!(
            !operations.is_empty(),
            "case {label:?}: a start of the whole catalogue starts a run, got {start:?}"
        );

        let mut results: BTreeMap<String, Value> = BTreeMap::new();
        for operation in &operations {
            let operation_id = string_field(operation, "Id");
            wait_until_run_succeeds(&emulator, label, &operation_id).await;
            for (description, result) in emulator.rule_results_by_description(&operation_id).await {
                results.insert(description, result);
            }
        }

        // Whatever the row, no entry of any result breaks the modelled length.
        for (description, result) in &results {
            for (key, value) in metadata_of(result) {
                let length = value.chars().count();
                assert!(
                    (1..=BOUND).contains(&length),
                    "case {label:?}: metadata {key:?} of {description:?} must be within the \
                     modelled length, got {length} characters"
                );
            }
        }

        let rule = ConfigurationRule::HanaDatabaseRegistered;
        let result = results
            .get(rule.description())
            .unwrap_or_else(|| panic!("case {label:?}: the run reports {rule:?}, got {results:?}"));
        let metadata = metadata_of(result);
        assert_eq!(
            metadata.get("DatabaseNames").cloned(),
            database_names,
            "case {label:?}: expected DatabaseNames {database_names:?}, got {metadata:?}"
        );
        assert_eq!(
            metadata.get("DatabaseCount").cloned(),
            Some(database_count.clone()),
            "case {label:?}: expected DatabaseCount {database_count:?}, got {metadata:?}"
        );
        // The names the metadata could not carry are names the service holds: the
        // result's own message states them, so a missing entry is a value left out and
        // not a database the registration never produced.
        let message = string_field(result, "Message");
        assert!(
            message.contains(&named_in_message),
            "case {label:?}: expected the message to name the database the application \
             holds, got {message:?}"
        );
        // Every name the value does list is a whole one, which is what makes a listed
        // name usable: it is one of the names the message states.
        if let Some(listed) = metadata.get("DatabaseNames") {
            for name in listed.split(SEPARATOR) {
                assert!(
                    message.contains(name),
                    "case {label:?}: expected every listed name to be a whole name of the \
                     application, got {name:?} in {listed:?}"
                );
            }
        }
    }
}
