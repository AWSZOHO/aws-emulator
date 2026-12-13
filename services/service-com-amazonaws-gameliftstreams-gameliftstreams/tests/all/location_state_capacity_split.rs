// SPDX-License-Identifier: CC0-1.0

//! How a location's reported capacity SPLITS between the capacity that stands for it and
//! the capacity that comes and goes.
//!
//! THE RULE (`smithy_query(query="shape", shape="LocationState")` for the members,
//! `shape="LocationConfiguration"` for the settings): the capacity a location may hold is
//! reported as two numbers that add up to it. `AlwaysOnCapacity` is the always-on capacity
//! it REQUESTED — "minimum streaming capacity which is allocated to you and is never
//! released back to the service", or, where its configuration names no always-on capacity of
//! its own, the bound it asks the service to hold for it instead ("the maximum capacity that
//! the service can allocate for you") — and `OnDemandCapacity` is everything else it may
//! hold: "the streaming capacity that Amazon GameLift Streams can allocate in response to
//! stream requests, and then de-allocate when the session has terminated". The elastic side
//! is the same capacity whichever of its two spellings the configuration names it under —
//! the bound, or the member of that name which is `@deprecated` "in favor of explicit
//! MaximumCapacity values" and "cannot be used with `MaximumCapacity` or
//! `TargetIdleCapacity` in the same location configuration" — and a location whose whole
//! capacity stands reports the documented default of 0 for it ("Default is 0 when creating a
//! stream group or adding a location"). `TargetIdleCapacity` and `MaximumCapacity` keep
//! reporting the stored setting of their own name.
//!
//! The rows span that class along the dimension the sibling suites do not: the always-on
//! floor sitting BELOW the bound over it, so the two sides of the split are both non-zero —
//! at the published lower bound of the `@range(min: 0)` on the floor, one above it, and a
//! bound far above the usual one — beside the shapes where one side takes everything (a
//! bound alone, a floor that reaches or passes its bound, every member at the published
//! lower bound) and the deprecated spelling of the elastic side. Each row writes out the
//! numbers the location must report, so the row pins the rule rather than recomputing it,
//! and each row also pins the invariant: the two reported numbers add up to the capacity
//! the configuration says the location may hold.
//!
//! Every row is checked on the create reply, on a read once the clock has provisioned the
//! location, and after an `UpdateStreamGroup` that moves the floor alone — so a projection
//! that answered from the create request, that read the setting of the wrong name, or that
//! lost the split once the stored configuration moved, diverges here. Every assertion reads
//! a RESPONSE BODY and every wait polls for the CONDITION the next call needs, never for a
//! span.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_read_projection::stream_group_fully_active;
use crate::location_state_capacity_members::{assert_members, named_state, read_group, Row};
use crate::stream_group_capacity::group_with_locations;
use crate::stream_workflow::{call, emulator, ready_application, REGION};

/// One configuration, the capacity it says the location may hold, the members the location
/// must report for it, and the always-on/on-demand pair it must report once the floor has
/// been moved to one by an update.
struct Split {
    row: Row,
    /// `AlwaysOnCapacity` + `OnDemandCapacity`: the capacity the location may hold.
    may_hold: i64,
    /// (`AlwaysOnCapacity`, `OnDemandCapacity`) after an update naming `AlwaysOnCapacity` 1.
    floor_of_one: (i64, i64),
}

fn splits() -> Vec<Split> {
    vec![
        Split {
            row: Row {
                case: "a floor at the published lower bound under a bound, with an idle target",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 0,
                    "TargetIdleCapacity": 1,
                    "MaximumCapacity": 2,
                }),
                reported: BTreeMap::from([
                    ("OnDemandCapacity", 2),
                    ("TargetIdleCapacity", 1),
                    ("MaximumCapacity", 2),
                ]),
            },
            may_hold: 2,
            floor_of_one: (1, 1),
        },
        Split {
            row: Row {
                case: "a floor at the published lower bound under a bound",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 0,
                    "MaximumCapacity": 6,
                }),
                reported: BTreeMap::from([("OnDemandCapacity", 6), ("MaximumCapacity", 6)]),
            },
            may_hold: 6,
            floor_of_one: (1, 5),
        },
        Split {
            row: Row {
                case: "a bound alone: the whole bound is the capacity requested",
                configuration: json!({"LocationName": REGION, "MaximumCapacity": 6}),
                reported: BTreeMap::from([("AlwaysOnCapacity", 6), ("MaximumCapacity", 6)]),
            },
            may_hold: 6,
            floor_of_one: (1, 5),
        },
        Split {
            row: Row {
                case: "a floor under the bound over it",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 2,
                    "MaximumCapacity": 6,
                }),
                reported: BTreeMap::from([
                    ("AlwaysOnCapacity", 2),
                    ("OnDemandCapacity", 4),
                    ("MaximumCapacity", 6),
                ]),
            },
            may_hold: 6,
            floor_of_one: (1, 5),
        },
        Split {
            row: Row {
                case: "a floor under a bound far above the usual one",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 1,
                    "MaximumCapacity": 97,
                }),
                reported: BTreeMap::from([
                    ("AlwaysOnCapacity", 1),
                    ("OnDemandCapacity", 96),
                    ("MaximumCapacity", 97),
                ]),
            },
            may_hold: 97,
            floor_of_one: (1, 96),
        },
        Split {
            row: Row {
                case: "the deprecated spelling of the elastic side, over a floor",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 2,
                    "OnDemandCapacity": 6,
                }),
                reported: BTreeMap::from([("AlwaysOnCapacity", 2), ("OnDemandCapacity", 6)]),
            },
            may_hold: 8,
            floor_of_one: (1, 6),
        },
        Split {
            row: Row {
                case: "the deprecated spelling alone: no capacity stands",
                configuration: json!({"LocationName": REGION, "OnDemandCapacity": 6}),
                reported: BTreeMap::from([("OnDemandCapacity", 6)]),
            },
            may_hold: 6,
            floor_of_one: (1, 6),
        },
        Split {
            row: Row {
                case: "a floor that reaches the bound over it: nothing is elastic",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 4,
                    "MaximumCapacity": 4,
                }),
                reported: BTreeMap::from([("AlwaysOnCapacity", 4), ("MaximumCapacity", 4)]),
            },
            may_hold: 4,
            floor_of_one: (1, 3),
        },
        Split {
            row: Row {
                case: "a floor above the bound beside it: nothing is elastic",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 6,
                    "MaximumCapacity": 2,
                }),
                reported: BTreeMap::from([("AlwaysOnCapacity", 6), ("MaximumCapacity", 2)]),
            },
            may_hold: 6,
            floor_of_one: (1, 1),
        },
        Split {
            row: Row {
                case: "every member at the published lower bound",
                configuration: json!({
                    "LocationName": REGION,
                    "AlwaysOnCapacity": 0,
                    "TargetIdleCapacity": 0,
                    "MaximumCapacity": 0,
                }),
                reported: BTreeMap::new(),
            },
            may_hold: 0,
            floor_of_one: (1, 0),
        },
    ]
}

/// The reported state of [`REGION`] in `body`.
fn state_of(body: &Value, case: &str) -> Value {
    named_state(&body["LocationStates"], REGION, case)
}

/// One reported capacity member, as a number.
fn number(state: &Value, member: &str, case: &str) -> i64 {
    state[member]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: {member} must be a number, got {state}"))
}

/// Assert the split: the pair adds up to the capacity the location may hold, and the
/// always-on side is also what the location reports as the capacity it most recently
/// requested ("the always-on capacity that you most recently requested for a stream group").
fn assert_split(state: &Value, may_hold: i64, case: &str, read: &str) {
    let always_on = number(state, "AlwaysOnCapacity", case);
    let on_demand = number(state, "OnDemandCapacity", case);
    assert_eq!(
        always_on + on_demand,
        may_hold,
        "case {case:?} ({read}): the capacity that stands ({always_on}) and the capacity \
         that comes and goes ({on_demand}) must add up to the {may_hold} the location may \
         hold, got {state}"
    );
    assert_eq!(
        number(state, "RequestedCapacity", case),
        always_on,
        "case {case:?} ({read}): RequestedCapacity is the always-on capacity the location \
         requested, got {state}"
    );
}

#[tokio::test]
async fn a_location_splits_the_capacity_it_may_hold_between_standing_and_elastic() {
    let router = emulator();
    let (_, app_arn) = ready_application(&router, "capacity-split-app").await;

    for (index, split) in splits().iter().enumerate() {
        let Split {
            row,
            may_hold,
            floor_of_one,
        } = split;
        // `Description` is modelled `pattern ^[a-zA-Z0-9-_.!+@/][a-zA-Z0-9-_.!+@/ ]*$`, so
        // the row's index names the group rather than its prose label.
        let (group_id, _, created) = group_with_locations(
            &router,
            &format!("capacity-split-{index}"),
            &app_arn,
            std::slice::from_ref(&row.configuration),
        )
        .await;
        assert_members(&state_of(&created, row.case), row, "the create reply");
        assert_split(&state_of(&created, row.case), *may_hold, row.case, "the create reply");

        // The clock provisions the location one transition later, and the split is the
        // same projection of the same stored configuration. Polled for that CONDITION.
        let active = stream_group_fully_active(&router, &group_id, row.case).await;
        assert_members(&state_of(&active, row.case), row, "a read once ACTIVE");
        assert_split(&state_of(&active, row.case), *may_hold, row.case, "a read once ACTIVE");

        // And a read reports it, it does not consume it.
        let again = read_group(&router, &group_id, row.case).await;
        assert_members(&state_of(&again, row.case), row, "a second read");

        // "You can change ... the requested capacity of a stream group per location": an
        // update naming the floor alone moves the floor, and the elastic side is whatever
        // the location may still hold above it.
        let (status, updated) = call(
            &router,
            "PATCH",
            &format!("/streamgroups/{group_id}"),
            Some(json!({
                "LocationConfigurations": [{"LocationName": REGION, "AlwaysOnCapacity": 1}],
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected UpdateStreamGroup 200, got {status} {updated}",
            row.case
        );
        let (always_on, on_demand) = *floor_of_one;
        for body in [&updated, &read_group(&router, &group_id, row.case).await] {
            let state = state_of(body, row.case);
            for (member, wanted) in [
                ("AlwaysOnCapacity", always_on),
                ("OnDemandCapacity", on_demand),
            ] {
                assert_eq!(
                    number(&state, member, row.case),
                    wanted,
                    "case {:?} (the floor moved to 1): expected {member} {wanted}, got {state}",
                    row.case
                );
            }
            assert_split(
                &state,
                always_on + on_demand,
                row.case,
                "the floor moved to 1",
            );
        }
    }
}
