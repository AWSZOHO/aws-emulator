// SPDX-License-Identifier: CC0-1.0

//! Which capacity member of a reported `LocationState` carries which setting.
//!
//! THE RULE (`smithy_query(query="shape", shape="LocationState")` for the members,
//! `shape="LocationConfiguration"` for the settings): `TargetIdleCapacity` and
//! `MaximumCapacity` each report the stored setting of their own name, at the service's
//! default of 0 for one the configuration did not carry ("Default is 0 when creating a
//! stream group or adding a location", `LocationConfiguration::OnDemandCapacity`), and the
//! always-on/on-demand pair SPLITS the capacity the location may hold. `AlwaysOnCapacity`
//! is the capacity the location REQUESTED — "minimum streaming capacity which is allocated
//! to you and is never released back to the service": the always-on setting its
//! configuration names, or, where it names none, the bound it asks the service to hold for
//! it instead ("the maximum capacity that the service can allocate for you"), which recorded
//! behaviour confirms a location configured through `MaximumCapacity` alone reports there.
//! `OnDemandCapacity` is the REST of what the location may hold — "the streaming capacity
//! that Amazon GameLift Streams can allocate in response to stream requests, and then
//! de-allocate when the session has terminated" — whichever spelling of the elastic setting
//! configured it: the bound that deprecates the member of this name, or that deprecated
//! member itself, which "cannot be used with `MaximumCapacity` or `TargetIdleCapacity` in
//! the same location configuration" and so never stands beside it. A location whose whole
//! capacity is its always-on floor reports the documented default of 0 there.
//!
//! The rows span that class: each capacity setting alone, each of the pairs a configuration
//! may carry, an always-on capacity below, equal to and above the bound beside it, the
//! published lower bound of the `@range(min: 0)` on each member, and a value far above it.
//! Each row writes out the number every member must report, so the row pins the rule rather
//! than recomputing it.
//!
//! Every assertion reads a RESPONSE BODY, and the group is read back through
//! `GetStreamGroup` once the clock has provisioned its location, so a create that answered
//! 2xx without persisting the configuration fails here.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_read_projection::stream_group_fully_active;
use super::stream_group_capacity::group_with_locations;
use super::stream_workflow::{call, emulator, ready_application, REGION};

/// Every capacity member a reported `LocationState` carries a number in.
///
/// `pub(crate)` with the row shape and the readers below so a sibling suite checks the same
/// members through this one harness instead of growing a second copy of it.
pub(crate) const REPORTED_MEMBERS: [&str; 4] = [
    "AlwaysOnCapacity",
    "OnDemandCapacity",
    "TargetIdleCapacity",
    "MaximumCapacity",
];

/// One row: the location configuration the group is created with, and the number each
/// member of its reported state must carry.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    pub(crate) configuration: Value,
    pub(crate) reported: BTreeMap<&'static str, i64>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the maximum alone: reported as the always-on capacity requested",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 2}),
            reported: BTreeMap::from([("MaximumCapacity", 2), ("AlwaysOnCapacity", 2)]),
        },
        Row {
            case: "a maximum far above the usual one, named alone",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 97}),
            reported: BTreeMap::from([("MaximumCapacity", 97), ("AlwaysOnCapacity", 97)]),
        },
        Row {
            case: "the deprecated member alone: no always-on capacity requested",
            configuration: json!({"LocationName": REGION, "OnDemandCapacity": 3}),
            reported: BTreeMap::from([("OnDemandCapacity", 3)]),
        },
        Row {
            case: "always-on capacity alone: no elastic setting at all",
            configuration: json!({"LocationName": REGION, "AlwaysOnCapacity": 4}),
            reported: BTreeMap::from([("AlwaysOnCapacity", 4)]),
        },
        Row {
            case: "an always-on capacity under a maximum: the rest of it is elastic",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 1,
                "MaximumCapacity": 6,
            }),
            reported: BTreeMap::from([
                ("AlwaysOnCapacity", 1),
                ("OnDemandCapacity", 5),
                ("MaximumCapacity", 6),
            ]),
        },
        Row {
            case: "an always-on capacity that reaches the maximum beside it",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 2,
                "MaximumCapacity": 2,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 2), ("MaximumCapacity", 2)]),
        },
        Row {
            case: "an always-on capacity above the maximum beside it",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 6,
                "MaximumCapacity": 2,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 6), ("MaximumCapacity", 2)]),
        },
        Row {
            case: "the deprecated member over an always-on capacity",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 1,
                "OnDemandCapacity": 6,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 1), ("OnDemandCapacity", 6)]),
        },
        Row {
            case: "a maximum with a target idle level: no on-demand setting to report",
            configuration: json!({
                "LocationName": REGION,
                "MaximumCapacity": 5,
                "TargetIdleCapacity": 1,
            }),
            reported: BTreeMap::from([
                ("MaximumCapacity", 5),
                ("TargetIdleCapacity", 1),
                ("AlwaysOnCapacity", 5),
            ]),
        },
        Row {
            case: "the published lower bound on the maximum, beside an always-on capacity",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 2,
                "MaximumCapacity": 0,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 2), ("MaximumCapacity", 0)]),
        },
        Row {
            case: "the published lower bound on the deprecated member, beside an always-on one",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 2,
                "OnDemandCapacity": 0,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 2), ("OnDemandCapacity", 0)]),
        },
    ]
}

/// The location a row configures.
///
/// `pub(crate)` beside the row shape, so a sibling suite reads a row's location through
/// this one accessor.
pub(crate) fn name_of(row: &Row) -> &str {
    row.configuration["LocationName"]
        .as_str()
        .expect("every row names its location")
}

/// `GetStreamGroup`, asserted 200, so every suite that reads a group back reaches it
/// through one reader.
pub(crate) async fn read_group(
    router: &MultiServiceRouter,
    group_id: &str,
    case: &str,
) -> Value {
    let (status, body) = call(router, "GET", &format!("/streamgroups/{group_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetStreamGroup 200, got {status} {body}"
    );
    body
}

/// The entry named `name` of a `LocationState`-shaped list — `LocationStates` on a stream
/// group, `Locations` on the response of a call that adds some.
pub(crate) fn named_state(states: &Value, name: &str, case: &str) -> Value {
    states
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: not a list of location states: {states}"))
        .iter()
        .find(|state| state["LocationName"] == json!(name))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no state for {name} in {states}"))
}

/// The `LocationStates` entry for [`REGION`].
fn location_state(group: &Value, case: &str) -> Value {
    named_state(&group["LocationStates"], REGION, case)
}

/// The always-on capacity a `LocationConfiguration` REQUESTS, which the location reports as
/// both its `AlwaysOnCapacity` and its `RequestedCapacity`: the always-on setting it names,
/// or, where it names none, the bound it asks the service to hold for it instead. The
/// deprecated on-demand setting is not one of them — it asks for capacity the service
/// "can allocate in response to stream requests, and then de-allocate when the session has
/// terminated" — and is reported on the member of its own name.
///
/// `pub(crate)` so a suite that WALKS a location's settings (one update, or one added
/// location, at a time) reads the rule through this one helper instead of a second copy of
/// it. A suite that PINS the rule writes the numbers out row by row instead — see
/// `location_state_standing_capacity`.
pub(crate) fn requested_of(always_on: Option<i64>, maximum: Option<i64>) -> i64 {
    always_on.or(maximum).unwrap_or(0).max(0)
}

/// The ON-DEMAND capacity a `LocationConfiguration` leaves the service to allocate "in
/// response to stream requests, and then de-allocate when the session has terminated": the
/// capacity the location may hold — its always-on floor plus the elastic capacity it names,
/// and never less than the bound it names — beyond the always-on capacity it requests
/// ([`requested_of`]).
///
/// `pub(crate)` beside [`requested_of`], so a suite that WALKS a location's settings reads
/// the rule through this one helper instead of a second copy of it; a suite that PINS the
/// rule writes the numbers out row by row instead.
pub(crate) fn on_demand_of(
    always_on: Option<i64>,
    on_demand: Option<i64>,
    maximum: Option<i64>,
) -> i64 {
    let may_hold = (always_on.unwrap_or(0).max(0) + on_demand.unwrap_or(0).max(0))
        .max(maximum.unwrap_or(0).max(0));
    (may_hold - requested_of(always_on, maximum)).max(0)
}

/// Assert every capacity member of `state` carries the number the row expects, which is 0
/// for a member the row names no value for.
pub(crate) fn assert_members(state: &Value, row: &Row, read: &str) {
    for member in REPORTED_MEMBERS {
        let wanted = row.reported.get(member).copied().unwrap_or(0);
        assert_eq!(
            state[member].as_i64(),
            Some(wanted),
            "case {:?} ({read}): expected {member} {wanted}, got {state}",
            row.case
        );
    }
}

#[tokio::test]
async fn each_capacity_member_reports_the_setting_of_its_own_name() {
    let router = emulator();
    let (_, app_arn) = ready_application(&router, "member-capacity-app").await;

    for (index, row) in rows().iter().enumerate() {
        // `Description` is modelled `pattern ^[a-zA-Z0-9-_.!+@/][a-zA-Z0-9-_.!+@/ ]*$`, so
        // the row's index names the group rather than its prose label.
        let (group_id, _, created) = group_with_locations(
            &router,
            &format!("member-capacity-{index}"),
            &app_arn,
            std::slice::from_ref(&row.configuration),
        )
        .await;
        assert_members(&location_state(&created, row.case), row, "the create");

        // The clock provisions the location one transition later; the read then reports the
        // same members out of the store. Polled for that CONDITION, never for a span.
        let group = stream_group_fully_active(&router, &group_id, row.case).await;
        assert_members(&location_state(&group, row.case), row, "GetStreamGroup");

        // And one more read reports them unchanged: a read reports the configuration, it
        // does not consume it.
        let again = read_group(&router, &group_id, row.case).await;
        assert_members(&location_state(&again, row.case), row, "the second read");
    }
}
