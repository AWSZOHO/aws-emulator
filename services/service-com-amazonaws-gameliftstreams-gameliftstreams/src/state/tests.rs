// SPDX-License-Identifier: CC0-1.0

//! What a stream group reports as one location's capacity, per configuration shape.

use super::*;

/// One location configuration, and the capacity members the reported `LocationState`
/// must carry for it — written out, so a row states the rule rather than recomputing it.
struct Reported {
    case: &'static str,
    /// The settings the configuration NAMES; `None` is a setting it does not name.
    always_on: Option<i32>,
    on_demand: Option<i32>,
    target_idle: Option<i32>,
    maximum: Option<i32>,
    /// `AlwaysOnCapacity`, which the location also reports as its `RequestedCapacity`.
    reported_always_on: i32,
    /// `OnDemandCapacity`.
    reported_on_demand: i32,
}

/// A group holding one `ACTIVE` location and nothing else, so the reported state is the
/// projection of the location's configuration alone.
fn group_holding(slot: &LocationSlot) -> StreamGroup {
    StreamGroup {
        id: "sg-1AB2C3De4".to_string(),
        arn: "arn:aws:gameliftstreams:us-west-2:000000000000:streamgroup/sg-1AB2C3De4".to_string(),
        description: "capacity-report".to_string(),
        stream_class: "gen5n_ultra".to_string(),
        default_application: None,
        locations: vec![slot.clone()],
        status: STREAM_GROUP_ACTIVE.to_string(),
        status_reason: None,
        associated_applications: Vec::new(),
        sessions: HashMap::new(),
        tags: HashMap::new(),
        created_at: SystemTime::UNIX_EPOCH,
        last_updated_at: SystemTime::UNIX_EPOCH,
        expires_at: SystemTime::UNIX_EPOCH,
        status_due_at: None,
    }
}

/// RULE: every capacity member of a reported `LocationState` carries the stored setting of
/// its own name, at the service's default of 0 for one the configuration did not name —
/// `OnDemandCapacity` included, since that input member is the deprecated spelling of the
/// elastic capacity and "cannot be used with `MaximumCapacity` or `TargetIdleCapacity` in
/// the same location configuration", so it is echoed and never derived from the members it
/// may not stand beside. `AlwaysOnCapacity` is the one member reported from the capacity
/// the location REQUESTED: its always-on setting, or, where it names none, the bound it
/// asked the service to hold for it instead.
///
/// The rows differ along what the rule generalises over: WHICH settings a configuration
/// names (each setting alone, each pair one configuration may carry, every member at once,
/// and none at all), whether a named always-on capacity sits below, at or above the bound
/// beside it, and the values — the published lower bound of the `@range(min: 0)` on each
/// member, the value the recorded lifecycle configures, and one far above it.
#[test]
fn every_capacity_member_reports_the_setting_of_its_own_name() {
    let rows = [
        Reported {
            case: "a bound alone",
            always_on: None,
            on_demand: None,
            target_idle: None,
            maximum: Some(2),
            reported_always_on: 2,
            reported_on_demand: 0,
        },
        Reported {
            case: "a bound far above the usual one, alone",
            always_on: None,
            on_demand: None,
            target_idle: None,
            maximum: Some(64),
            reported_always_on: 64,
            reported_on_demand: 0,
        },
        Reported {
            case: "a bound at the published lower bound, alone",
            always_on: None,
            on_demand: None,
            target_idle: None,
            maximum: Some(0),
            reported_always_on: 0,
            reported_on_demand: 0,
        },
        Reported {
            case: "a bound with an idle target beside it",
            always_on: None,
            on_demand: None,
            target_idle: Some(1),
            maximum: Some(4),
            reported_always_on: 4,
            reported_on_demand: 0,
        },
        Reported {
            case: "an idle target alone",
            always_on: None,
            on_demand: None,
            target_idle: Some(2),
            maximum: None,
            reported_always_on: 0,
            reported_on_demand: 0,
        },
        Reported {
            case: "the deprecated on-demand setting alone",
            always_on: None,
            on_demand: Some(5),
            target_idle: None,
            maximum: None,
            reported_always_on: 0,
            reported_on_demand: 5,
        },
        Reported {
            case: "the deprecated on-demand setting at the published lower bound, alone",
            always_on: None,
            on_demand: Some(0),
            target_idle: None,
            maximum: None,
            reported_always_on: 0,
            reported_on_demand: 0,
        },
        Reported {
            case: "an always-on capacity alone",
            always_on: Some(4),
            on_demand: None,
            target_idle: None,
            maximum: None,
            reported_always_on: 4,
            reported_on_demand: 0,
        },
        Reported {
            case: "an always-on capacity under a bound",
            always_on: Some(1),
            on_demand: None,
            target_idle: None,
            maximum: Some(4),
            reported_always_on: 1,
            reported_on_demand: 0,
        },
        Reported {
            case: "an always-on capacity at the bound beside it",
            always_on: Some(4),
            on_demand: None,
            target_idle: None,
            maximum: Some(4),
            reported_always_on: 4,
            reported_on_demand: 0,
        },
        Reported {
            case: "an always-on capacity above the bound beside it",
            always_on: Some(5),
            on_demand: None,
            target_idle: None,
            maximum: Some(4),
            reported_always_on: 5,
            reported_on_demand: 0,
        },
        Reported {
            case: "an always-on capacity at the published lower bound, under a bound",
            always_on: Some(0),
            on_demand: None,
            target_idle: None,
            maximum: Some(4),
            reported_always_on: 0,
            reported_on_demand: 0,
        },
        Reported {
            case: "the deprecated on-demand setting over an always-on capacity",
            always_on: Some(2),
            on_demand: Some(5),
            target_idle: None,
            maximum: None,
            reported_always_on: 2,
            reported_on_demand: 5,
        },
        Reported {
            case: "an always-on capacity with an idle target beside it",
            always_on: Some(3),
            on_demand: None,
            target_idle: Some(1),
            maximum: None,
            reported_always_on: 3,
            reported_on_demand: 0,
        },
        Reported {
            case: "every member at the published lower bound",
            always_on: Some(0),
            on_demand: Some(0),
            target_idle: Some(0),
            maximum: Some(0),
            reported_always_on: 0,
            reported_on_demand: 0,
        },
        Reported {
            case: "no capacity setting at all",
            always_on: None,
            on_demand: None,
            target_idle: None,
            maximum: None,
            reported_always_on: 0,
            reported_on_demand: 0,
        },
    ];

    for row in rows {
        let mut slot = LocationSlot::activating(
            LocationConfiguration {
                location_name: "us-west-2".to_string(),
                always_on_capacity: row.always_on,
                on_demand_capacity: row.on_demand,
                target_idle_capacity: row.target_idle,
                maximum_capacity: row.maximum,
                vpc_transit_configuration: None,
            },
            SystemTime::UNIX_EPOCH,
        );
        // The clock has provisioned the location, so the report is of a settled one.
        slot.status = LOCATION_ACTIVE.to_string();
        slot.status_due_at = None;
        let state = group_holding(&slot).location_state(&slot);

        for (member, wanted, got) in [
            ("AlwaysOnCapacity", row.reported_always_on, state.always_on_capacity),
            ("OnDemandCapacity", row.reported_on_demand, state.on_demand_capacity),
            (
                "TargetIdleCapacity",
                row.target_idle.unwrap_or(0),
                state.target_idle_capacity,
            ),
            (
                "MaximumCapacity",
                row.maximum.unwrap_or(0),
                state.maximum_capacity,
            ),
            (
                "RequestedCapacity",
                row.reported_always_on,
                state.requested_capacity,
            ),
        ] {
            assert_eq!(
                got,
                Some(wanted),
                "case {:?}: expected {member} {wanted}, got {got:?} in {state:?}",
                row.case
            );
        }
    }
}
