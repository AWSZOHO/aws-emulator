// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the enumerated value SETS this service admits and states, where the
//! published model snapshot declares fewer values than the live service does.
//!
//! The rule under test: the values an enumerated member admits, and the set a refusal lists,
//! are the values this service's own model declares for that TYPE — the published snapshot
//! plus the overlay beside it (`smithy-model/local-additions.json`, see
//! `smithy-model/LOCAL-ADDITIONS.md`), which restates what the snapshot declares EXACTLY and
//! adds only what the service admits beyond it. So every value of the set is accepted where
//! the type is carried, a value outside the set is refused with the whole set stated in the
//! order a refusal lists it, and nothing the snapshot declares can be dropped by the
//! restatement.
//!
//! Two types of this model are affected, each reached from the operations that carry it:
//!
//! * `LayoutType`, carried by `CreateDomainLayout` and `UpdateDomainLayout` — so an admitted
//!   value is one a layout is created and edited with and read back at;
//! * `WorkflowType`, carried by `ListWorkflows` as a filter — so an admitted value is one
//!   that is not refused for its value set.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Map, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The domain the layouts and the workflow listings are asked for.
const DOMAIN: &str = "valuesetdom";

/// The shape a refused input is answered as.
const BAD_REQUEST: &str = "BadRequestException";

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the local declarations are checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json"
));

/// The overlay model the widened declarations are generated from.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The value set this SERVICE publishes for each type the overlay widens, in the order a
/// refusal of this service lists it.
///
/// Source: this service's own recorded refusals, whose enum clause states `layoutType` as
/// `[PROFILE_EXPLORER, INSIGHTS]` and `workflowType` as `[APPFLOW_INTEGRATION,
/// GLUE_INTEGRATION, REPLACE]` — each a superset of what the snapshot declares, which is
/// why the overlay declares the type at all.
const PUBLISHED_VALUE_SETS: &[(&str, &str, &[&str])] = &[
    (
        "com.amazonaws.customerprofiles#LayoutType",
        "layoutType",
        &["PROFILE_EXPLORER", "INSIGHTS"],
    ),
    (
        "com.amazonaws.customerprofiles#WorkflowType",
        "workflowType",
        &["APPFLOW_INTEGRATION", "GLUE_INTEGRATION", "REPLACE"],
    ),
];

/// The shapes of one model file, by shape id.
fn shapes(model: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(model)
        .expect("a model this crate is generated from parses")
        .get("shapes")
        .and_then(Value::as_object)
        .cloned()
        .expect("a model declares shapes")
}

/// The values one enumerated shape declares, in declaration order.
fn declared_values(shapes: &Map<String, Value>, shape: &str) -> Vec<String> {
    shapes
        .get(shape)
        .and_then(|declared| declared.get("members"))
        .and_then(Value::as_object)
        .map(|members| {
            members
                .iter()
                .filter_map(|(name, member)| {
                    member
                        .pointer("/traits/smithy.api#enumValue")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                        .or_else(|| Some(name.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The set a refusal's enum clause lists, in the order it listed them.
fn stated_set(message: &str) -> Vec<String> {
    message
        .split_once("Member must satisfy enum value set: [")
        .and_then(|(_, listed)| listed.split_once(']'))
        .map(|(set, _)| set.split(", ").map(ToString::to_string).collect())
        .unwrap_or_default()
}

/// One layout document, as a caller authors it.
fn layout_document(attributes: &[&str]) -> String {
    json!({ "Attributes": attributes }).to_string()
}

/// The body a create of one layout carries, at `layout_type`.
fn create_body(layout_type: &str) -> Value {
    json!({
        "Description": format!("A {layout_type} layout"),
        "DisplayName": "A layout",
        "LayoutType": layout_type,
        "Layout": layout_document(&["_email"]),
    })
}

/// RULE: the overlay restates every value the snapshot declares for a widened type and adds
/// the ones the service publishes beyond it — so the local declaration can only ever be the
/// snapshot's set plus what is recorded, never a set that loses a modelled value.
#[test]
fn the_overlay_adds_to_the_snapshots_value_set_without_dropping_one() {
    let snapshot = shapes(SNAPSHOT);
    let overlay = shapes(OVERLAY);

    for (shape, _member, published) in PUBLISHED_VALUE_SETS {
        let modelled = declared_values(&snapshot, shape);
        let local = declared_values(&overlay, shape);
        assert!(
            !modelled.is_empty(),
            "case {shape:?}: expected the snapshot to declare the type, got {modelled:?}"
        );
        for value in &modelled {
            assert!(
                local.contains(value),
                "case {shape:?}: expected the overlay to restate the modelled value \
                 {value:?}, got {local:?}"
            );
        }
        let added: Vec<&String> = local.iter().filter(|value| !modelled.contains(value)).collect();
        assert!(
            !added.is_empty(),
            "case {shape:?}: the snapshot declares the whole published set now, so the local \
             declaration should give way to the modelled shape: {modelled:?}"
        );
        let mut sorted_local = local.clone();
        sorted_local.sort();
        let mut sorted_published: Vec<String> =
            published.iter().map(ToString::to_string).collect();
        sorted_published.sort();
        assert_eq!(
            sorted_local, sorted_published,
            "case {shape:?}: expected the overlay to declare exactly the published set"
        );
    }
}

/// RULE, on the wire: every layout type the service admits is one a layout can be created
/// with, read back at, and edited to — so the widened set is what the operations accept and
/// not only what a refusal says.
///
/// The rows are every value of the published set, which is what the rule generalises over;
/// each is carried by a create, then read back, then switched to by an edit.
#[tokio::test]
async fn every_layout_type_the_service_admits_is_stored_and_read_back() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;

    let (_, _, admitted) = PUBLISHED_VALUE_SETS[0];
    for layout_type in admitted {
        let name = format!("layout-{}", layout_type.to_lowercase());
        let (status, created) = emulator
            .post(
                &format!("/domains/{DOMAIN}/layouts/{name}"),
                create_body(layout_type),
            )
            .await;
        assert_eq!(
            (status, created.get("LayoutType")),
            (200, Some(&json!(layout_type))),
            "case {layout_type:?}: expected the create to store the layout type, \
             got {status} {created:?}"
        );

        let (status, read) = emulator
            .send("GET", &format!("/domains/{DOMAIN}/layouts/{name}"), None)
            .await;
        assert_eq!(
            (status, read.get("LayoutType")),
            (200, Some(&json!(layout_type))),
            "case {layout_type:?}: expected the read to report the stored layout type, \
             got {status} {read:?}"
        );
    }

    // An edit switches one layout from each admitted value to each of the others, so no
    // value is admitted by the create alone.
    let name = "switched-layout";
    let (status, _) = emulator
        .post(
            &format!("/domains/{DOMAIN}/layouts/{name}"),
            create_body(admitted[0]),
        )
        .await;
    assert_eq!(status, 200, "setup: expected the create to answer 200");
    for layout_type in admitted {
        let (status, edited) = emulator
            .send(
                "PUT",
                &format!("/domains/{DOMAIN}/layouts/{name}"),
                Some(json!({ "LayoutType": layout_type })),
            )
            .await;
        assert_eq!(
            (status, edited.get("LayoutType")),
            (200, Some(&json!(layout_type))),
            "case {layout_type:?}: expected the edit to switch the layout type, \
             got {status} {edited:?}"
        );
    }
}

/// One row of the refusal table below: the request, the value it carried and the clause the
/// refusal is expected to state.
struct Row {
    case: String,
    method: &'static str,
    path: String,
    body: Value,
    rejected: &'static str,
    member: &'static str,
    set: &'static [&'static str],
}

/// RULE: a value outside a type's published set is refused with HTTP 400
/// `BadRequestException` naming the member, the value and the WHOLE set in the order this
/// service lists it — the same set the operations accept.
///
/// The rows differ along the type and the operation carrying it (a create, an edit, a
/// listing's filter) and along how the rejected value is spelled: a name no value carries,
/// an admitted value miscased, an admitted value with one character dropped, and the empty
/// string.
#[tokio::test]
async fn a_value_outside_a_published_set_is_refused_with_the_whole_set() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;

    let (_, _, layout_types) = PUBLISHED_VALUE_SETS[0];
    let (_, _, workflow_types) = PUBLISHED_VALUE_SETS[1];

    let mut rows: Vec<Row> = Vec::new();
    for rejected in ["PROFILE_VIEWER", "profile_explorer", "INSIGHT", ""] {
        rows.push(Row {
            case: format!("a create carrying {rejected:?}"),
            method: "POST",
            path: format!("/domains/{DOMAIN}/layouts/refused-{}", rejected.len()),
            body: create_body(rejected),
            rejected,
            member: "layoutType",
            set: layout_types,
        });
        rows.push(Row {
            case: format!("an edit carrying {rejected:?}"),
            method: "PUT",
            path: format!("/domains/{DOMAIN}/layouts/refused-{}", rejected.len()),
            body: json!({ "LayoutType": rejected }),
            rejected,
            member: "layoutType",
            set: layout_types,
        });
    }
    for rejected in ["S3_INTEGRATION", "appflow_integration", "REPLAC", ""] {
        rows.push(Row {
            case: format!("a workflow listing filtered by {rejected:?}"),
            method: "POST",
            path: format!("/domains/{DOMAIN}/workflows"),
            body: json!({ "WorkflowType": rejected }),
            rejected,
            member: "workflowType",
            set: workflow_types,
        });
    }

    for Row {
        case,
        method,
        path,
        body,
        rejected,
        member,
        set,
    } in rows
    {
        let (status, error_type, answered) = emulator.send_parts(method, &path, Some(body)).await;
        assert_eq!(
            (status, error_code(&answered), error_type.as_str()),
            (400, BAD_REQUEST, BAD_REQUEST),
            "case {case:?}: expected 400 {BAD_REQUEST}, got {status} {error_type:?} {answered:?}"
        );
        let stated = error_message(&answered);
        let expected = format!(
            "1 validation error detected: Value '{rejected}' at '{member}' failed to satisfy \
             constraint: Member must satisfy enum value set: [{}]",
            set.join(", "),
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the Message {expected:?}, got {stated:?}"
        );
        assert_eq!(
            stated_set(stated),
            set.iter().map(ToString::to_string).collect::<Vec<String>>(),
            "case {case:?}: expected the whole published set to be listed, got {stated:?}"
        );
    }
}

/// RULE, the other half of the set: a value the service admits is NOT refused for its value
/// set, whatever the operation carrying it goes on to answer.
///
/// `ListWorkflows` carries the filter, so every admitted workflow type is driven through it;
/// what matters is that no answer is a constraint refusal of `workflowType`, which is what a
/// set narrower than the service's produced.
#[tokio::test]
async fn a_workflow_type_the_service_admits_is_not_refused_for_its_value_set() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;

    let (_, _, admitted) = PUBLISHED_VALUE_SETS[1];
    for workflow_type in admitted {
        let (status, answered) = emulator
            .send(
                "POST",
                &format!("/domains/{DOMAIN}/workflows"),
                Some(json!({ "WorkflowType": workflow_type })),
            )
            .await;
        let stated = error_message(&answered);
        assert!(
            status != 400 || !stated.contains("workflowType"),
            "case {workflow_type:?}: expected the filter to be accepted, got {status} \
             {answered:?}"
        );
    }
}
