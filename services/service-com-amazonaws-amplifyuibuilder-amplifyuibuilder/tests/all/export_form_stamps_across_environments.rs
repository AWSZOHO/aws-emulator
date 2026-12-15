// SPDX-License-Identifier: CC0-1.0

//! The instants an `ExportForms` page carries, per APP ENVIRONMENT and per WRITE HISTORY.
//!
//! The rule under test: every entity an `ExportForms` page reports carries `createdAt` and
//! `modifiedAt` as date-time strings, read off the one stored record of the addressed
//! (appId, environmentName) — `createdAt` is the instant that form's create applied and no
//! later write moves it, and `modifiedAt` begins there, because creating the form is the
//! change that first set it, and reports the instant of the last applied write. The two
//! members are reported although the modelled `Form` (`smithy_query(query="shape",
//! shape="Form")`) declares no timestamp member at all, because the service being emulated
//! reports them on every exported form; `appId` and `environmentName` are `@httpLabel`
//! members of the export (`smithy_query(query="operation", operation="ExportForms")`), so
//! the record each entity is read from is the one that app environment holds.
//!
//! What the rows span, and so what the rule generalises over: the APP ENVIRONMENT the forms
//! belong to — one store holding two environments of one app and an environment of another
//! app at once, each with a form carrying the same name — and each form's WRITE HISTORY
//! (never written since its create, written once, written several times, and written under
//! a rename). `form_stamps.rs` pins the stamps each READER of a form reports for one app
//! environment and `export_form_stamps_on_every_page.rs` pins that the paginated walk never
//! drops them whatever a form is named; this suite pins that each export reports the stamps
//! of its OWN app environment's records and that a form's write history is what decides its
//! `modifiedAt`.
//!
//! Each suite in this crate carries its own request harness (see `form_lifecycle.rs`), so
//! this one does too.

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

/// The two members every exported form carries beside the modelled ones.
const STAMPS: [&str; 2] = ["createdAt", "modifiedAt"];

/// The app environments one store holds at once. `AppId` is `@length(min: 1, max: 20)` with
/// pattern `^d[a-z0-9]+$` and `environmentName` is a plain string
/// (`smithy_query(query="shape", shape="AppId")`,
/// `smithy_query(query="operation", operation="ExportForms")`), so these are two
/// environments of one app and one environment of another.
const ENVIRONMENTS: [(&str, &str); 3] = [
    ("d1234abcd", "staging"),
    ("d1234abcd", "production"),
    ("d9999zzzz", "staging"),
];

/// How many times a row's form is written after its create, and under which name it ends up.
/// `FormName` is `@length(min: 1, max: 255)` (`smithy_query(query="shape",
/// shape="FormName")`), so every name below is one a create and a rename must accept.
struct History {
    case: &'static str,
    name: &'static str,
    /// How many writes are applied after the create. A write of a form saves the whole form
    /// data (`UpdateFormData` "Updates and saves all of the information about a form"), so
    /// each one carries a complete data set.
    writes: usize,
    renamed_to: Option<&'static str>,
}

/// The write histories the rows span: none, one, several, and one that renames the form.
fn histories() -> Vec<History> {
    vec![
        History {
            case: "a form never written since its create",
            name: "ContactForm",
            writes: 0,
            renamed_to: None,
        },
        History {
            case: "a form written once since its create",
            name: "NoteForm",
            writes: 1,
            renamed_to: None,
        },
        History {
            case: "a form written three times since its create",
            name: "OrderForm",
            writes: 3,
            renamed_to: None,
        },
        History {
            case: "a form renamed since its create",
            name: "SurveyForm",
            writes: 1,
            renamed_to: Some("SurveyFormRenamed"),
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
    /// The form id a `Form` payload carries, or the empty string: every form reader binds
    /// the `Form` to `@httpPayload`, so the body IS the form.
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

fn forms_uri(app_id: &str, environment: &str) -> String {
    format!("/app/{app_id}/environment/{environment}/forms")
}

/// The `@http` URI `ExportForms` binds
/// (`smithy_query(query="operation", operation="ExportForms")`:
/// `/export/app/{appId}/environment/{environmentName}/forms`).
fn export_uri(app_id: &str, environment: &str) -> String {
    format!("/export/app/{app_id}/environment/{environment}/forms")
}

/// The seven members `CreateFormData` requires (`smithy_query(query="shape",
/// shape="CreateFormData")`), under the given name and schema version. It is also the whole
/// form data a write saves, so an update carries the same member set.
fn form_data(name: &str, schema_version: &str) -> Value {
    json!({
        "name": name,
        "formActionType": "create",
        "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
        "fields": {},
        "style": {},
        "sectionalElements": {},
        "schemaVersion": schema_version,
    })
}

async fn create(
    router: &MultiServiceRouter,
    case: &str,
    app: &str,
    env: &str,
    data: Value,
) -> Answer {
    let answer = call(router, "POST", &forms_uri(app, env), Some(data)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: CreateForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

async fn update(
    router: &MultiServiceRouter,
    case: &str,
    app: &str,
    env: &str,
    id: &str,
    data: Value,
) -> Answer {
    let uri = format!("{}/{id}", forms_uri(app, env));
    let answer = call(router, "PATCH", &uri, Some(data)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: UpdateForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

async fn get(router: &MultiServiceRouter, case: &str, app: &str, env: &str, id: &str) -> Answer {
    let uri = format!("{}/{id}", forms_uri(app, env));
    let answer = call(router, "GET", &uri, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// The one page an export of an app environment holding fewer forms than
/// [`amplifyuibuilder::state::EXPORT_PAGE_LIMIT`] serves: every entity, and no token.
async fn export(router: &MultiServiceRouter, case: &str, app: &str, env: &str) -> Vec<Value> {
    let answer = call(router, "GET", &export_uri(app, env), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ExportForms expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    let entities = answer.body["entities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: an export must carry an entities list, got {:?}",
                answer.body
            )
        })
        .clone();
    assert!(
        entities.len() < amplifyuibuilder::state::EXPORT_PAGE_LIMIT,
        "case {case:?}: this suite stores fewer forms than one page holds, got {} entities",
        entities.len()
    );
    assert_eq!(
        answer.body["nextToken"],
        Value::Null,
        "case {case:?}: an export that ends the list must omit nextToken, got {:?}",
        answer.body["nextToken"]
    );
    entities
}

/// One stamp an exported entity carries, parsed as the date-time it must be. An absent
/// member, or one rendered as restJson1's default epoch number, fails here.
fn stamp(case: &str, entity: &Value, member: &str) -> DateTime {
    let value = &entity[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: the entity must carry {member} as a date-time string, got {value} \
             in {entity}"
        )
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}): {text:?}")
    })
}

/// A date-time as a comparable pair of whole seconds and nanoseconds.
fn instant(stamp: &DateTime) -> (i64, u32) {
    (stamp.secs(), stamp.subsec_nanos())
}

/// What the setup left behind for one row, so the export can be checked against the records
/// the writers reported rather than against anything the export itself produced.
struct Written {
    case: String,
    app: &'static str,
    environment: &'static str,
    id: String,
    /// The name the form carries after its last write.
    name: String,
    /// The `createdAt` the create reported, which no later write may move.
    created_at: Value,
    /// The `modifiedAt` the LAST writer of the record reported — the create itself for a
    /// form nothing has written since.
    modified_at: Value,
    /// Whether anything wrote the form after its create.
    written_since_create: bool,
}

/// Every exported entity of every app environment carries both stamps, read off that
/// environment's own record and dated by that form's own write history.
#[tokio::test]
async fn every_export_carries_the_stamps_of_its_own_app_environments_records() {
    let router = emulator();

    // Setup: every app environment holds the same four write histories, so a form of one
    // environment and the identically named form of another differ only in which record they
    // are read from.
    let mut written: Vec<Written> = Vec::new();
    for (app, environment) in ENVIRONMENTS {
        for history in histories() {
            let case = format!("{} in app {app:?} environment {environment:?}", history.case);
            let created = create(
                &router,
                &case,
                app,
                environment,
                form_data(history.name, "1.0"),
            )
            .await;
            let id = created.id();
            let created_at = created.body["createdAt"].clone();
            let mut name = history.name.to_string();
            let mut last = created.body.clone();
            for write in 0..history.writes {
                // The last write of a renaming row is the one that renames it; every other
                // write saves the same form data under a new schema version.
                let final_write = write + 1 == history.writes;
                if let (true, Some(renamed)) = (final_write, history.renamed_to) {
                    name = renamed.to_string();
                }
                last = update(
                    &router,
                    &case,
                    app,
                    environment,
                    &id,
                    form_data(&name, &format!("{}.0", write + 2)),
                )
                .await
                .body;
            }
            written.push(Written {
                case,
                app,
                environment,
                id,
                name,
                created_at,
                modified_at: last["modifiedAt"].clone(),
                written_since_create: history.writes > 0,
            });
        }
    }

    for (app, environment) in ENVIRONMENTS {
        let scope = format!("the export of app {app:?} environment {environment:?}");
        let entities = export(&router, &scope, app, environment).await;
        let rows: Vec<&Written> = written
            .iter()
            .filter(|row| row.app == app && row.environment == environment)
            .collect();
        assert_eq!(
            entities.len(),
            rows.len(),
            "case {scope:?}: the export must report every form of that app environment once, \
             got {:?}",
            entities
                .iter()
                .map(|entity| entity["id"].clone())
                .collect::<Vec<Value>>()
        );

        for row in rows {
            let entity = entities
                .iter()
                .find(|entity| entity["id"] == json!(row.id))
                .unwrap_or_else(|| {
                    panic!("case {:?}: {scope} must report the form {}", row.case, row.id)
                });
            assert_eq!(
                entity["name"],
                json!(row.name),
                "case {:?}: the exported entity must carry the name the record now holds, got {:?}",
                row.case,
                entity["name"]
            );

            // Both members are there, and both are date-time strings.
            let created_at = stamp(&row.case, entity, "createdAt");
            let modified_at = stamp(&row.case, entity, "modifiedAt");

            // Each is the instant the WRITER of that record reported, so an entity dated by
            // the export, by another app environment's record or by the instant of the read
            // fails here.
            assert_eq!(
                entity["createdAt"], row.created_at,
                "case {:?}: the exported createdAt must be the instant the create applied \
                 ({:?}), got {:?}",
                row.case, row.created_at, entity["createdAt"]
            );
            assert_eq!(
                entity["modifiedAt"], row.modified_at,
                "case {:?}: the exported modifiedAt must be the instant the last write \
                 applied ({:?}), got {:?}",
                row.case, row.modified_at, entity["modifiedAt"]
            );
            assert!(
                instant(&modified_at) >= instant(&created_at),
                "case {:?}: a form last changed when it was written, so its modifiedAt \
                 ({modified_at:?}) cannot be earlier than its createdAt ({created_at:?})",
                row.case
            );
            if row.written_since_create {
                assert_ne!(
                    entity["modifiedAt"], entity["createdAt"],
                    "case {:?}: the form was written after its create, so its modifiedAt must \
                     report that write rather than its createdAt ({:?})",
                    row.case, entity["createdAt"]
                );
            } else {
                assert_eq!(
                    entity["modifiedAt"], entity["createdAt"],
                    "case {:?}: nothing has written the form, so its modifiedAt must be its \
                     createdAt ({:?}), got {:?}",
                    row.case, entity["createdAt"], entity["modifiedAt"]
                );
            }

            // The export serves the record `GetForm` serves, stamps included.
            let read = get(&router, &row.case, app, environment, &row.id).await;
            assert_eq!(
                entity, &read.body,
                "case {:?}: the exported entity must be the full form GetForm reports, got \
                 {entity:?}",
                row.case
            );
            for member in STAMPS {
                assert_eq!(
                    read.body[member], entity[member],
                    "case {:?}: GetForm and the export must report the same {member}, got {:?} \
                     against {:?}",
                    row.case, read.body[member], entity[member]
                );
            }
        }
    }

    // A form of one app environment is read from that environment's record only: the
    // identically named forms of the three environments carry three distinct ids, each
    // reported by exactly one export.
    for row in &written {
        let elsewhere: Vec<String> = ENVIRONMENTS
            .iter()
            .filter(|(app, environment)| (*app, *environment) != (row.app, row.environment))
            .map(|(app, environment)| format!("{app}/{environment}"))
            .collect();
        for other in elsewhere {
            let (app, environment) = other
                .split_once('/')
                .expect("the scope key is built from the pair");
            let entities = export(&router, &row.case, app, environment).await;
            assert!(
                !entities.iter().any(|entity| entity["id"] == json!(row.id)),
                "case {:?}: the form must be reported only by the export of its own app \
                 environment, but {app:?}/{environment:?} reported it",
                row.case
            );
        }
    }
}
