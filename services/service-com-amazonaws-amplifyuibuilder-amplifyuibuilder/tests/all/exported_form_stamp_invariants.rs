// SPDX-License-Identifier: CC0-1.0

//! The stamps an `ExportForms` page carries, as an INVARIANT over DRAWN sequences of form
//! creates, updates and deletes.
//!
//! THE RULE UNDER TEST: an export page reports the full stored record of each entity it
//! carries, so every entity of an `ExportForms` page carries the two instants that record
//! holds, as date-time strings — `createdAt`, the instant the create applied, which no later
//! call moves, and `modifiedAt`, the instant of the record's last applied write, which begins
//! at `createdAt` because creating the record is the change that first set it. Serving the
//! export is a report: it moves neither, and the one stored record answers the same pair
//! through every reader of it.
//!
//! The suites `form_stamps.rs`, `export_entity_stamps.rs` and
//! `export_form_stamps_on_every_page.rs` pin that rule on hand-picked rows. This suite pins
//! it as an invariant, so the COUNT of forms in the app environment, the ORDER of the calls
//! and their INTERLEAVING are drawn rather than chosen: each case is a sequence of steps, each
//! step a create (under a drawn name), an update (of a drawn one of the live forms) or a
//! delete (of a drawn one of them), and the page is checked after every step against the fold
//! of the drawn sequence — so a projection that dropped a stamp, moved a `createdAt`, let a
//! write date a form it did not touch, or reported an untouched form as modified fails here.
//!
//! The two members are reported although the modelled `Form` declares no timestamp member at
//! all (`smithy_query(query="shape", shape="Form")`: `appId`, `environmentName`, `id`, `name`,
//! `formActionType`, `style`, `dataType`, `fields`, `sectionalElements`, `schemaVersion`,
//! `tags`, `cta`, `labelDecorator`), because the service being emulated reports them on every
//! exported form.
//!
//! The generator is `proptest`, seeded from a constant every assertion names, so a failure is
//! reproducible, with a bounded case count and nothing written to disk (failure persistence is
//! off). Every call goes through the router's `dispatch`, so each one drives the same
//! restJson1 deserialize -> handle -> serialize path a client does; each suite in this crate
//! carries its own request harness (see `form_stamps.rs`), so this one does too.

use std::collections::BTreeMap;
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

/// How many sequences are drawn. Bounded: every step drives one write and then reads the
/// whole export back, twice, plus one `GetForm` per live form.
const DRAWN_SEQUENCES: usize = 6;

/// The longest drawn sequence of calls. Six steps is enough for a case to hold several forms
/// at once, update one of them more than once, and delete one from the middle of the set.
const MAX_STEPS: usize = 6;

/// How many positions a drawn step may address. A drawn slot is taken modulo the number of
/// live forms, so it selects the first, a middle or the last of them.
const SLOTS: usize = 4;

/// The generator's seed, 32 bytes, named by every assertion so a failure is reproducible.
const SEQUENCE_SEED: &str = "amplifyuibuilder-export-stamp-00";

/// What a drawn step does to the app environment's forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Create,
    Update,
    Delete,
}

/// A drawn step: the call, the name row a create draws its name from, and the position an
/// update or a delete addresses.
type DrawnStep = (Step, usize, usize);

/// The drawn sequences. Nothing is written to disk — failure persistence is off and a drawn
/// case is a plain vector of indices.
fn drawn_sequences() -> Vec<Vec<DrawnStep>> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        SEQUENCE_SEED.len(),
        32,
        "seed {SEQUENCE_SEED:?}: the generator's seed is 32 bytes, got {}",
        SEQUENCE_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, SEQUENCE_SEED.as_bytes()),
    );

    let steps = vec![Step::Create, Step::Update, Step::Delete];
    let name_rows: Vec<usize> = (0..name_row_count()).collect();
    let slots: Vec<usize> = (0..SLOTS).collect();
    let step = (
        proptest::sample::select(steps),
        proptest::sample::select(name_rows),
        proptest::sample::select(slots),
    );
    let strategy = proptest::collection::vec(step, 1..=MAX_STEPS);
    (0..DRAWN_SEQUENCES)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {SEQUENCE_SEED:?}: case {case} could not be generated: {error}")
                })
                .current()
        })
        .collect()
}

/// How many name rows a create may draw from.
fn name_row_count() -> usize {
    4
}

/// The name a drawn create uses: the rows differ in length and in character class, and each
/// one carries the creation serial because a name identifies a form within its app
/// environment. `FormName` is `@length(min: 1, max: 255)` and declares no pattern
/// (`smithy_query(query="shape", shape="FormName")`); a form's generated source declares a
/// React component under its name, which is declared with an upper-case initial, so every row
/// is a name a create must accept.
fn drawn_name(row: usize, serial: usize) -> (&'static str, String) {
    match row {
        0 => ("a short name", format!("F{serial}")),
        1 => {
            let serial = serial.to_string();
            let filler = 254 - serial.len();
            (
                "a name at the maximum the length constraint admits",
                format!("N{}{serial}", "a".repeat(filler)),
            )
        }
        2 => (
            "a generated name carrying a hexadecimal suffix",
            format!("OrderIntakeForm4b7e1d9{serial}"),
        ),
        _ => (
            "a name of letters, digits and underscores",
            format!("Note_form_{serial}"),
        ),
    }
}

/// The patch a drawn update applies. Each one is a change `UpdateFormData` admits
/// (`smithy_query(query="shape", shape="UpdateFormData")`), and the rows include the patch
/// that asks for nothing, so an update is dated by its having been applied and not by what it
/// carried.
fn drawn_patch(applied: usize, serial: usize) -> (&'static str, Value) {
    match applied % 3 {
        0 => ("a new schemaVersion", json!({"schemaVersion": "2.0"})),
        1 => ("a rename", json!({"name": format!("Renamed{serial}")})),
        _ => ("an empty patch", json!({})),
    }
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
        // A drawn case creates far fewer forms than one page holds, so a token that never
        // ends fails here instead of looping.
        assert!(
            page <= 4,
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

/// The stamp as the wire text it was reported as, once it has been checked to be a date-time.
fn stamp_text(case: &str, what: &str, object: &Value, member: &str) -> String {
    stamp(case, what, object, member);
    object[member]
        .as_str()
        .expect("the stamp was just read as a string")
        .to_string()
}

/// An instant as a comparable key, so two reported stamps can be ordered.
fn key(instant: DateTime) -> (i64, u32) {
    (instant.secs(), instant.subsec_nanos())
}

/// One form of the fold of the drawn sequence: its id, the stamps last reported for it and
/// whether any update has been applied to it.
#[derive(Debug, Clone)]
struct Tracked {
    id: String,
    created_at: String,
    modified_at: String,
    updated: bool,
}

/// The export reports exactly the live forms, each with the stamps the fold says its record
/// holds — and reports them again, unchanged, on a second walk.
async fn assert_export_reports(router: &MultiServiceRouter, case: &str, live: &[Tracked]) {
    let entities = walk_export(router, case).await;

    let reported: Vec<String> = entities
        .iter()
        .map(|entity| entity["id"].as_str().unwrap_or_default().to_string())
        .collect();
    let expected: Vec<String> = live.iter().map(|form| form.id.clone()).collect();
    assert_eq!(
        reported, expected,
        "case {case:?}: the export must report the live forms, in the order they were stored, \
         expected {expected:?}, got {reported:?}"
    );

    let mut earlier: Option<(i64, u32)> = None;
    for (position, entity) in entities.iter().enumerate() {
        let tracked = &live[position];
        let what = format!("the exported form at position {position}");
        let created_at = stamp(case, &what, entity, "createdAt");
        let modified_at = stamp(case, &what, entity, "modifiedAt");

        assert_eq!(
            entity["createdAt"],
            json!(tracked.created_at),
            "case {case:?}: {what} was created at {:?} and nothing moves that, got {:?}",
            tracked.created_at,
            entity["createdAt"]
        );
        assert_eq!(
            entity["modifiedAt"],
            json!(tracked.modified_at),
            "case {case:?}: {what} must report the instant of the last write applied to it \
             ({:?}), got {:?}",
            tracked.modified_at,
            entity["modifiedAt"]
        );
        if !tracked.updated {
            assert_eq!(
                entity["modifiedAt"], entity["createdAt"],
                "case {case:?}: nothing has written {what}, so its modifiedAt must be its \
                 createdAt ({:?}), got {:?}",
                entity["createdAt"], entity["modifiedAt"]
            );
        }
        assert!(
            key(modified_at) >= key(created_at),
            "case {case:?}: {what} cannot have last changed before it was created, got \
             {modified_at:?} against {created_at:?}"
        );
        if let Some(earlier) = earlier {
            assert!(
                key(created_at) >= earlier,
                "case {case:?}: {what} was stored after the one before it, so its createdAt \
                 ({created_at:?}) cannot be earlier than {earlier:?}"
            );
        }
        earlier = Some(key(created_at));

        // One record, every projection of it: the form the export reports and the form a read
        // of it reports carry the same pair.
        let read = get(router, case, &tracked.id).await;
        for member in STAMPS {
            assert_eq!(
                read.body[member], entity[member],
                "case {case:?}: GetForm and the export project the one record {}, so both must \
                 report the same {member} ({:?}), got {:?}",
                tracked.id, entity[member], read.body[member]
            );
        }
    }

    // Serving an export is a report: it moves neither stamp, so a second walk answers the
    // same entities.
    let again = walk_export(router, case).await;
    assert_eq!(
        again, entities,
        "case {case:?}: an export changes nothing, so a second walk must report the same \
         entities, got {again:?} against {entities:?}"
    );
}

/// Whatever the drawn sequence of creates, updates and deletes, every entity of the export
/// carries the two instants of the one record it projects.
#[tokio::test]
async fn a_drawn_sequence_of_form_writes_leaves_every_exported_entity_stamped() {
    // How many of each call the drawn sequences actually drove, so a seed that happened to
    // draw no update or no delete fails rather than passing on creates alone.
    let mut drove: BTreeMap<Step, usize> = BTreeMap::new();

    for (case_index, steps) in drawn_sequences().into_iter().enumerate() {
        let setup = format!("seed {SEQUENCE_SEED:?} case {case_index}");
        let router = emulator();
        let mut live: Vec<Tracked> = Vec::new();
        let mut serial = 0usize;

        for (step_index, (step, name_row, slot)) in steps.iter().enumerate() {
            // A drawn update or delete needs a form to address, so a step drawn against an
            // empty app environment is a create.
            let step = if live.is_empty() { Step::Create } else { *step };
            serial += 1;
            *drove.entry(step).or_default() += 1;

            match step {
                Step::Create => {
                    let (label, name) = drawn_name(*name_row, serial);
                    let case = format!("{setup} step {step_index}: a create under {label}");
                    let created = create(&router, &case, &name).await;
                    let id = created.id();
                    let created_at = stamp_text(&case, "CreateForm", &created.body, "createdAt");
                    let modified_at = stamp_text(&case, "CreateForm", &created.body, "modifiedAt");
                    assert_eq!(
                        modified_at, created_at,
                        "case {case:?}: creating the form is the change that first set its \
                         modifiedAt, so the create must report the two as one instant, got \
                         {modified_at:?} against {created_at:?}"
                    );
                    live.push(Tracked {
                        id,
                        created_at,
                        modified_at,
                        updated: false,
                    });
                }
                Step::Update => {
                    let position = slot % live.len();
                    let (label, patch) = drawn_patch(step_index, serial);
                    let case = format!(
                        "{setup} step {step_index}: {label} applied to the form at position \
                         {position} of {}",
                        live.len()
                    );
                    let id = live[position].id.clone();
                    let previous = live[position].modified_at.clone();
                    let answered = update(&router, &case, &id, patch).await;
                    let created_at = stamp_text(&case, "UpdateForm", &answered.body, "createdAt");
                    let modified_at = stamp_text(&case, "UpdateForm", &answered.body, "modifiedAt");
                    assert_eq!(
                        created_at, live[position].created_at,
                        "case {case:?}: an update must not move createdAt ({:?}), got \
                         {created_at:?}",
                        live[position].created_at
                    );
                    let reported = stamp(&case, "UpdateForm", &answered.body, "modifiedAt");
                    let before = DateTime::from_str(&previous, Format::DateTime)
                        .expect("the stamp reported before this update is a date-time");
                    assert!(
                        key(reported) >= key(before),
                        "case {case:?}: an applied update dates the form at the instant it was \
                         applied, so not before the write before it ({previous:?}), got \
                         {modified_at:?}"
                    );
                    live[position].modified_at = modified_at;
                    live[position].updated = true;
                }
                Step::Delete => {
                    let position = slot % live.len();
                    let case = format!(
                        "{setup} step {step_index}: a delete of the form at position \
                         {position} of {}",
                        live.len()
                    );
                    let id = live[position].id.clone();
                    delete(&router, &case, &id).await;
                    live.remove(position);
                }
            }

            let case = format!("{setup} step {step_index}: the export after the call");
            assert_export_reports(&router, &case, &live).await;
        }
    }

    for step in [Step::Create, Step::Update, Step::Delete] {
        let count = drove.get(&step).copied().unwrap_or_default();
        assert!(
            count > 0,
            "seed {SEQUENCE_SEED:?}: the drawn sequences must drive every call the rule holds \
             over, and drove no {step:?}, got {drove:?}"
        );
    }
}
