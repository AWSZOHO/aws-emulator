// SPDX-License-Identifier: CC0-1.0

//! The two sides of a location's reported capacity: the always-on capacity it asked the
//! service to keep STANDING for it, and the elastic capacity it may hold beyond that.
//!
//! THE RULE (`smithy_query(query="shape", shape="LocationState")` for the members,
//! `shape="LocationConfiguration"` for the settings):
//!
//! * `AlwaysOnCapacity` and `RequestedCapacity` report the always-on capacity the location
//!   REQUESTED — "minimum streaming capacity which is allocated to you and is never released
//!   back to the service ... whether used or idle", or, where its configuration names no
//!   always-on capacity of its own, the bound it asks the service to hold for it instead
//!   ("the maximum capacity that the service can allocate for you"). The deprecated
//!   on-demand setting is not one of them: it asks for capacity the service "can allocate in
//!   response to stream requests, and then de-allocate when the session has terminated", so
//!   a location configured through it alone requests no always-on capacity.
//! * `OnDemandCapacity` reports the REST of the capacity the location may hold — "the
//!   streaming capacity that Amazon GameLift Streams can allocate in response to stream
//!   requests, and then de-allocate when the session has terminated" — whichever spelling of
//!   the elastic setting configured it: the bound "in favor of" which the member of this
//!   name is `@deprecated` on the input, or that deprecated member itself, which "cannot be
//!   used with `MaximumCapacity` or `TargetIdleCapacity` in the same location configuration"
//!   and so never stands beside it. A location whose whole capacity is the always-on floor
//!   it requested reports its documented default of 0 here ("Default is 0 when creating a
//!   stream group or adding a location").
//!
//! The rows span that class along the dimension the sibling suites do not: they differ in
//! WHAT is named beside a bound (nothing, an idle target, an always-on capacity below / at /
//! above it, the deprecated member) and in the values, from the published lower bound of the
//! `@range(min: 0)` on each member to one far above the usual. Each row writes out the
//! numbers the location must report, so the row states the rule rather than recomputing it,
//! and each row is checked on the configuration path that CREATES a group with it, on the
//! one that ADDS a location to a group with it, and on a read of the group once the clock
//! has provisioned the location — so a projection that answered from one call's request, or
//! that derived a member from the location's other capacity settings, diverges here.
//!
//! The row shape, the member list, the group reader and the assertion come from
//! [`crate::location_state_capacity_members`], so there is one harness for the rule rather
//! than a second copy of it. Every assertion reads a RESPONSE BODY and every wait polls for
//! the CONDITION the next call needs, never for a span.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_read_projection::stream_group_fully_active;
use crate::location_state_capacity_members::{assert_members, named_state, read_group, Row};
use crate::stream_group_capacity::group_with_locations;
use crate::stream_workflow::{call, emulator, ready_application, REGION};

/// One row per configuration shape, each naming the location [`REGION`] so the same row
/// serves the create path and the add path.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bound alone: reported as the always-on capacity requested",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 2}),
            reported: BTreeMap::from([("MaximumCapacity", 2), ("AlwaysOnCapacity", 2)]),
        },
        Row {
            case: "a bound of one alone",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 1}),
            reported: BTreeMap::from([("MaximumCapacity", 1), ("AlwaysOnCapacity", 1)]),
        },
        Row {
            case: "a bound at the published lower bound, alone",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 0}),
            reported: BTreeMap::new(),
        },
        Row {
            case: "a bound far above the usual one, alone",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 64}),
            reported: BTreeMap::from([("MaximumCapacity", 64), ("AlwaysOnCapacity", 64)]),
        },
        Row {
            case: "a bound with an idle target beside it: no on-demand setting to report",
            configuration: json!({
                "LocationName": REGION,
                "MaximumCapacity": 4,
                "TargetIdleCapacity": 1,
            }),
            reported: BTreeMap::from([
                ("MaximumCapacity", 4),
                ("TargetIdleCapacity", 1),
                ("AlwaysOnCapacity", 4),
            ]),
        },
        Row {
            case: "an idle target alone",
            configuration: json!({"LocationName": REGION, "TargetIdleCapacity": 2}),
            reported: BTreeMap::from([("TargetIdleCapacity", 2)]),
        },
        Row {
            case: "the deprecated member alone: no always-on capacity requested",
            configuration: json!({"LocationName": REGION, "OnDemandCapacity": 5}),
            reported: BTreeMap::from([("OnDemandCapacity", 5)]),
        },
        Row {
            case: "an always-on capacity under a bound: the rest of the bound is elastic",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 1,
                "MaximumCapacity": 4,
            }),
            reported: BTreeMap::from([
                ("AlwaysOnCapacity", 1),
                ("OnDemandCapacity", 3),
                ("MaximumCapacity", 4),
            ]),
        },
        Row {
            case: "an always-on capacity at the bound beside it",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 4,
                "MaximumCapacity": 4,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 4), ("MaximumCapacity", 4)]),
        },
        Row {
            case: "an always-on capacity above the bound beside it",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 5,
                "MaximumCapacity": 4,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 5), ("MaximumCapacity", 4)]),
        },
        Row {
            case: "an always-on capacity at the published lower bound, under a bound",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 0,
                "MaximumCapacity": 4,
            }),
            reported: BTreeMap::from([("OnDemandCapacity", 4), ("MaximumCapacity", 4)]),
        },
        Row {
            case: "the deprecated member beside an always-on capacity",
            configuration: json!({
                "LocationName": REGION,
                "AlwaysOnCapacity": 2,
                "OnDemandCapacity": 5,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 2), ("OnDemandCapacity", 5)]),
        },
        Row {
            case: "no capacity setting at all",
            configuration: json!({"LocationName": REGION}),
            reported: BTreeMap::new(),
        },
    ]
}

/// The reported state of [`REGION`] in `body`'s `LocationStates`.
fn state_of(body: &Value, case: &str) -> Value {
    named_state(&body["LocationStates"], REGION, case)
}

/// `RequestedCapacity` is the same number the location reports as its `AlwaysOnCapacity` —
/// "the always-on capacity that you most recently requested for a stream group" — which
/// [`assert_members`] does not cover, so every read checks it here beside the four settings.
fn assert_requested(state: &Value, row: &Row, read: &str) {
    let wanted = row.reported.get("AlwaysOnCapacity").copied().unwrap_or(0);
    assert_eq!(
        state["RequestedCapacity"].as_i64(),
        Some(wanted),
        "case {:?} ({read}): expected RequestedCapacity {wanted}, got {state}",
        row.case
    );
}

/// Every row, as the location of a group the row's configuration CREATES, read back once
/// the clock has provisioned it.
#[tokio::test]
async fn a_created_location_reports_its_requested_and_on_demand_capacity() {
    let router = emulator();
    let (_, app_arn) = ready_application(&router, "standing-created-app").await;

    for (index, row) in rows().iter().enumerate() {
        // `Description` is modelled `pattern ^[a-zA-Z0-9-_.!+@/][a-zA-Z0-9-_.!+@/ ]*$`, so
        // the row's index names the group rather than its prose label.
        let (group_id, _, created) = group_with_locations(
            &router,
            &format!("standing-created-{index}"),
            &app_arn,
            std::slice::from_ref(&row.configuration),
        )
        .await;
        assert_members(&state_of(&created, row.case), row, "the create reply");
        assert_requested(&state_of(&created, row.case), row, "the create reply");

        let active = stream_group_fully_active(&router, &group_id, row.case).await;
        assert_members(&state_of(&active, row.case), row, "a read once ACTIVE");
        assert_requested(&state_of(&active, row.case), row, "a read once ACTIVE");

        // A read reports the configuration, it does not change it.
        let again = read_group(&router, &group_id, row.case).await;
        assert_members(&state_of(&again, row.case), row, "a second read");
    }
}

/// Every row again, this time as a location ADDED to a group that already serves another
/// location: the same configuration reports the same capacities whichever call configured it.
#[tokio::test]
async fn an_added_location_reports_its_requested_and_on_demand_capacity() {
    let router = emulator();
    let (_, app_arn) = ready_application(&router, "standing-added-app").await;

    for (index, row) in rows().iter().enumerate() {
        // The group is created in another location, so the row's location is the one this
        // call adds: "To add a new location and specify its capacity, call
        // AddStreamGroupLocations."
        let (group_id, _, _) = group_with_locations(
            &router,
            &format!("standing-added-{index}"),
            &app_arn,
            &[json!({"LocationName": "us-east-1", "AlwaysOnCapacity": 1})],
        )
        .await;
        stream_group_fully_active(&router, &group_id, row.case).await;

        let (status, added) = call(
            &router,
            "POST",
            &format!("/streamgroups/{group_id}/locations"),
            Some(json!({"LocationConfigurations": [row.configuration.clone()]})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected AddStreamGroupLocations 200, got {status} {added}",
            row.case
        );
        let joined = named_state(&added["Locations"], REGION, row.case);
        assert_members(&joined, row, "the add reply");
        assert_requested(&joined, row, "the add reply");

        let active = stream_group_fully_active(&router, &group_id, row.case).await;
        assert_members(&state_of(&active, row.case), row, "a read once ACTIVE");
        assert_requested(&state_of(&active, row.case), row, "a read once ACTIVE");
    }
}
