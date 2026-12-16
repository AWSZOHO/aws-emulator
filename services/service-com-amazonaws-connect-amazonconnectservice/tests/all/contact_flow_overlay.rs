// SPDX-License-Identifier: CC0-1.0

//! The flow a read answers with is the one type this crate declares for it, generated from
//! the overlay model beside the published snapshot.
//!
//! RULE under test: a read of a flow reports exactly the members the crate's `ContactFlow`
//! declaration carries — every member the published snapshot declares for that shape, under
//! the names it declares them with, plus `IsDefault`, which AWS answers with and the
//! snapshot does not declare (see `smithy-model/LOCAL-ADDITIONS.md`) — and nothing outside
//! that set, whatever the flow is and however it was stored.
//!
//! Why this is a suite of its own. The declaration that makes the rule hold is a shape
//! generated from the overlay (`smithy-model/local-additions.json`), which SHADOWS the
//! snapshot's shape of the same name, so the overlay has to keep restating what the
//! snapshot declares. Rendered from the snapshot alone, the type drops the added member on
//! the way out; restated from an overlay that has fallen behind a refreshed snapshot, it
//! drops whatever the refresh added. The first test compares the two model files
//! declaration for declaration, so a refresh that adds a member to the shape, declares
//! `IsDefault` itself, or changes a target or a constraint fails HERE rather than silently
//! narrowing what a flow read reports. The second drives flow reads over HTTP and pins the
//! reported member set against the declaration, so the arrangement is checked on the wire
//! and not only in the model files.
//!
//! The wire rows differ along what the rule generalises over: whether the flow is one the
//! service provisions the instance with, a sample beside it or one a caller created, which
//! members the create stated, the flow's type, and whether it carries tags.

use serde_json::{json, Map, Value};

use super::harness::{connect_managed, label, Connect, FLOW_CONTENT};

/// The shape the local declaration is of, and the one member it adds to it.
const CONTACT_FLOW_SHAPE: &str = "com.amazonaws.connect#ContactFlow";
const LOCAL_MEMBER: &str = "IsDefault";

/// The `shapes` object of one model file of this crate, keyed by shape id.
fn shapes_of(path: &str) -> Map<String, Value> {
    let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("case {path}: the model file reads back: {error}"));
    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {path}: the model file parses: {error}"));
    parsed["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("case {path}: a Smithy model declares shapes"))
        .clone()
}

/// The published snapshot this crate's wire shapes come from.
fn snapshot() -> Map<String, Value> {
    shapes_of("smithy-model/com-amazonaws-connect-amazonconnectservice.json")
}

/// The overlay model the local `ContactFlow` declaration is generated from.
fn overlay() -> Map<String, Value> {
    shapes_of("smithy-model/local-additions.json")
}

/// `declaration` with every documentation trait dropped, recursively — and with a traits
/// object left empty by that dropped too, so a shape the snapshot documents and nothing else
/// compares equal to the same shape restated with no traits at all.
///
/// Documentation is prose: the overlay restates what codegen READS — targets, types and
/// constraint traits — so comparing declarations has to ignore the one trait that carries no
/// behaviour.
fn without_docs(declaration: &Value) -> Value {
    match declaration {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, value)| (key.clone(), without_docs(value)))
                .filter(|(key, value)| {
                    key.as_str() != "traits" || !value.as_object().is_some_and(Map::is_empty)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

/// The members one shape of a model declares, keyed by member name.
fn members_of(shapes: &Map<String, Value>, shape_id: &str) -> Map<String, Value> {
    shapes[shape_id]["members"]
        .as_object()
        .unwrap_or_else(|| panic!("case {shape_id}: the shape declares members"))
        .clone()
}

/// The member names a read of a flow may report: the ones the crate's declaration carries,
/// read off the overlay the type is generated from rather than copied here.
fn reportable_members() -> Vec<String> {
    members_of(&overlay(), CONTACT_FLOW_SHAPE)
        .keys()
        .cloned()
        .collect()
}

/// A `CreateContactFlow` body: the minimal valid form, plus whatever a row states.
fn flow_body(name: &str, flow_type: &str, description: Option<&str>, tags: Option<Value>) -> Value {
    let mut body = json!({ "Name": name, "Type": flow_type, "Content": FLOW_CONTENT });
    if let Some(description) = description {
        body["Description"] = json!(description);
    }
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    body
}

/// The `ContactFlow` a read of `flow_label` on `instance_id` reports, asserting it was
/// served.
async fn flow_read(connect: &Connect, case: &str, instance_id: &str, flow_label: &str) -> Value {
    let read = connect
        .send_answer(
            "GET",
            &format!("/contact-flows/{instance_id}/{}", label(flow_label)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: DescribeContactFlow {flow_label} expected 200, got {} {}",
        read.status, read.body
    );
    read.body["ContactFlow"].clone()
}

/// Assert one reported flow carries only the declared members, and carries the added one as
/// the word it is served as.
fn assert_declared_members(case: &str, flow: &Value, want_default: bool) {
    let admitted = reportable_members();
    let reported = flow
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a read reports a flow object, got {flow}"));
    let outside: Vec<&String> = reported
        .keys()
        .filter(|member| !admitted.contains(*member))
        .collect();
    assert!(
        outside.is_empty(),
        "case {case:?}: a flow read may report only the members the declaration carries \
         ({admitted:?}), reported {outside:?} besides"
    );
    assert_eq!(
        flow[LOCAL_MEMBER],
        json!(want_default.to_string()),
        "case {case:?}: expected {LOCAL_MEMBER} {:?}, got {}",
        want_default.to_string(),
        flow[LOCAL_MEMBER]
    );
}

#[test]
fn the_overlay_restates_the_snapshots_contact_flow_shape() {
    let snapshot = snapshot();
    let overlay = overlay();

    // Every member the snapshot declares is restated, at the SAME target and with the same
    // traits: the overlay generates the one `ContactFlow` type of this crate, so a member it
    // dropped would leave the wire a member short.
    let declared = members_of(&snapshot, CONTACT_FLOW_SHAPE);
    let restated = members_of(&overlay, CONTACT_FLOW_SHAPE);
    for (member, modelled) in &declared {
        let found = restated.get(member).unwrap_or_else(|| {
            panic!("case {member}: the overlay must restate every member the snapshot declares")
        });
        assert_eq!(
            without_docs(found),
            without_docs(modelled),
            "case {member}: expected the member restated as the snapshot declares it, got {found}"
        );
    }

    // And it adds exactly the one member, so a snapshot that starts declaring it — or an
    // overlay that invents a second — fails here.
    let added: Vec<&String> = restated
        .keys()
        .filter(|member| !declared.contains_key(*member))
        .collect();
    assert_eq!(
        added,
        vec![LOCAL_MEMBER],
        "case \"the added member\": expected exactly [{LOCAL_MEMBER}], got {added:?}"
    );

    // Every other shape the overlay carries is restated from the snapshot with the type and
    // the constraint traits the snapshot gives it — the rows here span what the members
    // target: plain strings, strings with a length bound or a pattern, enums, a long with a
    // range, a timestamp and the tag map with its key and value.
    for (shape_id, found) in overlay.iter().filter(|(id, _)| *id != CONTACT_FLOW_SHAPE) {
        let modelled = snapshot.get(shape_id).unwrap_or_else(|| {
            panic!("case {shape_id}: the overlay may only restate shapes the snapshot declares")
        });
        assert_eq!(
            without_docs(found),
            without_docs(modelled),
            "case {shape_id}: expected the shape restated as the snapshot declares it, got {found}"
        );
    }

    // The member the declaration adds is still one the snapshot does not declare: once it
    // does, the local declaration should give way to the modelled shape.
    assert!(
        !declared.contains_key(LOCAL_MEMBER),
        "the snapshot now declares {LOCAL_MEMBER} on {CONTACT_FLOW_SHAPE}, so the local \
         declaration should give way to the modelled member"
    );
}

/// RULE: every flow read reports the members the crate's `ContactFlow` declaration carries
/// and nothing outside them, whichever flow it is and however it was stored.
#[tokio::test]
async fn every_flow_read_reports_the_members_the_declaration_carries() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("overlay")).await;

    // The flows the instance is BORN with: the service's own default flows, and the samples
    // beside them. Which is which follows the name the service provisions them under, the
    // same thing the stored record's flag follows.
    let listed = connect
        .send_answer(
            "GET",
            &format!("/contact-flows-summary/{instance_id}?maxResults=100"),
            None,
        )
        .await;
    let born = listed.body["ContactFlowSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a new instance is born with its flows, got {}", listed.body))
        .clone();
    assert!(
        born.len() > 1,
        "a new instance is born with its flows, got {}",
        listed.body
    );
    for summary in &born {
        let name = summary["Name"].as_str().expect("a flow name").to_string();
        let id = summary["Id"].as_str().expect("a flow id");
        let flow = flow_read(&connect, &name, &instance_id, id).await;
        assert_declared_members(&name, &flow, name.starts_with("Default "));
    }

    // (case, the create body) — the flows a CALLER stores, differing in the members the
    // create states, the flow's type and whether it carries tags. The flow types are the
    // model's own (`smithy_query(query="shape",shape="ContactFlowType")`).
    let rows: Vec<(&str, Value)> = vec![
        (
            "the minimal create: no description, no tags",
            flow_body("overlay bare", "CONTACT_FLOW", None, None),
        ),
        (
            "a described flow of the queue-transfer type",
            flow_body(
                "overlay described",
                "QUEUE_TRANSFER",
                Some("the members a read reports"),
                None,
            ),
        ),
        (
            "a tagged flow of the agent-whisper type",
            flow_body(
                "overlay tagged",
                "AGENT_WHISPER",
                None,
                Some(json!({ "env": "prod" })),
            ),
        ),
        (
            "a described and tagged campaign flow named like a default one",
            flow_body(
                "Default overlay copy",
                "CAMPAIGN",
                Some("named like one of the service's own"),
                Some(json!({ "env": "prod", "team": "voice" })),
            ),
        ),
    ];

    for (case, body) in rows {
        let arn = connect.contact_flow_arn(&instance_id, body).await;
        // Both label forms the route admits read the same stored flow, so the member set is
        // the declaration's whichever one the caller addresses it by.
        let id = arn
            .rsplit('/')
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: a flow ARN names the flow, got {arn}"))
            .to_string();
        for (form, flow_label) in [("the identifier", id.as_str()), ("the ARN", arn.as_str())] {
            let flow = flow_read(&connect, case, &instance_id, flow_label).await;
            // A flow a caller created is never one the service provisions, whatever it is
            // named.
            assert_declared_members(&format!("{case} addressed by {form}"), &flow, false);
        }
    }
}
