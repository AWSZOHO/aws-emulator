// SPDX-License-Identifier: CC0-1.0

//! WHICH timestamp members of this model travel as a date-time string, and which take the
//! protocol's own form.
//!
//! The rule under test: a timestamp member goes onto the JSON wire in the form its target
//! timestamp shape declares, and a member whose target declares none takes the `restJson1`
//! default — epoch seconds, a JSON number. This model declares BOTH: the registry and record
//! surfaces target `com.amazonaws.agentregistrycontrol#DateTimestamp`, which carries
//! `@timestampFormat("date-time")`, while the publisher surface targets the prelude
//! `smithy.api#Timestamp`, which carries no format at all
//! (`smithy_query(query="shape", shape="DateTimestamp,Publisher")`).
//!
//! So the selection the service hands its protocol is a transcription of the model, and this
//! suite re-derives that selection FROM the model file rather than trusting the list: a
//! member added to the model, or one whose target changes, fails here instead of silently
//! going onto the wire in the other form.

use std::collections::BTreeSet;

use serde_json::Value;

/// This service's Smithy model, the same file the build reads its schemas from.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-agentregistrycontrol-agentregistrycontrol.json");

/// The `@timestampFormat` value a date-time member declares, as Smithy spells the trait and
/// the format.
const TIMESTAMP_FORMAT_TRAIT: &str = "smithy.api#timestampFormat";
const DATE_TIME_FORMAT: &str = "date-time";

/// Every member of `model` whose timestamp form is `date-time`, by the absolute member id
/// (`"ns#Shape$member"`) the generated member schema carries: the format comes from the
/// member's own trait where it has one, else from the shape the member targets.
fn date_time_members_of(model: &Value) -> BTreeSet<String> {
    let shapes = model["shapes"]
        .as_object()
        .expect("the model carries a shape map");
    let declares_date_time = |traits: Option<&Value>| {
        traits.is_some_and(|traits| traits[TIMESTAMP_FORMAT_TRAIT] == *DATE_TIME_FORMAT)
    };
    let mut found = BTreeSet::new();
    for (shape_id, shape) in shapes {
        let Some(members) = shape["members"].as_object() else {
            continue;
        };
        for (member_name, member) in members {
            let target = member["target"].as_str().unwrap_or_default();
            let targets_date_time = declares_date_time(shapes.get(target).map(|t| &t["traits"]))
                || declares_date_time(Some(&member["traits"]));
            if targets_date_time {
                found.insert(format!("{shape_id}${member_name}"));
            }
        }
    }
    found
}

/// RULE: the date-time selection the service's protocol is built with is exactly the set of
/// members this model declares the `date-time` form for — no member of that set left to the
/// protocol's epoch-seconds default, and no format-less member rewritten into a string.
#[test]
fn the_services_date_time_selection_is_the_models_own() {
    let model: Value = serde_json::from_str(MODEL).expect("the model parses as JSON");
    let derived = date_time_members_of(&model);
    let declared: BTreeSet<String> =
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::service::DATE_TIME_MEMBERS
            .iter()
            .map(|member| (*member).to_string())
            .collect();

    let missing: Vec<&String> = derived.difference(&declared).collect();
    let extra: Vec<&String> = declared.difference(&derived).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "case {:?}: the service's selection must be the model's date-time members; missing \
         {missing:?}, named but not date-time {extra:?}",
        "every date-time member of the model"
    );
    assert!(
        !derived.is_empty(),
        "case {:?}: this model declares date-time members, got none derived",
        "the derivation itself"
    );
}

/// RULE: the publisher surface's instants are NOT in that selection — `Publisher`'s
/// `createdAt` / `updatedAt` target the prelude `smithy.api#Timestamp`, which declares no
/// format, so they take the protocol's own form.
#[test]
fn the_publisher_surfaces_instants_carry_no_declared_format() {
    let model: Value = serde_json::from_str(MODEL).expect("the model parses as JSON");
    let derived = date_time_members_of(&model);
    // Rows differ along the shape the member sits in and which instant it is, so the rule is
    // asserted for the whole publisher surface and not for one member.
    let cases = [
        ("the publisher a read reports", "Publisher$createdAt"),
        ("the publisher a read reports", "Publisher$updatedAt"),
        ("the publisher a create answers", "CreatePublisherResponse$createdAt"),
        ("the publisher a create answers", "CreatePublisherResponse$updatedAt"),
        ("a listed publisher", "PublisherSummary$createdAt"),
    ];
    for (case, member) in cases {
        let id = format!("com.amazonaws.agentregistrycontrol#{member}");
        assert!(
            !derived.contains(&id),
            "case {case:?}: {member} declares no timestamp format, so it must not be in the \
             date-time selection, got the selection {derived:?}"
        );
    }
}
