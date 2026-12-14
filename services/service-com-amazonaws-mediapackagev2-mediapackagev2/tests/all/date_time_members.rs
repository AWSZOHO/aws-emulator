// SPDX-License-Identifier: CC0-1.0

//! Which timestamp members of this model declare the `date-time` form, re-derived from the
//! model file rather than trusted.
//!
//! The rule under test: a timestamp member whose model declares
//! `@timestampFormat("date-time")` is read from, and written to, this service's restJson1
//! wire as an RFC 3339 / ISO 8601 date-time STRING, never as the epoch-seconds NUMBER the
//! protocol defaults to. The correction is applied at the protocol seam over the members
//! [`DATE_TIME_MEMBERS`] names, and that list is a hand transcription of the model — so
//! this suite recomputes it from the shipped model and fails when the two differ.
//!
//! A member the list misses keeps the protocol's epoch number; a member it names that the
//! model declares no `date-time` on would be rewritten into a form the model does not
//! declare. Both are failures here, so the list cannot drift from the model a refresh
//! writes.

use std::collections::BTreeSet;

use serde_json::Value;

use service_com_amazonaws_mediapackagev2_mediapackagev2::service::date_time_wire::DATE_TIME_MEMBERS;

/// The Smithy trait that names a timestamp's wire form, and the value that names the
/// RFC 3339 / ISO 8601 one.
const TIMESTAMP_FORMAT: &str = "smithy.api#timestampFormat";
const DATE_TIME: &str = "date-time";

/// The prelude timestamp shape every timestamp member of this model targets. A prelude
/// shape is not in the model's own `shapes` map, so it is named here: a member targeting it
/// is a timestamp member, and whatever format it has is declared on the MEMBER.
const PRELUDE_TIMESTAMP: &str = "smithy.api#Timestamp";

/// The model this service is rendered from, embedded at COMPILE time from the copy the
/// crate ships, so the derivation reads the same file the generated types were rendered
/// from and the suite touches no file at run time.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-mediapackagev2-mediapackagev2.json");

/// The model this service is rendered from, parsed.
fn model() -> Value {
    serde_json::from_str(MODEL)
        .unwrap_or_else(|error| panic!("expected the shipped model to be Smithy JSON: {error}"))
}

/// The `smithy.api#timestampFormat` a shape or member declares, if any.
fn declared_format(node: &Value) -> Option<&str> {
    node.get("traits")?.get(TIMESTAMP_FORMAT)?.as_str()
}

/// Every timestamp member of the model, as `(absolute member id, the format it declares)` —
/// on the member itself or on the timestamp shape it targets.
fn timestamp_members(model: &Value) -> Vec<(String, Option<String>)> {
    let shapes = model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("expected the model to carry a shapes object"));
    let mut found = Vec::new();
    for (shape_id, shape) in shapes {
        let Some(members) = shape.get("members").and_then(Value::as_object) else {
            continue;
        };
        for (member_name, member) in members {
            let target = member.get("target").and_then(Value::as_str).unwrap_or("");
            let target_shape = shapes.get(target);
            let is_timestamp = target == PRELUDE_TIMESTAMP
                || target_shape
                    .and_then(|shape| shape.get("type"))
                    .and_then(Value::as_str)
                    == Some("timestamp");
            if !is_timestamp {
                continue;
            }
            let format = declared_format(member)
                .or_else(|| declared_format(target_shape?))
                .map(str::to_string);
            found.push((format!("{shape_id}${member_name}"), format));
        }
    }
    found
}

/// RULE — the protocol correction covers exactly the members whose model declares the
/// `date-time` form: no fewer (one left out goes onto the wire as an epoch number) and no
/// more (one named that declares another form would be rewritten into a form the model does
/// not declare).
#[test]
fn the_service_names_exactly_the_date_time_members_its_model_declares() {
    let model = model();
    let declared: BTreeSet<String> = timestamp_members(&model)
        .into_iter()
        .filter(|(_, format)| format.as_deref() == Some(DATE_TIME))
        .map(|(id, _)| id)
        .collect();
    let named: BTreeSet<String> = DATE_TIME_MEMBERS.iter().map(|id| (*id).to_string()).collect();

    assert!(
        !declared.is_empty(),
        "expected the model to declare date-time timestamp members, found none — the \
         derivation above no longer matches the model's shape"
    );

    let missing: Vec<&String> = declared.difference(&named).collect();
    let extra: Vec<&String> = named.difference(&declared).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "expected DATE_TIME_MEMBERS to be exactly the model's date-time members; \
         missing {} ({missing:#?}), named but not declared {} ({extra:#?})",
        missing.len(),
        extra.len()
    );
}

/// RULE — a timestamp member whose model declares NO format is left to the protocol, which
/// is why the correction is selective rather than blanket: this model's channel, endpoint,
/// harvest-job and manifest-filter timestamps all target the format-less `Timestamp` shape
/// and keep the epoch-seconds form, which `tests/all/harvest_job_scheduled_window.rs` and
/// `tests/all/endpoint_segment_and_filter_restrictions.rs` assert on the wire.
#[test]
fn a_format_less_timestamp_member_is_left_to_the_protocol() {
    let model = model();
    let named: BTreeSet<&str> = DATE_TIME_MEMBERS.iter().copied().collect();

    let mut format_less = 0usize;
    for (id, format) in timestamp_members(&model) {
        if format.is_some() {
            continue;
        }
        format_less += 1;
        assert!(
            !named.contains(id.as_str()),
            "case {id:?}: a member whose model declares no timestamp format must keep the \
             protocol's own form, but it is named in DATE_TIME_MEMBERS"
        );
    }

    assert!(
        format_less > 0,
        "expected this model to carry at least one format-less timestamp member, which is \
         why the correction is selective; found none"
    );
}
