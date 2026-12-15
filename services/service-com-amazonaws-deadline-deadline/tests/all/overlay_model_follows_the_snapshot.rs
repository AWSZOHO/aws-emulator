// SPDX-License-Identifier: CC0-1.0

//! The overlay model this crate declares shapes from, checked shape for shape against the
//! published snapshot it restates.
//!
//! RULE: where the published snapshot omits what AWS answers with, the shape stays declared
//! ONCE in this crate — from the overlay model beside the snapshot
//! (`smithy-model/LOCAL-ADDITIONS.md`) — and that overlay is a faithful restatement of the
//! snapshot it shadows: every shape it declares is a shape of the snapshot, with the same
//! shape type; every member of a shadowed structure carries the snapshot's own target and the
//! snapshot's own "must be present" marking (`@required`, or a `@default` the generator reads
//! as one); the shapes its members TARGET are all declared in the overlay too, so codegen
//! reads one closed model; and the ONLY things it states differently are the two this crate
//! documents — the `arn` member every answer that reports a resource carries, and the
//! `Document`-valued `ExceptionContext` the recorded 409 needs.
//!
//! Why this needs its own suite: `#[smithy_macros::smithy(shape = …)]` validates a local
//! declaration against the OVERLAY, so a snapshot refresh that re-targets a member or changes
//! a required marking still compiles — the overlay is what codegen reads, and it is the file
//! that goes stale. A refresh that moves any of those would leave this service answering a
//! wire the model no longer describes, so it has to fail here instead.
//!
//! The rows span every shape the overlay declares rather than one of them: the response and
//! summary shapes it shadows for the `arn` member, the exception shapes it shadows for the
//! context value, and the ids, names, timestamps, numbers, enums, structures, unions, maps and
//! lists their members target.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// The published snapshot, kept exactly as shipped, and the overlay beside it. Both are
/// embedded at COMPILE time from the copies this crate ships, so the expectation is derived
/// from the same files codegen reads and the suite opens no file at run time.
const SNAPSHOT: &str = include_str!(concat!(
    "../../smithy-model/",
    "com-amazonaws-deadline-deadline.json"
));
const OVERLAY: &str = include_str!("../../smithy-model/local-additions.json");

/// The member every answer that reports a resource of this service names it by, which the
/// snapshot declares on none of those shapes.
const ARN_MEMBER: &str = "arn";

/// The shapes the overlay shadows to ADD [`ARN_MEMBER`], which is the only member any of them
/// may state that the snapshot does not.
const SHAPES_CARRYING_THE_ARN: [&str; 16] = [
    "com.amazonaws.deadline#CreateFarmResponse",
    "com.amazonaws.deadline#GetFarmResponse",
    "com.amazonaws.deadline#FarmSummary",
    "com.amazonaws.deadline#CreateFleetResponse",
    "com.amazonaws.deadline#GetFleetResponse",
    "com.amazonaws.deadline#FleetSummary",
    "com.amazonaws.deadline#CreateQueueResponse",
    "com.amazonaws.deadline#GetQueueResponse",
    "com.amazonaws.deadline#QueueSummary",
    "com.amazonaws.deadline#GetJobResponse",
    "com.amazonaws.deadline#JobSummary",
    "com.amazonaws.deadline#BatchGetJobItem",
    "com.amazonaws.deadline#CreateBudgetResponse",
    "com.amazonaws.deadline#CreateLicenseEndpointResponse",
    "com.amazonaws.deadline#GetLicenseEndpointResponse",
    "com.amazonaws.deadline#LicenseEndpointSummary",
];

/// The one map whose VALUE the overlay states differently from the snapshot, and the value it
/// states: the recorded 409 carries a list under one `context` entry, which the snapshot's
/// string-valued map cannot hold (see `smithy-model/LOCAL-ADDITIONS.md`).
const CONTEXT_MAP: &str = "com.amazonaws.deadline#ExceptionContext";
const CONTEXT_VALUE_TARGET: &str = "smithy.api#Document";

/// The shape an enum member targets, which no service model declares.
const UNIT: &str = "smithy.api#Unit";

/// The shapes one model file declares, by shape id.
fn shapes(model: &str, which: &str) -> Map<String, Value> {
    let parsed: Value = serde_json::from_str(model)
        .unwrap_or_else(|error| panic!("expected {which} to be Smithy JSON: {error}"));
    parsed["shapes"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("expected {which} to carry a shapes object"))
}

/// Whether `member` must be PRESENT in the Rust declaration codegen renders — `@required`, or
/// a `@default` the generator reads as one — which is what decides whether the field it maps to
/// is an `Option<T>`.
fn must_be_present(member: &Value) -> bool {
    let Some(traits) = member.get("traits").and_then(Value::as_object) else {
        return false;
    };
    traits.contains_key("smithy.api#required")
        || traits
            .get("smithy.api#default")
            .is_some_and(|default| !default.is_null())
}

/// The target of a member, a map's key or value, or a list's element.
fn target_of(node: &Value) -> String {
    node.get("target")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One structure's member list as codegen reads it: each member's target and whether it must be
/// present, with documentation, constraints and every other trait left out — the overlay states
/// those only where codegen reads them.
fn members(shape: &Value) -> BTreeMap<String, (String, bool)> {
    shape
        .get("members")
        .and_then(Value::as_object)
        .map(|members| {
            members
                .iter()
                .map(|(name, member)| {
                    (name.clone(), (target_of(member), must_be_present(member)))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every shape id the overlay's own definitions target.
fn targets(overlay: &Map<String, Value>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for shape in overlay.values() {
        for member in shape
            .get("members")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|members| members.values())
        {
            seen.insert(target_of(member));
        }
        for slot in ["key", "value", "member"] {
            if let Some(inner) = shape.get(slot) {
                seen.insert(target_of(inner));
            }
        }
    }
    seen.remove("");
    seen
}

/// RULE: every shape the overlay declares is a shape of the snapshot, of the same shape type.
#[test]
fn every_overlay_shape_restates_a_snapshot_shape_of_the_same_type() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");
    assert!(
        !overlay.is_empty(),
        "expected the overlay to declare at least one shape"
    );

    for (id, declared) in &overlay {
        let shadowed = snapshot.get(id).unwrap_or_else(|| {
            panic!(
                "case {id:?}: the overlay restates shapes of the snapshot, which declares no \
                 {id:?} any more"
            )
        });
        assert_eq!(
            declared.get("type"),
            shadowed.get("type"),
            "case {id:?}: expected the overlay to restate the snapshot's shape type {:?}, got {:?}",
            shadowed.get("type"),
            declared.get("type")
        );
    }
}

/// RULE: a structure the overlay shadows states every member the snapshot declares, with the
/// snapshot's own target and the snapshot's own "must be present" marking — and adds only
/// `arn`, on the shapes this crate reports a resource through.
#[test]
fn every_shadowed_structure_restates_the_snapshots_member_list() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");

    for (id, declared) in &overlay {
        if declared.get("type").and_then(Value::as_str) != Some("structure") {
            continue;
        }
        let shadowed = &snapshot[id];
        let expected = members(shadowed);
        let restated = members(declared);
        // A stub the overlay carries only so codegen can classify a member's target states no
        // member at all; the shapes it SHADOWS state the snapshot's whole list.
        if restated.is_empty() && !expected.is_empty() {
            continue;
        }
        for (name, declaration) in &expected {
            assert_eq!(
                restated.get(name),
                Some(declaration),
                "case {id:?}: expected {name:?} restated as the snapshot declares it \
                 ({declaration:?}), got {:?}",
                restated.get(name)
            );
        }
        let added: Vec<&str> = restated
            .keys()
            .filter(|name| !expected.contains_key(*name))
            .map(String::as_str)
            .collect();
        let allowed: Vec<&str> = if SHAPES_CARRYING_THE_ARN.contains(&id.as_str()) {
            vec![ARN_MEMBER]
        } else {
            Vec::new()
        };
        assert_eq!(
            added, allowed,
            "case {id:?}: expected the overlay to add only what this crate documents, got \
             {added:?}"
        );
    }
}

/// RULE: a map or list the overlay carries keeps the snapshot's key, value and element
/// targets — codegen reads them to classify the member that targets it — except the one map
/// this crate documents a different value for.
#[test]
fn every_shadowed_map_and_list_keeps_the_snapshots_targets() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");

    for (id, declared) in &overlay {
        let shadowed = &snapshot[id];
        for slot in ["key", "value", "member"] {
            let Some(restated) = declared.get(slot).map(target_of) else {
                continue;
            };
            if id == CONTEXT_MAP && slot == "value" {
                assert_eq!(
                    restated, CONTEXT_VALUE_TARGET,
                    "case {id:?}: expected the documented {slot} target, got {restated:?}"
                );
                continue;
            }
            assert_eq!(
                Some(&restated),
                shadowed.get(slot).map(target_of).as_ref(),
                "case {id:?}: expected the snapshot's {slot} target {:?}, got {restated:?}",
                shadowed.get(slot).map(target_of)
            );
        }
    }
}

/// RULE: the overlay carries the whole closure codegen reads — every shape its own definitions
/// target is declared in it, so a declaration naming it renders from the overlay alone. A
/// refresh that re-targets a member at a shape the overlay does not carry fails here.
#[test]
fn the_overlay_declares_every_shape_its_definitions_target() {
    let overlay = shapes(OVERLAY, "the overlay model");
    for target in targets(&overlay) {
        assert!(
            target == UNIT || target.starts_with("smithy.api#") || overlay.contains_key(&target),
            "case {target:?}: expected the overlay to declare every shape its own definitions \
             target"
        );
    }
}

/// RULE: every shape this crate reports a resource through states the `arn` member, because
/// that is the whole reason the overlay shadows it — and the snapshot states it on none of
/// them, which is why the overlay has to.
#[test]
fn every_shape_that_reports_a_resource_states_the_arn_the_snapshot_omits() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");

    for id in SHAPES_CARRYING_THE_ARN {
        let declared = overlay
            .get(id)
            .unwrap_or_else(|| panic!("case {id:?}: expected the overlay to declare it"));
        let restated = members(declared);
        let arn = restated
            .get(ARN_MEMBER)
            .unwrap_or_else(|| panic!("case {id:?}: expected the overlay to state {ARN_MEMBER:?}"));
        assert!(
            arn.1,
            "case {id:?}: expected {ARN_MEMBER:?} to be reported on every answer, got {arn:?}"
        );
        assert!(
            !members(&snapshot[id]).contains_key(ARN_MEMBER),
            "case {id:?}: the snapshot now declares {ARN_MEMBER:?} itself, so the overlay should \
             give way to it (see smithy-model/LOCAL-ADDITIONS.md)"
        );
    }
}
