// SPDX-License-Identifier: CC0-1.0

//! What the stamps of an `ExportForms` page say when the SAME export is taken TWICE, with a
//! write in between.
//!
//! The rule under test: an export page reports the full stored record of each entity it
//! carries, so every entity carries the two instants that record holds — `createdAt`, the
//! instant the create applied, which no later call moves, and `modifiedAt`, the instant of the
//! record's last applied write, which begins at `createdAt` because creating the record is the
//! change that first set it. Because the pair is held on the record and not made at report
//! time, a form nothing wrote between two exports is reported identically by both, and a form
//! a write touched is reported with the same `createdAt` and a `modifiedAt` no earlier than
//! the one the previous export reported.
//!
//! The two members are reported although the modelled `Form` declares no timestamp member at
//! all (`smithy_query(query="shape", shape="Form")`: `appId`, `environmentName`, `id`, `name`,
//! `formActionType`, `style`, `dataType`, `fields`, `sectionalElements`, `schemaVersion`,
//! `tags`, `cta`, `labelDecorator`), because the service being emulated reports them on every
//! exported form.
//!
//! What the rows span, and so what the rule generalises over: the CHANGE applied between the
//! two exports (nothing at all, an update, a delete, a create), WHICH form of the environment
//! it addresses (the only one, the first, one in the middle, the last), WHAT the update
//! carries (a rename, a new `schemaVersion`, the patch that asks for nothing), and how many
//! forms the app environment holds while all of it happens.
//!
//! The sibling suites pin neighbouring facets of the one rule: `form_stamps.rs` the pair each
//! READER of a form reports, `export_entity_stamps.rs` the pair every exported record KIND
//! carries, `export_form_stamps_on_every_page.rs` that a paginated walk never drops it and
//! `exported_form_stamp_invariants.rs` the fold of a drawn sequence of writes. This suite pins
//! what a client comparing one export against the previous one sees: which entities of a
//! re-export are unchanged, and which carry a moved `modifiedAt` over an unmoved `createdAt`.
//!
//! Each suite in this crate carries its own request harness (see `form_stamps.rs`), so this
//! one does too.

use std::sync::Arc;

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

/// The two members every exported form carries beside the modelled ones.
const STAMPS: [&str; 2] = ["createdAt", "modifiedAt"];

/// The longest page this export serves, which a walk of it may not exceed.
const PAGE_LIMIT: usize = amplifyuibuilder::state::EXPORT_PAGE_LIMIT;

/// What a case does to the app environment between the two exports.
#[derive(Debug, Clone)]
enum Change {
    /// Nothing at all: the second export is taken straight after the first.
    Nothing,
    /// An `UpdateForm` of the form at this position, carrying this payload.
    Update { position: usize, patch: Value },
    /// A `DeleteForm` of the form at this position.
    Delete { position: usize },
    /// A `CreateForm` beside the forms already there.
    Create,
}

/// One row: what the app environment holds, and what happens between the two exports.
struct Case {
    label: &'static str,
    /// How many forms the case creates before the first export.
    forms: usize,
    change: Change,
}

/// The rows. They span the change applied between the exports, which form it addresses, what
/// an update carries, and how many forms the environment holds.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "no write at all between the two exports, one form in the environment",
            forms: 1,
            change: Change::Nothing,
        },
        Case {
            label: "a rename of the only form in the environment",
            forms: 1,
            change: Change::Update {
                position: 0,
                patch: json!({"name": "RenamedBetweenExports"}),
            },
        },
        Case {
            label: "a new schemaVersion on the first of three forms",
            forms: 3,
            change: Change::Update {
                position: 0,
                // `UpdateFormData$schemaVersion`
                // (`smithy_query(query="shape", shape="UpdateFormData")`).
                patch: json!({"schemaVersion": "2.0"}),
            },
        },
        Case {
            label: "the patch that asks for nothing, applied to the middle of three forms",
            forms: 3,
            change: Change::Update {
                position: 1,
                patch: json!({}),
            },
        },
        Case {
            label: "a rename of the last of four forms",
            forms: 4,
            change: Change::Update {
                position: 3,
                patch: json!({"name": "RenamedLastBetweenExports"}),
            },
        },
        Case {
            label: "a delete of the middle of three forms",
            forms: 3,
            change: Change::Delete { position: 1 },
        },
        Case {
            label: "a create beside two forms already in the environment",
            forms: 2,
            change: Change::Create,
        },
    ]
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(amplifyuibuilder::EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The form id a `Form` payload carries, or the empty string. `CreateForm`, `GetForm` and
    /// `UpdateForm` bind their form to `@httpPayload`, so the body IS the `Form`.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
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

    let response = router.dispatch(request).await;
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

fn forms_uri() -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/forms")
}

/// The `@http` URI `ExportForms` binds
/// (`smithy_query(query="operation", operation="ExportForms")`:
/// `/export/app/{appId}/environment/{environmentName}/forms`).
fn export_uri() -> String {
    format!("/export/app/{APP_ID}/environment/{ENVIRONMENT}/forms")
}

/// The seven members `CreateFormData` requires
/// (`smithy_query(query="shape", shape="CreateFormData")`), under the given name.
fn minimal_create(name: &str) -> Value {
    json!({
        "name": name,
        "formActionType": "create",
        "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Order"},
        "fields": {},
        "style": {},
        "sectionalElements": {},
        "schemaVersion": "1.0",
    })
}

async fn create(router: &MultiServiceRouter, case: &str, name: &str) -> Answer {
    let answer = call(router, "POST", &forms_uri(), Some(minimal_create(name))).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: CreateForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

async fn update(router: &MultiServiceRouter, case: &str, id: &str, patch: Value) -> Answer {
    let uri = format!("{}/{id}", forms_uri());
    let answer = call(router, "PATCH", &uri, Some(patch)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: UpdateForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

async fn delete(router: &MultiServiceRouter, case: &str, id: &str) {
    let uri = format!("{}/{id}", forms_uri());
    let answer = call(router, "DELETE", &uri, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: DeleteForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
}

async fn get(router: &MultiServiceRouter, case: &str, id: &str) -> Answer {
    let uri = format!("{}/{id}", forms_uri());
    let answer = call(router, "GET", &uri, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// Every entity of a complete walk of the export, in the order the pages reported them.
async fn walk_export(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let mut entities: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut page = 0usize;
    loop {
        let uri = match token.as_deref() {
            Some(token) => format!("{}?nextToken={token}", export_uri()),
            None => export_uri(),
        };
        let answer = call(router, "GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: ExportForms expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        page += 1;
        let reported = answer.body["entities"].as_array().unwrap_or_else(|| {
            panic!(
                "case {case:?}: an export must carry an entities list on page {page}, got {:?}",
                answer.body
            )
        });
        assert!(
            reported.len() <= PAGE_LIMIT,
            "case {case:?}: an export page serves at most {PAGE_LIMIT} entities, got {} on \
             page {page}",
            reported.len()
        );
        entities.extend(reported.iter().cloned());
        // No case creates more forms than one page holds, so a token that never ends fails
        // here instead of looping.
        assert!(
            page <= 2,
            "case {case:?}: ExportForms pagination did not terminate, {page} pages walked"
        );
        match answer.body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    entities
}

/// One stamp a reported form carries, parsed as the date-time it must be. An absent member,
/// or one reported as restJson1's default epoch number, fails here.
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

/// An instant as a comparable key, so two reported stamps can be ordered.
fn key(instant: DateTime) -> (i64, u32) {
    (instant.secs(), instant.subsec_nanos())
}

/// The entity of a walked export carrying this form id.
fn entity_of<'a>(case: &str, what: &str, entities: &'a [Value], id: &str) -> &'a Value {
    entities
        .iter()
        .find(|entity| entity["id"].as_str() == Some(id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {what} must carry the form {id}, got {entities:?}")
        })
}

/// The ids a walked export reported, in page order.
fn ids_of(entities: &[Value]) -> Vec<String> {
    entities
        .iter()
        .map(|entity| entity["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Every entity of a freshly created environment carries the pair of its own record, with
/// `modifiedAt` at `createdAt` because nothing has written it yet.
fn assert_unwritten(case: &str, entities: &[Value], created: &[Answer]) {
    for (position, entity) in entities.iter().enumerate() {
        let what = format!("the first export's entity at position {position}");
        let created_at = stamp(case, &what, entity, "createdAt");
        let modified_at = stamp(case, &what, entity, "modifiedAt");
        assert_eq!(
            key(modified_at),
            key(created_at),
            "case {case:?}: nothing has written {what}, so its modifiedAt must be its createdAt \
             ({:?}), got {:?}",
            entity["createdAt"],
            entity["modifiedAt"]
        );
        // One record, every projection of it: the create reported the pair this export
        // reports, so the export reads the stored record rather than making instants of its
        // own at report time.
        for member in STAMPS {
            assert_eq!(
                entity[member], created[position].body[member],
                "case {case:?}: CreateForm and {what} project the one stored record, so both \
                 must report the same {member} ({:?}), got {:?}",
                created[position].body[member], entity[member]
            );
        }
    }
}

/// Taking the export twice, with one change in between, reports every untouched form exactly
/// as before and the touched one with an unmoved `createdAt` over a `modifiedAt` the write
/// dated.
#[tokio::test]
async fn a_re_export_moves_only_the_stamps_of_the_form_a_write_touched() {
    for case in cases() {
        let label = case.label;
        let router = emulator();

        // The forms the environment holds before the first export. Each name carries its
        // position, because a name identifies a form within its app environment.
        let mut created: Vec<Answer> = Vec::new();
        for position in 0..case.forms {
            let name = format!("ExportDiffForm{position}");
            created.push(create(&router, label, &name).await);
        }
        let ids: Vec<String> = created.iter().map(Answer::id).collect();

        let before = walk_export(&router, label).await;
        assert_eq!(
            ids_of(&before),
            ids,
            "case {label:?}: the first export must report the forms the environment holds, in \
             the order they were stored, got {:?}",
            ids_of(&before)
        );
        assert_unwritten(label, &before, &created);

        // The change between the two exports, and what the second export must then report:
        // which form the change touched, and which ids survive it.
        let mut touched: Option<String> = None;
        let mut expected_ids = ids.clone();
        let mut minted: Option<String> = None;
        match &case.change {
            Change::Nothing => {}
            Change::Update { position, patch } => {
                let id = ids[*position].clone();
                let answered = update(&router, label, &id, patch.clone()).await;
                let what = format!("the UpdateForm of the form at position {position}");
                stamp(label, &what, &answered.body, "createdAt");
                stamp(label, &what, &answered.body, "modifiedAt");
                touched = Some(id);
            }
            Change::Delete { position } => {
                let id = ids[*position].clone();
                delete(&router, label, &id).await;
                expected_ids.remove(*position);
            }
            Change::Create => {
                let answer = create(&router, label, "ExportDiffFormAdded").await;
                let id = answer.id();
                expected_ids.push(id.clone());
                minted = Some(id);
                created.push(answer);
            }
        }

        let after = walk_export(&router, label).await;
        assert_eq!(
            ids_of(&after),
            expected_ids,
            "case {label:?}: the second export must report the forms the environment holds \
             after the change, got {:?}",
            ids_of(&after)
        );

        for id in &expected_ids {
            let what = format!("the second export's entity for form {id}");
            let entity = entity_of(label, &what, &after, id);
            let created_at = stamp(label, &what, entity, "createdAt");
            let modified_at = stamp(label, &what, entity, "modifiedAt");
            assert!(
                key(modified_at) >= key(created_at),
                "case {label:?}: {what} cannot have last changed before it was created, got \
                 {modified_at:?} against {created_at:?}"
            );

            if minted.as_deref() == Some(id.as_str()) {
                // A form created between the two exports is reported by the second one only,
                // with the pair its own create set.
                assert_eq!(
                    key(modified_at),
                    key(created_at),
                    "case {label:?}: nothing has written {what} since its create, so its \
                     modifiedAt must be its createdAt ({:?}), got {:?}",
                    entity["createdAt"],
                    entity["modifiedAt"]
                );
                let earlier = stamp(label, "the entity stored before it", &before[0], "createdAt");
                assert!(
                    key(created_at) >= key(earlier),
                    "case {label:?}: {what} was stored after the forms already there, so its \
                     createdAt ({created_at:?}) cannot be earlier than {earlier:?}"
                );
                continue;
            }

            let previous = entity_of(label, "the first export", &before, id);
            assert_eq!(
                entity["createdAt"], previous["createdAt"],
                "case {label:?}: {what} was created at {:?} and no later call moves that, got \
                 {:?}",
                previous["createdAt"], entity["createdAt"]
            );

            if touched.as_deref() == Some(id.as_str()) {
                let before_write = stamp(label, "the first export", previous, "modifiedAt");
                assert!(
                    key(modified_at) >= key(before_write),
                    "case {label:?}: the update applied to {what} dates it at the instant it \
                     was applied, so its modifiedAt cannot be earlier than the one the previous \
                     export reported ({:?}), got {:?}",
                    previous["modifiedAt"],
                    entity["modifiedAt"]
                );
                let read = get(&router, label, id).await;
                for member in STAMPS {
                    assert_eq!(
                        read.body[member], entity[member],
                        "case {label:?}: GetForm and {what} project the one stored record, so \
                         both must report the same {member} ({:?}), got {:?}",
                        entity[member], read.body[member]
                    );
                }
            } else {
                // Nothing wrote this form between the exports, so a client diffing one export
                // against the other sees it unchanged, stamps and all.
                assert_eq!(
                    entity, previous,
                    "case {label:?}: nothing wrote the form {id} between the two exports, so \
                     both must report it identically, got {entity:?} against {previous:?}"
                );
            }
        }
    }
}
