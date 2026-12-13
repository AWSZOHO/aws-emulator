// SPDX-License-Identifier: CC0-1.0

//! The instants a listed SUMMARY carries, end to end over HTTP.
//!
//! The rule under test: a summary projection of a record this service stamps reports the
//! instant that record was created and the instant it last changed, rendered as date-time
//! instants read off the one stored record — the very pair the full projection of that same
//! record reports. `createdAt` is the instant the create applied and nothing moves it;
//! `modifiedAt` begins there and moves to the instant of each applied write. A list is a
//! report, so serving one moves neither. This is what the service being emulated reports for
//! a form and for a component, so the pair is reported although the modelled `FormSummary`
//! and `ComponentSummary` declare no timestamp member at all.
//!
//! What the rule generalises over, and so what the rows span: the KIND of record summarised
//! (a form and a component — the two summaries of a stamped record this service serves), the
//! content of the record (only the required members, optional members supplied, maps of
//! several entries), how many records the app environment holds, whether the page is the
//! whole collection or one bounded by `maxResults`, and whether the record has been updated
//! since its create.
//!
//! `ListThemes` is deliberately not a row: the theme summary is the one summary of a stamped
//! record the service being emulated reports WITHOUT the pair, so `ThemeSummary` carries the
//! four members the model declares and `theme_list.rs` pins exactly that.
//!
//! Both halves of each case are checked: the instants the STORE holds, at full precision, and
//! the date-time text the summary renders them as — so a projection that reported an instant
//! of its own, or rendered one as a number, fails here.
//!
//! Each suite in this crate carries its own request harness (see `form_stamps.rs`), so this
//! one does too.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder as amplifyuibuilder;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The two members a summary of a stamped record carries beside the modelled ones.
const STAMPS: [&str; 2] = ["createdAt", "modifiedAt"];

/// One emulator: a router carrying only this service, over one shared engine the test keeps a
/// handle on, so a case can read this service's own store.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(amplifyuibuilder::EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The record id a create or read payload carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `entities` a page carries.
    fn entities(&self, case: &str) -> Vec<Value> {
        self.body["entities"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a list must answer a page carrying entities, got {:?}",
                    self.body
                )
            })
            .clone()
    }

    /// The entity of one id on the page, and nothing when the page does not carry it.
    fn entity(&self, case: &str, id: &str) -> Value {
        self.entities(case)
            .into_iter()
            .find(|entity| entity["id"] == json!(id))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the page must carry the record {id}, got {:?}",
                    self.body
                )
            })
    }
}

async fn call(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The kind of record a row summarises: the two whose summary projection this service reports
/// the stamps on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Form,
    Component,
}

impl Kind {
    /// The collection segment the create, the read and the list of this kind share
    /// (`smithy_query(query="operation", operation="CreateForm,ListForms,CreateComponent,\
    /// ListComponents")`).
    fn segment(self) -> &'static str {
        match self {
            Kind::Form => "forms",
            Kind::Component => "components",
        }
    }

    fn collection_uri(self) -> String {
        format!(
            "/app/{APP_ID}/environment/{ENVIRONMENT}/{}",
            self.segment()
        )
    }

    /// The create payloads this kind's rows drive: the members its create data requires, and
    /// rows carrying more beside them.
    fn payloads(self) -> Vec<(&'static str, Value)> {
        match self {
            Kind::Form => {
                let required_only = json!({
                    "name": "Required",
                    "formActionType": "create",
                    "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Order"},
                    "fields": {},
                    "style": {},
                    "sectionalElements": {},
                    "schemaVersion": "1.0",
                });
                let mut optionals = required_only.clone();
                optionals["tags"] = json!({"env": "test"});
                optionals["labelDecorator"] = json!("optional");
                optionals["cta"] = json!({"position": "bottom", "submit": {"children": "Save"}});
                optionals["formActionType"] = json!("update");
                optionals["dataType"] = json!({
                    "dataSourceType": "Custom",
                    "dataTypeName": "Asset",
                });

                let mut fields = Map::new();
                for index in 0..5 {
                    fields.insert(
                        format!("field{index}"),
                        json!({"label": format!("Field {index}")}),
                    );
                }
                let mut several = required_only.clone();
                several["fields"] = Value::Object(fields);

                vec![
                    ("only the required members", required_only),
                    ("optional members supplied", optionals),
                    ("a fields map of several entries", several),
                ]
            }
            Kind::Component => {
                let required_only = json!({
                    "name": "Required",
                    "componentType": "View",
                    "properties": {},
                    "variants": [],
                    "overrides": {},
                    "bindingProperties": {},
                });
                let mut optionals = required_only.clone();
                optionals["componentType"] = json!("Card");
                optionals["tags"] = json!({"env": "test"});
                optionals["schemaVersion"] = json!("1.0");
                optionals["sourceId"] = json!("source-1");
                optionals["properties"] = json!({"label": {"value": "Hello"}});

                let mut nested = required_only.clone();
                nested["componentType"] = json!("Flex");
                nested["children"] = json!([
                    {"componentType": "Text", "name": "Title", "properties": {}},
                    {"componentType": "Badge", "name": "Tag", "properties": {}},
                ]);

                vec![
                    ("only the required members", required_only),
                    ("optional members supplied", optionals),
                    ("two children", nested),
                ]
            }
        }
    }

    /// A patch that changes the record, so the write it drives dates the record again.
    fn patch(self) -> Value {
        match self {
            Kind::Form => json!({"schemaVersion": "9.9"}),
            Kind::Component => json!({"schemaVersion": "9.9"}),
        }
    }

    /// The instants this service's store holds for one record of this kind, at full
    /// precision.
    fn stored_stamps(self, emulator: &Emulator, case: &str, id: &str) -> (SystemTime, SystemTime) {
        let state = amplifyuibuilder::state::service_state(&*emulator.engine)
            .expect("the in-memory engine carries this service's store");
        let store = state.lock();
        match self {
            Kind::Form => {
                let form = store
                    .form(APP_ID, ENVIRONMENT, id)
                    .unwrap_or_else(|| panic!("case {case:?}: the store holds form {id}"));
                (form.created_at, form.modified_at)
            }
            Kind::Component => {
                let component = store
                    .component(APP_ID, ENVIRONMENT, id)
                    .unwrap_or_else(|| panic!("case {case:?}: the store holds component {id}"));
                (component.created_at, component.modified_at)
            }
        }
    }
}

async fn create(emulator: &Emulator, kind: Kind, data: Value) -> Answer {
    call(emulator, "POST", &kind.collection_uri(), Some(data)).await
}

async fn read(emulator: &Emulator, kind: Kind, id: &str) -> Answer {
    let uri = format!("{}/{id}", kind.collection_uri());
    call(emulator, "GET", &uri, None).await
}

async fn update(emulator: &Emulator, kind: Kind, id: &str, patch: Value) -> Answer {
    let uri = format!("{}/{id}", kind.collection_uri());
    call(emulator, "PATCH", &uri, Some(patch)).await
}

async fn list(emulator: &Emulator, kind: Kind, query: &str) -> Answer {
    let uri = format!("{}{query}", kind.collection_uri());
    call(emulator, "GET", &uri, None).await
}

/// One stamp a summary carries, parsed as the date-time it must be. Panics when the member is
/// absent or is no date-time string, which is itself the defect under test.
fn stamp(case: &str, what: &str, object: &Value, member: &str) -> DateTime {
    let value = &object[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {what} must carry {member} as a date-time string, got {value} in \
             {object}"
        )
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {what}'s {member} must parse as a date-time ({error}): {text:?}")
    })
}

/// A stored instant as the wire carries it.
fn as_wire(instant: SystemTime) -> String {
    DateTime::from(instant)
        .fmt(Format::DateTime)
        .expect("a stored instant renders as a date-time")
}

/// The summary reports the two instants the store holds, as the date-time text those stored
/// values render as.
fn assert_reports_stored_stamps(
    case: &str,
    what: &str,
    object: &Value,
    created_at: SystemTime,
    modified_at: SystemTime,
) {
    for (member, instant) in [("createdAt", created_at), ("modifiedAt", modified_at)] {
        // Parsing first: a member absent, or reported as restJson1's default epoch number,
        // fails here rather than as a text mismatch.
        stamp(case, what, object, member);
        assert_eq!(
            object[member],
            json!(as_wire(instant)),
            "case {case:?}: {what} must report the {member} the store holds ({:?}), got {:?}",
            as_wire(instant),
            object[member]
        );
    }
}

/// Every listed summary of a stamped record reports the stamps that record's own reader
/// reports: the create sets both to one instant, each applied update moves `modifiedAt` on and
/// leaves `createdAt` where the create put it, and the summary follows the record.
#[tokio::test]
async fn a_listed_summary_reports_the_stamps_of_the_record_it_summarises() {
    for kind in [Kind::Form, Kind::Component] {
        for (row, (content, payload)) in kind.payloads().into_iter().enumerate() {
            let case = format!("{kind:?}, {content}");
            let emulator = emulator();

            // A name identifies a record within its app environment, so each row names its
            // own.
            let mut data = payload.clone();
            data["name"] = json!(format!("Stamped{kind:?}{row}"));

            let created = create(&emulator, kind, data).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the create expected HTTP 200, got {} with {:?}",
                created.status, created.body
            );
            let id = created.id();
            let (created_at, modified_at) = kind.stored_stamps(&emulator, &case, &id);

            let page = list(&emulator, kind, "").await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: the list expected HTTP 200, got {} with {:?}",
                page.status, page.body
            );
            let summary = page.entity(&case, &id);
            assert_reports_stored_stamps(
                &case,
                "a listed summary",
                &summary,
                created_at,
                modified_at,
            );

            // The summary and the full projection of one record never disagree: both read the
            // one record.
            let record = read(&emulator, kind, &id).await;
            assert_eq!(
                record.status, 200,
                "case {case:?}: the read expected HTTP 200, got {} with {:?}",
                record.status, record.body
            );
            for member in STAMPS {
                assert_eq!(
                    summary[member], record.body[member],
                    "case {case:?}: the summary's {member} must be what the record's own reader \
                     reports ({:?}), got {:?}",
                    record.body[member], summary[member]
                );
            }

            // Listing is a report: it leaves the stamps the store holds exactly where they
            // were, so a second list answers the same page.
            let again = list(&emulator, kind, "").await;
            assert_eq!(
                again.body, page.body,
                "case {case:?}: a list changes nothing, so a second one must answer the same \
                 page, got {:?} against {:?}",
                again.body, page.body
            );
            assert_eq!(
                kind.stored_stamps(&emulator, &case, &id),
                (created_at, modified_at),
                "case {case:?}: listing must leave the record's stamps alone, got {:?}",
                kind.stored_stamps(&emulator, &case, &id)
            );

            // Each applied update dates the record again; the summary reports what the write
            // left, and keeps reporting the instant the record was created at.
            let updated = update(&emulator, kind, &id, kind.patch()).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: the update expected HTTP 200, got {} with {:?}",
                updated.status, updated.body
            );
            let (after_created, after_modified) = kind.stored_stamps(&emulator, &case, &id);
            assert_eq!(
                after_created, created_at,
                "case {case:?}: an update must not move createdAt, got {after_created:?} against \
                 {created_at:?}"
            );
            assert!(
                after_modified > modified_at,
                "case {case:?}: an applied update dates the record at the instant it was applied, \
                 so after {modified_at:?}, got {after_modified:?}"
            );
            let summary = list(&emulator, kind, "").await.entity(&case, &id);
            assert_reports_stored_stamps(
                &case,
                "a listed summary after the update",
                &summary,
                after_created,
                after_modified,
            );
        }
    }
}

/// A page carries the stamps of EVERY summary it reports, whatever the page holds: the records
/// are stamped in the order they were stored, an untouched record reports its create instant
/// twice, and a page bounded by `maxResults` carries the pair on each entity it does report.
#[tokio::test]
async fn every_summary_on_a_page_carries_the_stamps_of_its_own_record() {
    for kind in [Kind::Form, Kind::Component] {
        // Rows differ in how many records the app environment holds, so no case runs on a page
        // of one entity only.
        for count in [1usize, 2, 5] {
            let case = format!("{kind:?}, {count} records in the app environment");
            let emulator = emulator();
            let (_, payload) = kind.payloads().remove(0);

            let mut ids: Vec<String> = Vec::new();
            for index in 0..count {
                let mut data = payload.clone();
                data["name"] = json!(format!("Listed{kind:?}{index}"));
                let created = create(&emulator, kind, data).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: create {index} expected HTTP 200, got {} with {:?}",
                    created.status, created.body
                );
                ids.push(created.id());
            }

            let page = list(&emulator, kind, "").await;
            let entities = page.entities(&case);
            assert_eq!(
                entities.len(),
                count,
                "case {case:?}: the list must report every record once, got {:?}",
                entities.len()
            );

            // A list serves an app environment's records in the order they were stored, so the
            // stamps along that order are the stamps in creation order.
            let mut earlier: Option<DateTime> = None;
            for (position, entity) in entities.iter().enumerate() {
                let created_at = stamp(&case, "a listed summary", entity, "createdAt");
                stamp(&case, "a listed summary", entity, "modifiedAt");
                assert_eq!(
                    entity["modifiedAt"], entity["createdAt"],
                    "case {case:?}: nothing has updated the record at position {position}, so its \
                     modifiedAt must be its createdAt ({:?}), got {:?}",
                    entity["createdAt"], entity["modifiedAt"]
                );
                if let Some(earlier) = earlier {
                    assert!(
                        (created_at.secs(), created_at.subsec_nanos())
                            >= (earlier.secs(), earlier.subsec_nanos()),
                        "case {case:?}: the record at position {position} was stored after the \
                         one before it, so its createdAt ({created_at:?}) cannot be earlier than \
                         {earlier:?}"
                    );
                }
                earlier = Some(created_at);
            }

            // A page the request bounded carries the pair on every entity it does report: the
            // bound decides how many summaries a page holds, not what one holds.
            let bounded = list(&emulator, kind, "?maxResults=1").await;
            let bounded_entities = bounded.entities(&case);
            assert_eq!(
                bounded_entities.len(),
                1,
                "case {case:?}: maxResults=1 must bound the page at one summary, got {:?}",
                bounded_entities.len()
            );
            let first = &bounded_entities[0];
            let (created_at, modified_at) = kind.stored_stamps(
                &emulator,
                &case,
                first["id"].as_str().expect("an entity carries its id"),
            );
            assert_reports_stored_stamps(
                &case,
                "a summary on a bounded page",
                first,
                created_at,
                modified_at,
            );

            // One record updated: its summary reports the new instant, every other summary
            // reports exactly what it did before.
            let before = entities.clone();
            let target = ids
                .last()
                .expect("every row creates at least one record")
                .clone();
            let updated = update(&emulator, kind, &target, kind.patch()).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: the update expected HTTP 200, got {} with {:?}",
                updated.status, updated.body
            );
            let after = list(&emulator, kind, "").await;
            for entity in before {
                let id = entity["id"].as_str().expect("an entity carries its id");
                let now = after.entity(&case, id);
                if id == target {
                    assert_eq!(
                        now["createdAt"], entity["createdAt"],
                        "case {case:?}: the updated record keeps its createdAt ({:?}), got {:?}",
                        entity["createdAt"], now["createdAt"]
                    );
                    assert_ne!(
                        now["modifiedAt"], entity["modifiedAt"],
                        "case {case:?}: the updated record's summary must report the instant the \
                         update was applied, got the one it carried before it ({:?})",
                        entity["modifiedAt"]
                    );
                    continue;
                }
                for member in STAMPS {
                    assert_eq!(
                        now[member], entity[member],
                        "case {case:?}: updating one record must leave the {member} of {id} alone \
                         ({:?}), got {:?}",
                        entity[member], now[member]
                    );
                }
            }
        }
    }
}
