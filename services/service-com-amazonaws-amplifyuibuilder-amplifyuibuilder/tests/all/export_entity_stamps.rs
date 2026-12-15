// SPDX-License-Identifier: CC0-1.0

//! The instants an EXPORT page's entities carry, for every exported record kind.
//!
//! The rule under test: an export page reports the full stored record of each entity it
//! carries, so every entity of every export this service serves carries the two instants the
//! record it projects holds — `createdAt`, the instant that record's create applied, which no
//! later write moves, and `modifiedAt`, the instant of the record's last applied write, which
//! begins at `createdAt` because creating the record is the change that first set it — each
//! rendered as a date-time string, on every entity of the page and whatever the record is
//! named. Serving the export is a report: it moves neither.
//!
//! What the rows span, and so what the rule generalises over: the KIND of record exported
//! (`ExportForms`, `ExportComponents` and `ExportThemes` — every export of a stamped record
//! this service serves), the content of the record (only the members its create data
//! requires, and optional members supplied beside them), how many records the app environment
//! holds (one, two and several, so no case runs on a page of one entity), and whether the
//! record has been written since its create.
//!
//! The modelled `Component` and `Theme` declare the pair
//! (`smithy_query(query="shape", shape="Component,Theme")`: `createdAt` `@required`,
//! `modifiedAt` optional, both `@timestampFormat("date-time")`), and the modelled `Form`
//! declares no timestamp member at all (`smithy_query(query="shape", shape="Form")`) — yet an
//! exported form carries the pair too, because the service being emulated reports it on every
//! exported entity. This suite pins the one rule across the three exports;
//! `form_stamps.rs` pins the stamps each reader of a single FORM reports and
//! `export_form_stamps_on_every_page.rs` pins that a paginated form export never drops them.
//!
//! Each suite in this crate carries its own request harness (see `form_stamps.rs`), so this
//! one does too.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder as amplifyuibuilder;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses. `AppId` is
/// `@length(min: 1, max: 20)` with pattern `^d[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="AppId")`).
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The two members every exported entity of a stamped record carries.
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
    /// The record id a create payload carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `entities` an export page carries.
    fn entities(&self, case: &str) -> Vec<Value> {
        self.body["entities"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an export must answer a page carrying entities, got {:?}",
                    self.body
                )
            })
            .clone()
    }

    /// The entity of one id on the page.
    fn entity(&self, case: &str, id: &str) -> Value {
        self.entities(case)
            .into_iter()
            .find(|entity| entity["id"] == json!(id))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the export must carry the record {id}, got {:?}",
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

/// The kind of record a row exports: every record kind this service both exports and stamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Form,
    Component,
    Theme,
}

impl Kind {
    /// The collection segment this kind's create, update and export share
    /// (`smithy_query(query="operation", operation="ExportForms,ExportComponents,\
    /// ExportThemes")`: `/export/app/{appId}/environment/{environmentName}/<segment>`).
    fn segment(self) -> &'static str {
        match self {
            Kind::Form => "forms",
            Kind::Component => "components",
            Kind::Theme => "themes",
        }
    }

    fn collection_uri(self) -> String {
        format!(
            "/app/{APP_ID}/environment/{ENVIRONMENT}/{}",
            self.segment()
        )
    }

    fn export_uri(self) -> String {
        format!(
            "/export/app/{APP_ID}/environment/{ENVIRONMENT}/{}",
            self.segment()
        )
    }

    /// The create payloads this kind's rows drive: the members its create data declares
    /// `@required` (`smithy_query(query="shape", shape="CreateFormData,CreateComponentData,\
    /// CreateThemeData")`), and a row carrying optional members beside them.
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
                optionals["fields"] = json!({"title": {"label": "Title"}});
                vec![
                    ("only the required members", required_only),
                    ("optional members supplied", optionals),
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
                optionals["componentType"] = json!("Flex");
                optionals["tags"] = json!({"env": "test"});
                optionals["schemaVersion"] = json!("1.0");
                optionals["children"] = json!([
                    {"componentType": "Text", "name": "Title", "properties": {}},
                ]);
                vec![
                    ("only the required members", required_only),
                    ("optional members supplied", optionals),
                ]
            }
            Kind::Theme => {
                let required_only = json!({"name": "Required", "values": []});
                let mut optionals = required_only.clone();
                optionals["values"] = json!([
                    {"key": "primaryColor", "value": {"value": "#047d95"}},
                    {"key": "borderRadius", "value": {"value": "4px"}},
                ]);
                optionals["overrides"] = json!([{"key": "dark", "value": {"value": "#ffffff"}}]);
                optionals["tags"] = json!({"env": "test"});
                vec![
                    ("only the required members", required_only),
                    ("optional members supplied", optionals),
                ]
            }
        }
    }

    /// A patch that changes the record, so the write it drives dates the record again. Each
    /// one carries whatever its update data declares `@required` (`UpdateThemeData$values`
    /// is the only one).
    fn patch(self) -> Value {
        match self {
            Kind::Form | Kind::Component => json!({"schemaVersion": "9.9"}),
            Kind::Theme => {
                json!({"values": [{"key": "primaryColor", "value": {"value": "#111111"}}]})
            }
        }
    }

    /// The instants this service's own store holds for one record of this kind, at full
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
            Kind::Theme => {
                let theme = store
                    .theme(APP_ID, ENVIRONMENT, id)
                    .unwrap_or_else(|| panic!("case {case:?}: the store holds theme {id}"));
                (theme.created_at, theme.modified_at)
            }
        }
    }
}

async fn create(emulator: &Emulator, kind: Kind, data: Value) -> Answer {
    call(emulator, "POST", &kind.collection_uri(), Some(data)).await
}

async fn update(emulator: &Emulator, kind: Kind, id: &str, patch: Value) -> Answer {
    let uri = format!("{}/{id}", kind.collection_uri());
    call(emulator, "PATCH", &uri, Some(patch)).await
}

async fn export(emulator: &Emulator, kind: Kind) -> Answer {
    call(emulator, "GET", &kind.export_uri(), None).await
}

/// One stamp an exported entity carries, parsed as the date-time it must be. An absent member,
/// or one rendered as restJson1's default epoch number, fails here.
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

/// The entity reports the two instants the store holds, as the date-time text those stored
/// values render as.
fn assert_reports_stored_stamps(
    case: &str,
    what: &str,
    object: &Value,
    created_at: SystemTime,
    modified_at: SystemTime,
) {
    for (member, instant) in [("createdAt", created_at), ("modifiedAt", modified_at)] {
        // Parsing first: a member absent, or reported as a number, fails here rather than as
        // a text mismatch.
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

/// Every entity of an export page carries the stamps of the one record it projects, for every
/// exported record kind and whatever the record holds.
#[tokio::test]
async fn every_exported_entity_reports_the_stamps_of_the_record_it_projects() {
    for kind in [Kind::Form, Kind::Component, Kind::Theme] {
        for (row, (content, payload)) in kind.payloads().into_iter().enumerate() {
            let case = format!("{kind:?}, {content}");
            let emulator = emulator();

            // A name identifies a record within its app environment, so each row names its
            // own.
            let mut data = payload.clone();
            data["name"] = json!(format!("Exported{kind:?}{row}"));

            let created = create(&emulator, kind, data).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the create expected HTTP 200, got {} with {:?}",
                created.status, created.body
            );
            let id = created.id();
            let (created_at, modified_at) = kind.stored_stamps(&emulator, &case, &id);
            assert_eq!(
                modified_at, created_at,
                "case {case:?}: creating the record is the change that first set its \
                 modifiedAt, so the record must hold the two at one instant, got \
                 {modified_at:?} against {created_at:?}"
            );

            let page = export(&emulator, kind).await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: the export expected HTTP 200, got {} with {:?}",
                page.status, page.body
            );
            let entity = page.entity(&case, &id);
            assert_reports_stored_stamps(
                &case,
                "an exported entity",
                &entity,
                created_at,
                modified_at,
            );

            // Serving an export is a report: it leaves the stamps the store holds exactly
            // where they were, so a second export answers the same page.
            let again = export(&emulator, kind).await;
            assert_eq!(
                again.body, page.body,
                "case {case:?}: an export changes nothing, so a second one must answer the \
                 same page, got {:?} against {:?}",
                again.body, page.body
            );

            // An applied write dates the record again; the export reports what the write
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
                "case {case:?}: an update must not move createdAt, got {after_created:?} \
                 against {created_at:?}"
            );
            assert!(
                after_modified > modified_at,
                "case {case:?}: an applied update dates the record at the instant it was \
                 applied, so after {modified_at:?}, got {after_modified:?}"
            );
            let entity = export(&emulator, kind).await.entity(&case, &id);
            assert_reports_stored_stamps(
                &case,
                "an exported entity after the update",
                &entity,
                after_created,
                after_modified,
            );
        }
    }
}

/// An export page carries the stamps of EVERY entity it reports: the records are stamped in
/// the order they were stored, an untouched record reports its create instant twice, and
/// writing one record moves the stamps of that record alone.
#[tokio::test]
async fn an_export_page_carries_the_stamps_of_every_entity_it_reports() {
    for kind in [Kind::Form, Kind::Component, Kind::Theme] {
        // Rows differ in how many records the app environment holds, so no case runs on a
        // page of one entity only.
        for count in [1usize, 2, 5] {
            let case = format!("{kind:?}, {count} records in the app environment");
            let emulator = emulator();
            let (_, payload) = kind.payloads().remove(0);

            let mut ids: Vec<String> = Vec::new();
            for index in 0..count {
                let mut data = payload.clone();
                data["name"] = json!(format!("Paged{kind:?}{index}"));
                let created = create(&emulator, kind, data).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: create {index} expected HTTP 200, got {} with {:?}",
                    created.status, created.body
                );
                ids.push(created.id());
            }

            let page = export(&emulator, kind).await;
            let entities = page.entities(&case);
            assert_eq!(
                entities.len(),
                count,
                "case {case:?}: the export must report every record once, got {}",
                entities.len()
            );

            // An export serves an app environment's records in the order they were stored, so
            // the stamps along that order are the stamps in creation order.
            let mut earlier: Option<DateTime> = None;
            for (position, entity) in entities.iter().enumerate() {
                let created_at = stamp(&case, "an exported entity", entity, "createdAt");
                stamp(&case, "an exported entity", entity, "modifiedAt");
                assert_eq!(
                    entity["modifiedAt"], entity["createdAt"],
                    "case {case:?}: nothing has written the record at position {position}, so \
                     its modifiedAt must be its createdAt ({:?}), got {:?}",
                    entity["createdAt"], entity["modifiedAt"]
                );
                if let Some(earlier) = earlier {
                    assert!(
                        (created_at.secs(), created_at.subsec_nanos())
                            >= (earlier.secs(), earlier.subsec_nanos()),
                        "case {case:?}: the record at position {position} was stored after the \
                         one before it, so its createdAt ({created_at:?}) cannot be earlier \
                         than {earlier:?}"
                    );
                }
                earlier = Some(created_at);
            }

            // One record written: its entity reports the new instant, every other entity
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
            let after = export(&emulator, kind).await;
            for entity in before {
                let id = entity["id"].as_str().expect("an entity carries its id");
                let now = after.entity(&case, id);
                if id == target {
                    assert_eq!(
                        now["createdAt"], entity["createdAt"],
                        "case {case:?}: the written record keeps its createdAt ({:?}), got {:?}",
                        entity["createdAt"], now["createdAt"]
                    );
                    assert_ne!(
                        now["modifiedAt"], entity["modifiedAt"],
                        "case {case:?}: the written record's entity must report the instant the \
                         write was applied, got the one it carried before it ({:?})",
                        entity["modifiedAt"]
                    );
                    continue;
                }
                for member in STAMPS {
                    assert_eq!(
                        now[member], entity[member],
                        "case {case:?}: writing one record must leave the {member} of {id} \
                         alone ({:?}), got {:?}",
                        entity[member], now[member]
                    );
                }
            }
        }
    }
}
