// SPDX-License-Identifier: CC0-1.0

//! Which members `ListOperations` filters by, driven over the wire.
//!
//! Every case goes through the real router with the owner of the Amazon EC2 instances
//! mounted beside this service (the harness `tests/all/ec2_instance_shutdown.rs` owns,
//! built on the one `tests/all/application_lifecycle.rs` every suite of this target
//! drives), so the restJson1 routing, the boundary constraint validation, the discovery
//! hop into EC2, the handler and the response serialization all run exactly as they do in
//! the emulator binary. Nothing reaches into `crate::state`: what a row reports is read
//! off the listing itself, and every expectation is stated over that.
//!
//! RULE under test: a filtered listing admits as `Filter$Name` exactly the string-valued
//! members of the shape it returns, and compares a filter against the very value the
//! reported row carries for that member — so every value a row shows can be filtered by,
//! a row that reports nothing for a member matches no filter on it, and a name the shape
//! does not give as a string member is refused as `ValidationException` (HTTP 400) naming
//! the catalogue.
//!
//! The rows span what the rule generalises over: every string-valued member of
//! `Operation`, records whose work was carried out beside one whose work the owner of its
//! instance could not carry out (so one row of the same listing EXPLAINS its status and
//! the others report nothing for that member), every `FilterOperator` the model declares,
//! each distinct value the rows report for a member and a value none of them reports, and
//! prose longer than the modelled `Filter$Value` bound compared by its leading characters;
//! and, as the refused rows, the shape's non-string members, a member of another listing's
//! shape, a name in the wrong case and a name no shape of this service carries.
//!
//! Nothing here waits a fixed time: every span it crosses is a stored due instant and
//! nothing in the emulator sleeps for one, so a case LOOKS AGAIN until the condition holds
//! or [`SETTLE_DEADLINE`] passes, and no assertion is made about elapsed time.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::FILTER_OPERATOR_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    FILTER_VALUE_MAX_LENGTH, OPERATION_FILTER_NAMES, OPERATION_STATUS_INPROGRESS,
};

use crate::configuration_checks::{field, string_field};
use crate::ec2_instance_shutdown::{await_instance_states, registration, Emulator as WithEc2};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The application the records are filed against.
const APPLICATION: &str = "HDB-OPS-FILTERS";

/// The string-valued members the model gives `Operation`, the shape `ListOperations`
/// returns — `smithy_query(query="shape", shape="Operation")`: `Id`, `ResourceType`,
/// `ResourceId` and `ResourceArn` target strings, `Status` a string enum, `Type` an
/// `OperationType` and `StatusMessage` a `String`. Its other members are a map and three
/// timestamps, so no single string of a row answers a filter on them.
///
/// Written out here rather than read off the crate, so the crate's catalogue is checked
/// against the model instead of against itself.
const STRING_VALUED_MEMBERS: &[&str] = &[
    "Id",
    "Type",
    "Status",
    "StatusMessage",
    "ResourceType",
    "ResourceId",
    "ResourceArn",
];

/// The members `Operation` gives that are NOT string-valued, from the same query: the
/// properties map and the three timestamps.
const NON_STRING_MEMBERS: &[&str] = &["Properties", "StartTime", "EndTime", "LastUpdatedTime"];

/// A `Filter$Value` no row reports for any member, inside the modelled length bound.
const UNREPORTED_VALUE: &str = "no-row-reports-this-value";

/// A `Filter$Value` that orders AFTER every value a row reports, inside the modelled
/// length bound: the ordering operators are compared from both sides of the set.
const ABOVE_EVERY_VALUE: &str = "~~~~~~~~";

/// How long a condition another clock owes is given to come about.
///
/// Generous on purpose: the condition is a stored due instant and nothing sleeps for one,
/// so a case looks again until it holds. All this bound is for is that a condition which
/// never comes fails instead of hanging; nothing asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before reading again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `Operations` of a listing reply body.
fn listed(body: &Value) -> Vec<Value> {
    body.get("Operations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `Id`s of some rows, as a set: which records a filter selects is what a row's
/// expectation is about, and the order is pinned by `tests/all/list_operations.rs`.
fn id_set(rows: &[Value]) -> BTreeSet<String> {
    rows.iter().map(|row| string_field(row, "Id")).collect()
}

/// The value `row` reports for `member`, or `None` when it reports none.
fn reported(row: &Value, member: &str) -> Option<String> {
    field(row, member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// One `ListOperations` request carrying `filters`, which must be served.
async fn list_operations(emulator: &WithEc2, filters: Vec<Value>) -> Value {
    let mut body = json!({"ApplicationId": APPLICATION});
    if !filters.is_empty() {
        body["Filters"] = Value::Array(filters);
    }
    emulator.ssm_sap("/list-operations", body).await
}

/// Every record filed against the application, once the clock has brought all of them to a
/// terminal status — so what a row reports cannot change under the filters below.
async fn settled_rows(emulator: &WithEc2, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let rows = listed(&list_operations(emulator, Vec::new()).await);
        let settled = !rows.is_empty()
            && rows
                .iter()
                .all(|row| string_field(row, "Status") != OPERATION_STATUS_INPROGRESS);
        if settled {
            return rows;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every record of {APPLICATION} to settle, got {rows:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Register the application, then file two more records against it whose work the owner of
/// its instance could and could not carry out, and answer the settled rows.
///
/// A record EXPLAINS a status the service could not carry out, so this is how one listing
/// comes to hold rows that report a `StatusMessage` beside rows that report none: a
/// re-discovery run while the owner reports the instance stopped cannot be carried out,
/// and the identical call once the owner reports it running again can.
async fn mixed_rows(emulator: &WithEc2) -> Vec<Value> {
    let instance = emulator.launch_running(1).await[0].clone();
    let instances = [instance.clone()];
    emulator
        .ssm_sap(
            "/register-application",
            registration(APPLICATION, &instance, &[]),
        )
        .await;
    settled_rows(emulator, "the registration").await;

    // Stopped: the re-discovery a refresh runs on the instance cannot be carried out, so
    // that record settles in error explaining itself with the refusal it ran into.
    emulator
        .ec2()
        .stop_instances()
        .instance_ids(&instance)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must stop {instance}: {error:?}"));
    await_instance_states(emulator, "a stopped instance", &instances, "stopped").await;
    emulator
        .ssm_sap(
            "/start-application-refresh",
            json!({"ApplicationId": APPLICATION}),
        )
        .await;
    settled_rows(emulator, "the refresh over a stopped instance").await;

    // Running again: the identical call is carried out, so its record has nothing to
    // explain.
    emulator
        .ec2()
        .start_instances()
        .instance_ids(&instance)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must start {instance}: {error:?}"));
    await_instance_states(emulator, "a restarted instance", &instances, "running").await;
    emulator
        .ssm_sap(
            "/start-application-refresh",
            json!({"ApplicationId": APPLICATION}),
        )
        .await;
    let rows = settled_rows(emulator, "the refresh over a running instance").await;

    assert_eq!(
        rows.len(),
        3,
        "setup: expected one record per call made against the application, got {rows:?}"
    );
    let explaining = rows
        .iter()
        .filter(|row| reported(row, "StatusMessage").is_some())
        .count();
    assert_eq!(
        explaining, 1,
        "setup: expected exactly the record whose work was not carried out to explain \
         itself, got {rows:?}"
    );
    rows
}

/// Send one filtered listing and assert it reports EXACTLY the rows whose reported value
/// for `name` satisfies the filter — the rule, restated over what the unfiltered listing
/// showed, with a row that reports nothing for the member matching nothing.
async fn assert_selects(
    emulator: &WithEc2,
    rows: &[Value],
    name: &str,
    operator: &str,
    value: &str,
) -> BTreeSet<String> {
    let case = format!("{name} {operator} {value}");
    assert!(
        value.chars().count() <= FILTER_VALUE_MAX_LENGTH,
        "case {case:?}: the value must be inside the modelled bound of \
         {FILTER_VALUE_MAX_LENGTH} characters, got {}",
        value.chars().count()
    );

    let expected: BTreeSet<String> = rows
        .iter()
        .filter(|row| match reported(row, name) {
            None => false,
            Some(actual) => value.split(',').any(|wanted| match operator {
                "Equals" => actual == wanted,
                "GreaterThanOrEquals" => actual.as_str() >= wanted,
                "LessThanOrEquals" => actual.as_str() <= wanted,
                other => panic!("case {case:?}: unmodelled operator {other:?}"),
            }),
        })
        .map(|row| string_field(row, "Id"))
        .collect();

    let body = list_operations(
        emulator,
        vec![json!({"Name": name, "Value": value, "Operator": operator})],
    )
    .await;
    let selected = id_set(&listed(&body));
    assert_eq!(
        selected, expected,
        "case {case:?}: expected exactly the rows the filter selects, got {selected:?}"
    );
    selected
}

/// RULE: the crate's catalogue of filter names for this listing is exactly the set of
/// string-valued members of the shape the listing returns — nothing the model gives is
/// missing from it, and nothing it holds is absent from the model.
#[test]
fn the_catalogue_is_the_string_valued_members_of_the_reported_shape() {
    assert_eq!(
        OPERATION_FILTER_NAMES, STRING_VALUED_MEMBERS,
        "the catalogue must hold every string-valued member of the returned shape and \
         nothing else, spelled as the model spells them, got {OPERATION_FILTER_NAMES:?}"
    );
    let catalogue: BTreeSet<&str> = OPERATION_FILTER_NAMES.iter().copied().collect();
    for member in NON_STRING_MEMBERS {
        assert!(
            !catalogue.contains(member),
            "case {member:?}: a member that is not string-valued is not filterable, got \
             {catalogue:?}"
        );
    }
}

/// RULE: a filter on any string-valued member of the reported shape selects exactly the
/// rows whose reported value for it satisfies the filter, under every operator the model
/// declares — so a value a row shows selects that row, a value no row shows selects none,
/// and a row that reports nothing for the member is selected by no filter on it.
#[tokio::test]
async fn a_filter_selects_by_the_value_the_row_reports() {
    let emulator = WithEc2::new();
    let rows = mixed_rows(&emulator).await;

    // What the rows report for each member of the shape, read off the listing rather than
    // assumed, and over the members the MODEL gives rather than the catalogue the crate
    // admits. A value longer than the modelled `Filter$Value` bound cannot be carried
    // whole, so it is compared by as many of its leading characters as the bound admits.
    let mut values: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for member in STRING_VALUED_MEMBERS {
        values.insert(
            *member,
            rows.iter()
                .filter_map(|row| reported(row, member))
                .map(|value| value.chars().take(FILTER_VALUE_MAX_LENGTH).collect())
                .collect(),
        );
    }

    // The record whose work was not carried out reports prose longer than that bound, so
    // the clipped comparison below really is exercised on a value of this listing's own.
    let explanations = values
        .get("StatusMessage")
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        explanations.len(),
        1,
        "exactly one row explains its status, got {explanations:?}"
    );

    for member in STRING_VALUED_MEMBERS {
        let mut compared = values.get(member).cloned().unwrap_or_default();
        // Values none of the rows reports, pinning the comparison from outside the set on
        // both sides of it.
        compared.insert(UNREPORTED_VALUE.to_string());
        compared.insert(ABOVE_EVERY_VALUE.to_string());
        for value in &compared {
            // Read off the model's own enum, so an operator added to it is exercised here
            // instead of going untested.
            for operator in FILTER_OPERATOR_VALUES {
                assert_selects(&emulator, &rows, member, operator, value).await;
            }
        }

        // A value no row reports selects none, whatever the member.
        let selected = assert_selects(&emulator, &rows, member, "Equals", UNREPORTED_VALUE).await;
        assert!(
            selected.is_empty(),
            "case {member:?}: no row reports {UNREPORTED_VALUE:?}, got {selected:?}"
        );
    }

    // And the member only ONE row reports a value for selects that row alone, while the
    // rows that report nothing for it are selected by no filter on it.
    let explaining: BTreeSet<String> = rows
        .iter()
        .filter(|row| reported(row, "StatusMessage").is_some())
        .map(|row| string_field(row, "Id"))
        .collect();
    let selected = assert_selects(
        &emulator,
        &rows,
        "StatusMessage",
        "LessThanOrEquals",
        ABOVE_EVERY_VALUE,
    )
    .await;
    assert_eq!(
        selected, explaining,
        "a filter on a member selects the rows that report a value for it, got {selected:?}"
    );
}

/// RULE: a name the reported shape does not give as a string-valued member is refused as
/// `ValidationException` (HTTP 400) naming the catalogue the listing could have used.
#[tokio::test]
async fn a_name_outside_the_catalogue_is_refused() {
    let emulator = WithEc2::new();
    let instance = emulator.launch_running(1).await[0].clone();
    emulator
        .ssm_sap(
            "/register-application",
            registration(APPLICATION, &instance, &[]),
        )
        .await;
    let rows = settled_rows(&emulator, "the registration").await;
    let some_value = string_field(rows.first().expect("the registration filed a record"), "Status");

    // Rows: each non-string member of this shape, a member of another listing's shape,
    // every filterable member in the wrong case (filter names are case-sensitive, as
    // `Filter$Name`'s documentation states), and a name no shape of this service carries.
    let mut refused: Vec<String> = NON_STRING_MEMBERS.iter().map(|m| (*m).to_string()).collect();
    refused.push("ApplicationId".to_string());
    refused.push("NotAMember".to_string());
    for member in STRING_VALUED_MEMBERS {
        refused.push(member.to_lowercase());
    }

    let expected_catalogue = OPERATION_FILTER_NAMES.join(", ");
    for name in refused {
        let reply = emulator
            .reply(
                "/list-operations",
                json!({
                    "ApplicationId": APPLICATION,
                    "Filters": [{"Name": name, "Value": some_value, "Operator": "Equals"}],
                }),
            )
            .await;
        assert_eq!(
            reply.status, 400,
            "case {name:?}: expected 400, got {}: {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.code(),
            VALIDATION_EXCEPTION,
            "case {name:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
        );
        let actual = message(&reply);
        let expected = format!("Filter Name must be one of {expected_catalogue}, but was {name}");
        assert_eq!(
            actual, expected,
            "case {name:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
