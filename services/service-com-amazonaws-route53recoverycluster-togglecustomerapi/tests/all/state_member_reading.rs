// SPDX-License-Identifier: CC0-1.0

//! The reading of a `RoutingControlState` member, driven through BOTH operations that carry
//! one: `UpdateRoutingControlState` (the member of its own input) and
//! `UpdateRoutingControlStates` (the member of a batch entry).
//!
//! Taking that member's value into the switch this service stores is ONE step of this API,
//! so the two operations cannot read one value set two ways: the same value asked of either
//! of them leaves the same state behind and is refused in the same class. The values are a
//! TABLE — every value the model's own `RoutingControlState` enum declares, plus values
//! outside it that differ in form — and not one recorded request.

use serde_json::{json, Value};
use service_com_amazonaws_route53recoverycluster_togglecustomerapi::ops::types::ROUTING_CONTROL_STATE_VALUES;

use super::common::{call, emulator, error_code, fleet, get_state};

/// One request carrying `state` for `routing_control_arn`, as `operation` states it: the
/// single update as the members of its own input, the batch update as a one-entry entry
/// list. The two bodies are the two places this model carries a `RoutingControlState`.
fn asking(operation: &str, routing_control_arn: &str, state: &str) -> Value {
    if operation == "UpdateRoutingControlState" {
        json!({ "RoutingControlArn": routing_control_arn, "RoutingControlState": state })
    } else {
        json!({ "UpdateRoutingControlStateEntries": [
            { "RoutingControlArn": routing_control_arn, "RoutingControlState": state }
        ]})
    }
}

/// What one operation answered one row of the value table with: the row, the HTTP status,
/// the modelled error class (`""` for a request that committed) and the state the control
/// was left in.
type Answer = (String, u16, String, Value);

/// RULE: the value a request's `RoutingControlState` member carries is read into the stored
/// switch exactly when the model declares that value, and a value outside the declared set
/// is refused with `ValidationException` (HTTP 400) and leaves the switch where it was — the
/// same reading and the same answer whichever operation carried the member.
///
/// The rows are every value of the modelled enum (walked twice, so a control is also set to
/// the state it is already in) and values outside it differing in form: wrong case, a prefix
/// or a suffix of a declared value, surrounding space, empty and an unrelated word. Each row
/// is asked of BOTH operations, over its own fleet, and the two transcripts must agree.
#[tokio::test]
async fn both_update_operations_read_a_state_member_the_same_way() {
    // (case, the value the member carries, the state it must leave behind — `None` for a
    // value outside the declared set, which leaves the state it found).
    let mut rows: Vec<(String, String, Option<Value>)> = Vec::new();
    for value in ROUTING_CONTROL_STATE_VALUES
        .iter()
        .chain(ROUTING_CONTROL_STATE_VALUES.iter())
    {
        rows.push((
            format!("the declared value {value:?}"),
            (*value).to_string(),
            Some(json!(value)),
        ));
    }
    for bogus in [
        "ON", "on", "OFF", "off", "Offline", "On ", " Off", "Of", "", "Unknown",
    ] {
        rows.push((
            format!("the value {bogus:?}, outside the declared set"),
            bogus.to_string(),
            None,
        ));
    }

    // What each operation answered, row by row: (the row, the status, the modelled error
    // class — `""` for a request that committed — and the state the control was left in).
    // Each operation runs over its OWN fleet, so both are asked the same values from the
    // same start state.
    let mut transcripts: Vec<(&str, Vec<Answer>)> = Vec::new();

    for operation in ["UpdateRoutingControlState", "UpdateRoutingControlStates"] {
        let router = emulator();
        let fleet = fleet(&router).await;
        let arn = fleet.arns().first().expect("the fleet has controls").clone();

        let mut answered = Vec::new();
        for (row, value, expected) in &rows {
            let case = format!("{operation}: {row}");
            let before = get_state(&router, &arn).await["RoutingControlState"].clone();
            let (status, body) = call(&router, operation, &asking(operation, &arn, value)).await;
            let stored = get_state(&router, &arn).await["RoutingControlState"].clone();

            match expected {
                Some(asked_for) => {
                    assert_eq!(
                        (status, body.clone()),
                        (200, json!({})),
                        "case {case}: expected 200 and the empty output shape, got {status} \
                         with {body}"
                    );
                    assert_eq!(
                        &stored, asked_for,
                        "case {case}: the switch must be left at {asked_for:?}, got {stored:?}"
                    );
                }
                None => {
                    assert_eq!(
                        status, 400,
                        "case {case}: expected 400, got {status} with {body}"
                    );
                    assert_eq!(
                        error_code(&body),
                        "ValidationException",
                        "case {case}: expected ValidationException, got {body}"
                    );
                    assert_eq!(
                        stored, before,
                        "case {case}: a refused update writes nothing, so the switch stays at \
                         {before:?}, got {stored:?}"
                    );
                }
            }

            answered.push((row.clone(), status, error_code(&body), stored));
        }
        transcripts.push((operation, answered));
    }

    let [(first_operation, first), (second_operation, second)] = transcripts.as_slice() else {
        panic!("both operations were driven over the value table, got {transcripts:?}");
    };
    assert_eq!(
        first, second,
        "case \"the whole value table\": {first_operation} and {second_operation} must read a \
         state member the same way, got {first:?} against {second:?}"
    );
}

/// RULE: a batch reads the member of EVERY entry it carries, so one call can ask for a
/// different declared value per routing control, and each control is left at the value its
/// own entry named.
///
/// The entries are every routing control of one cluster, each asked for a different value of
/// the modelled enum in turn, so no entry's value is read for another's.
#[tokio::test]
async fn every_entry_of_a_batch_has_its_own_state_member_read() {
    let router = emulator();
    let fleet = fleet(&router).await;
    let cluster = fleet
        .panels
        .first()
        .expect("the fleet has control panels")
        .cluster_arn
        .clone();
    let controls = fleet.controls_in_cluster(&cluster);
    assert!(
        controls.len() > 1,
        "case \"a mixed batch\": the cluster must host more than one control, got {}",
        controls.len()
    );

    // Each control is asked for the next value of the modelled set, so neighbouring entries
    // of the batch carry different values.
    for offset in 0..ROUTING_CONTROL_STATE_VALUES.len() {
        let asked: Vec<(String, &str)> = controls
            .iter()
            .enumerate()
            .map(|(index, control)| {
                (
                    control.arn.clone(),
                    ROUTING_CONTROL_STATE_VALUES[(index + offset) % ROUTING_CONTROL_STATE_VALUES.len()],
                )
            })
            .collect();
        let case = format!("a mixed batch starting at value {offset}");
        let (status, body) = call(
            &router,
            "UpdateRoutingControlStates",
            &json!({
                "UpdateRoutingControlStateEntries": asked
                    .iter()
                    .map(|(arn, state)| json!({
                        "RoutingControlArn": arn,
                        "RoutingControlState": state,
                    }))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected 200, got {status} with {body}"
        );
        for (arn, state) in &asked {
            let stored = get_state(&router, arn).await["RoutingControlState"].clone();
            assert_eq!(
                stored,
                json!(state),
                "case {case}: {arn} must be left at the value its own entry named, {state:?}, \
                 got {stored:?}"
            );
        }
    }
}
