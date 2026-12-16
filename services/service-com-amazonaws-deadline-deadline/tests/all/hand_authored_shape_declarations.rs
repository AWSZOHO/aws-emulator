// SPDX-License-Identifier: CC0-1.0

//! The shapes this crate declares BY HAND, checked to be the ones its type module names.
//!
//! RULE: where a shape of this service needs something no model the generator reads can
//! state, this crate declares that shape itself, outside the modules the generator renders
//! (`src/ops/types_local/mod.rs`), and THAT declaration is the one every
//! `crate::ops::types::<name>` path resolves to — the generator still renders its own
//! declaration of the same shape from the published snapshot, and a refresh of the snapshot
//! must not let it take the name over.
//!
//! Why this needs its own suite: the generator renders `types/shared_types.rs` from the
//! snapshot on every model update, so after each refresh both declarations are in scope and
//! the name is reachable through two glob imports. Rust treats that as an AMBIGUITY, not a
//! shadowing, so which declaration wins is a decision this crate has to state; stated the
//! other way round, the service keeps compiling and answers a different wire — a refusal
//! whose `context` can carry only strings, and a constraint refused in the framework's words
//! rather than in this service's own. Those are the two differences this suite's rows are the
//! class of.
//!
//! The rows span every shape declared from `src/ops/types_local/mod.rs`, with that module's
//! own account of why each one is there, plus the snapshot facts that make each one still
//! warranted: if a refresh ever states them itself, the local declarations should give way
//! to it (`smithy-model/LOCAL-ADDITIONS.md`) and these rows are where that shows up.

use serde_json::{Map, Value};

use service_com_amazonaws_deadline_deadline::ops::types;

/// The published snapshot, kept exactly as shipped and embedded at COMPILE time from the copy
/// this crate ships, so the expectation is read from the same file codegen reads and this
/// suite opens no file at run time.
const SNAPSHOT: &str = include_str!(concat!(
    "../../smithy-model/",
    "com-amazonaws-deadline-deadline.json"
));

/// One shape this crate declares by hand, which the generator also renders from the snapshot.
#[derive(Debug)]
struct HandAuthored {
    /// The shape id both declarations name.
    shape_id: &'static str,
    /// `std::any::type_name` of the declaration `crate::ops::types` resolves the name to.
    resolved: &'static str,
    /// The tail of the module path the hand-authored declaration is written in.
    declared_in: &'static str,
}

/// The module the generator renders the rival declaration of every row's shape into, which is
/// the module a row must NOT resolve to.
const GENERATED_MODULE: &str = "shared_types";

/// Every shape declared from `src/ops/types_local/mod.rs` — the list that module keeps, which
/// is this crate's whole set of hand-authored shape declarations. `recorded_arn_wire`, the
/// third module declared there, declares no shape at all (only the `arn` member schema a
/// hand-written answer schema appends), so it states no name the generator also states.
fn hand_authored() -> Vec<HandAuthored> {
    vec![
        // The 409 whose `context` has to hold a LIST under one entry, which the snapshot's
        // string-valued `ExceptionContext` cannot.
        HandAuthored {
            shape_id: "com.amazonaws.deadline#ConflictException",
            resolved: std::any::type_name::<types::ConflictException>(),
            declared_in: "::types_local::conflict_exception_wire::ConflictException",
        },
        // The budget action whose modelled `@range` is refused in this service's own
        // validator's words, which the model cannot express.
        HandAuthored {
            shape_id: "com.amazonaws.deadline#BudgetActionToAdd",
            resolved: std::any::type_name::<types::BudgetActionToAdd>(),
            declared_in: "::types_local::budget_action_to_add_types::BudgetActionToAdd",
        },
    ]
}

/// The shapes the snapshot declares, by shape id.
fn snapshot_shapes() -> Map<String, Value> {
    let parsed: Value = serde_json::from_str(SNAPSHOT)
        .unwrap_or_else(|error| panic!("expected the model snapshot to be Smithy JSON: {error}"));
    parsed["shapes"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("expected the model snapshot to carry a shapes object"))
}

/// The shape id a structure's `member`, or a map's `key`/`value`, targets.
fn target_of(node: &Value) -> &str {
    node.get("target")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The Smithy shape TYPE a target resolves to — the declared shape's own `type` where the
/// model declares it, and otherwise the prelude shape's name, which is its type (a service
/// model declares none of the prelude). This is what codegen classifies a member by, so it is
/// what decides whether a value can hold a list.
fn shape_type(shapes: &Map<String, Value>, target: &str) -> String {
    if let Some(declared) = shapes.get(target) {
        return declared
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
    }
    target
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// RULE: the name in `crate::ops::types` resolves to the HAND-AUTHORED declaration of the
/// shape, not to the one the generator renders from the snapshot beside it.
#[test]
fn every_hand_authored_shape_is_the_declaration_the_types_module_names() {
    let rows = hand_authored();
    assert!(
        !rows.is_empty(),
        "expected at least one hand-authored shape declaration to hold to"
    );

    for row in &rows {
        assert!(
            row.resolved.ends_with(row.declared_in),
            "case {:?}: expected the name to resolve to the hand-authored declaration in \
             {:?}, got {:?}",
            row.shape_id,
            row.declared_in,
            row.resolved
        );
        assert!(
            !row.resolved.contains(GENERATED_MODULE),
            "case {:?}: expected the generator's {GENERATED_MODULE:?} declaration NOT to have \
             taken the name over, got {:?}",
            row.shape_id,
            row.resolved
        );
    }
}

/// RULE: each row's shape is still a shape of the snapshot, so the generator still renders a
/// rival declaration of it and the decision the row states is still the live one. A refresh
/// that drops the shape makes the hand-authored declaration unreachable from the model, which
/// has to fail here rather than silently.
#[test]
fn the_snapshot_still_declares_every_shape_a_hand_authored_declaration_restates() {
    let shapes = snapshot_shapes();
    for row in &hand_authored() {
        assert!(
            shapes.contains_key(row.shape_id),
            "case {:?}: expected the snapshot to declare the shape this crate restates, got \
             no such shape",
            row.shape_id
        );
    }
}

/// RULE: the snapshot's exception context still carries STRINGS, so the declaration whose
/// context carries a `Document` per entry — the only one that can state the list of statuses
/// the recorded 409 reports — still has to be this crate's own.
///
/// Source: `smithy_query(query="shape", shape="ExceptionContext")`, whose value target is what
/// this asserts. If a refresh ever states a value the wire's list fits, the local declaration
/// should give way to it (`smithy-model/LOCAL-ADDITIONS.md`).
#[test]
fn the_snapshot_still_states_a_string_valued_exception_context() {
    let shapes = snapshot_shapes();
    let context = &shapes["com.amazonaws.deadline#ExceptionContext"];
    let value = context
        .get("value")
        .unwrap_or_else(|| panic!("expected the snapshot's exception context to be a map"));
    let resolved = shape_type(&shapes, target_of(value));
    assert_eq!(
        resolved, "string",
        "expected the snapshot's exception context value to be one this crate has to restate, \
         got {:?} ({resolved:?})",
        target_of(value)
    );
}

/// RULE: a budget action's threshold still carries the modelled `@range` this service refuses
/// in its own validator's words, so the declaration that leaves that member to the handler
/// still has to be this crate's own — the generator's captures the range and lets the
/// framework's generic sentence reach the caller instead of this service's finding list.
///
/// Source: `smithy_query(query="shape", shape="BudgetActionToAdd,ThresholdPercentage")`:
/// `thresholdPercentage` targets `ThresholdPercentage`, a float with `range {min 0, max 100}`.
#[test]
fn the_snapshot_still_states_the_threshold_range_this_service_refuses_itself() {
    let shapes = snapshot_shapes();
    let action = &shapes["com.amazonaws.deadline#BudgetActionToAdd"];
    let member = action
        .get("members")
        .and_then(|members| members.get("thresholdPercentage"))
        .unwrap_or_else(|| panic!("expected the snapshot's budget action to state a threshold"));
    let target = target_of(member);
    let bounded = &shapes[target];
    assert!(
        bounded
            .get("traits")
            .and_then(Value::as_object)
            .is_some_and(|traits| traits.contains_key("smithy.api#range")),
        "case {target:?}: expected the threshold's target to still carry the range this \
         service refuses itself, got {:?}",
        bounded.get("traits")
    );
}
