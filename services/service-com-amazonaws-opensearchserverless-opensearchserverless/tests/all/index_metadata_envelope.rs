// SPDX-License-Identifier: CC0-1.0

//! What a READ of one index answers, and what a CREATE of a name a collection already holds
//! is answered with, end to end over the wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` with `POST /`,
//! `X-Amz-Target: OpenSearchServerless.<Operation>` and an `awsJson1_0` body (the wire
//! contract in this crate's `OPERATIONS.md`) — so the boundary validator, the protocol codec
//! and the handler all take part, exactly as they do for an SDK client.
//!
//! The rules under test:
//!
//! * a read of an index reports that index's METADATA — one member keyed by the index's own
//!   name, holding its `settings` (every value a string, the submitted ones beside the ones
//!   the service owns: the name it was created under, the instant it was created at, its
//!   uuid and the engine version that created it), its `mappings` as they were written and
//!   an `aliases` object that is always there — rather than the document a writer submitted;
//! * a create addressing a name the collection's index store already holds is REFUSED as a
//!   conflict, however the schema it carries compares with the stored one.
//!
//! `IndexSchema` is a `@document` (`smithy_query(query="operation",
//! operation="CreateIndex,GetIndex")`), so the model fixes no structure and the tables below
//! span the document shapes a writer submits — settings and mappings together, each alone,
//! the JSON types a setting value takes, a nested mapping, no schema at all and a schema
//! that is not an object — rather than the one request the issue quoted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};
use crate::encryption_indexes_and_tagging::active_collection;
use crate::index_delete::create_index;

/// The error code a name the collection already holds carries
/// (`smithy_query(query="operation", operation="CreateIndex")` -> errors).
const CONFLICT: &str = "ConflictException";

/// How this service words a name the collection's index store already holds.
pub(crate) fn already_exists_message(index_name: &str) -> String {
    format!("Index [{index_name}] already exists")
}

/// The body the index-metadata envelope a `GetIndex` answer carries keys by the index's own
/// name, asserting the answer carries exactly that one member.
pub(crate) fn metadata_in(answer: &Value, index_name: &str, case: &str) -> Value {
    let envelope = answer
        .get("indexSchema")
        .cloned()
        .unwrap_or(Value::Null);
    let members = envelope.as_object().unwrap_or_else(|| {
        panic!("case {case}: expected an indexSchema object keyed by the index name, got {envelope}")
    });
    let keys: Vec<&String> = members.keys().collect();
    assert_eq!(
        keys,
        vec![&index_name.to_string()],
        "case {case}: expected the metadata keyed by {index_name:?} alone, got {keys:?}"
    );
    members[index_name].clone()
}

/// The `mappings` an index reports, read out of the envelope a `GetIndex` answer carries.
pub(crate) fn mappings_in(answer: &Value, index_name: &str, case: &str) -> Value {
    metadata_in(answer, index_name, case)
        .get("mappings")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `settings.index` an index reports, read out of that same envelope.
pub(crate) fn index_settings_in(answer: &Value, index_name: &str, case: &str) -> Value {
    metadata_in(answer, index_name, case)
        .get("settings")
        .and_then(|settings| settings.get("index"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `mappings` an index whose writer submitted `schema` reports: that schema's own
/// `mappings` member when it has one, and an empty object otherwise — a member a read always
/// reports as an object.
pub(crate) fn submitted_mappings(schema: Option<&Value>) -> Value {
    submitted_member(schema, "mappings")
}

/// [`submitted_mappings`] for any member a read reports as an object.
pub(crate) fn submitted_member(schema: Option<&Value>, name: &str) -> Value {
    schema
        .and_then(|schema| schema.get(name))
        .filter(|member| member.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}))
}

/// `GetIndex` for one index, asserting the read succeeded.
pub(crate) async fn read_index(
    router: &MultiServiceRouter,
    id: &str,
    index_name: &str,
    case: &str,
) -> Value {
    let (status, code, answer) = call(
        router,
        "GetIndex",
        json!({ "id": id, "indexName": index_name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case GetIndex({case}, {index_name}): expected 200, got {status} {code} with {answer}"
    );
    answer
}

/// Assert the metadata `GetIndex` reports for `index_name` is the metadata of an index whose
/// writer submitted `schema`: the mappings and aliases that schema carries, every scalar
/// index setting it named as the string a setting value is, and the settings the service
/// owns.
///
/// The one place the suites of this crate hold that expectation, so no two of them can
/// disagree about what a read of an index reports.
pub(crate) async fn assert_reports_index(
    router: &MultiServiceRouter,
    id: &str,
    index_name: &str,
    schema: Option<&Value>,
    case: &str,
) {
    let answer = read_index(router, id, index_name, case).await;
    assert_metadata_of(&answer, index_name, schema, case);
}

/// [`assert_reports_index`] against a `GetIndex` answer already in hand — for a case that
/// has to COLLECT its answers before it asserts on them.
pub(crate) fn assert_metadata_of(
    answer: &Value,
    index_name: &str,
    schema: Option<&Value>,
    case: &str,
) {
    let body = metadata_in(answer, index_name, case);

    let got = body.get("mappings").cloned().unwrap_or(Value::Null);
    let want = submitted_mappings(schema);
    assert_eq!(
        got, want,
        "case GetIndex({case}, {index_name}): expected the mappings {want}, got {got}"
    );
    let got = body.get("aliases").cloned().unwrap_or(Value::Null);
    let want = submitted_member(schema, "aliases");
    assert_eq!(
        got, want,
        "case GetIndex({case}, {index_name}): expected the aliases {want}, got {got}"
    );

    let settings = body
        .get("settings")
        .and_then(|settings| settings.get("index"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        settings.get("provided_name"),
        Some(&json!(index_name)),
        "case GetIndex({case}, {index_name}): expected provided_name {index_name:?}, got \
         {settings}"
    );
    for named in ["creation_date", "number_of_shards", "number_of_replicas"] {
        let reported = settings.get(named).cloned().unwrap_or(Value::Null);
        assert!(
            reported
                .as_str()
                .is_some_and(|value| {
                    !value.is_empty() && value.chars().all(|digit| digit.is_ascii_digit())
                }),
            "case GetIndex({case}, {index_name}): expected {named} as a string of digits, got \
             {reported}"
        );
    }
    let uuid = settings.get("uuid").cloned().unwrap_or(Value::Null);
    let widths: Vec<usize> = uuid
        .as_str()
        .unwrap_or_default()
        .split('-')
        .map(str::len)
        .collect();
    assert_eq!(
        widths,
        vec![8, 4, 4, 4, 12],
        "case GetIndex({case}, {index_name}): expected a uuid written 8-4-4-4-12, got {uuid}"
    );
    let created = settings
        .get("version")
        .and_then(|version| version.get("created"))
        .cloned()
        .unwrap_or(Value::Null);
    assert!(
        created
            .as_str()
            .is_some_and(|value| {
                !value.is_empty() && value.chars().all(|digit| digit.is_ascii_digit())
            }),
        "case GetIndex({case}, {index_name}): expected version.created as a string of digits, \
         got {created}"
    );

    // Every index setting the writer submitted is reported, as the string a setting value
    // is whatever JSON type it was written as.
    for (name, submitted) in submitted_index_settings(schema) {
        let reported = settings.get(&name).cloned().unwrap_or(Value::Null);
        let want = setting_text(&submitted);
        assert_eq!(
            reported,
            want,
            "case GetIndex({case}, {index_name}): expected the setting {name} reported as \
             {want}, got {reported}"
        );
    }
}

/// The members of `settings.index` a writer submitting `schema` named, with the values it
/// gave them.
fn submitted_index_settings(schema: Option<&Value>) -> Vec<(String, Value)> {
    submitted_member(schema, "settings")
        .get("index")
        .and_then(Value::as_object)
        .map(|members| {
            members
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// A submitted setting value as a read reports it: an index setting is a string whatever
/// JSON type it was submitted as, and a container carries strings all the way down.
fn setting_text(submitted: &Value) -> Value {
    match submitted {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, value)| (name.clone(), setting_text(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(setting_text).collect()),
        Value::Null => Value::Null,
        Value::String(value) => json!(value),
        other => json!(other.to_string()),
    }
}

/// (case, the schema the create submits) — the rows span the document shapes an
/// `indexSchema` takes: settings and mappings together (the pair a client creating a
/// searchable index writes), each of them alone, the JSON types a setting value takes, a
/// mapping nested under a field's own properties, a submitted alias object, no schema at all,
/// and a schema that is not an object.
fn submissions() -> Vec<(&'static str, Option<Value>)> {
    vec![
        (
            "settings and mappings together",
            Some(json!({
                "settings": { "index": { "number_of_shards": 2, "number_of_replicas": 0 } },
                "mappings": { "properties": { "title": { "type": "text" } } },
            })),
        ),
        (
            "mappings alone",
            Some(json!({ "mappings": { "properties": { "body": { "type": "keyword" } } } })),
        ),
        (
            "settings alone",
            Some(json!({ "settings": { "index": { "number_of_shards": 1 } } })),
        ),
        (
            "setting values of every JSON type",
            Some(json!({
                "settings": {
                    "index": {
                        "number_of_shards": 3,
                        "knn": true,
                        "codec": "best_compression",
                        "refresh_interval": "1s",
                        "max_result_window": 20000,
                    },
                },
            })),
        ),
        (
            "a nested setting object",
            Some(json!({
                "settings": { "index": { "knn": true, "search": { "slowlog": { "level": "warn" } } } },
                "mappings": {
                    "properties": {
                        "embedding": { "type": "knn_vector", "dimension": 1536 },
                    },
                },
            })),
        ),
        (
            "a mapping nested under a field's own properties",
            Some(json!({
                "mappings": {
                    "properties": {
                        "author": { "properties": { "name": { "type": "text" } } },
                    },
                },
            })),
        ),
        (
            "a submitted alias object",
            Some(json!({
                "aliases": { "current": {} },
                "mappings": { "properties": { "sku": { "type": "keyword" } } },
            })),
        ),
        ("no schema at all", None),
        ("a schema that is not an object", Some(json!("text"))),
        ("an empty schema", Some(json!({}))),
    ]
}

/// A read of an index reports the index's metadata, keyed by the index's own name — not the
/// document the writer submitted.
#[tokio::test]
async fn a_read_reports_the_index_metadata_keyed_by_the_index_name() {
    let router = emulator();
    let collection = active_collection(&router, "index-metadata").await;
    let id = text(&collection, "id");

    for (position, (case, schema)) in submissions().into_iter().enumerate() {
        let index_name = format!("metadata-{position}");
        create_index(&router, &id, &index_name, schema.as_ref(), case).await;
        assert_reports_index(&router, &id, &index_name, schema.as_ref(), case).await;

        // The submitted document itself is NOT what the read answers: an envelope keyed by
        // the index name is a different document from the schema a writer handed in.
        let answer = read_index(&router, &id, &index_name, case).await;
        if let Some(schema) = &schema {
            let reported = answer.get("indexSchema").cloned().unwrap_or(Value::Null);
            assert_ne!(
                &reported, schema,
                "case GetIndex({case}): the read must report the index's metadata, not the \
                 submitted document, got {reported}"
            );
        }

        // A read reports the same metadata every time and changes nothing: the uuid and the
        // creation date a read reports are the ones the index carries, not fresh ones.
        let again = read_index(&router, &id, &index_name, case).await;
        assert_eq!(
            answer.get("indexSchema"),
            again.get("indexSchema"),
            "case GetIndex({case}, read twice): expected the same metadata, got {answer} then \
             {again}"
        );
    }
}

/// A schema write moves the mappings a read reports and leaves the index's own identity
/// alone: the uuid and the creation date are the index's, so they survive every write.
#[tokio::test]
async fn a_schema_write_moves_the_reported_mappings_and_not_the_index_identity() {
    let router = emulator();
    let collection = active_collection(&router, "index-metadata-written").await;
    let id = text(&collection, "id");
    let index_name = "written";
    let created = json!({
        "settings": { "index": { "number_of_shards": 2 } },
        "mappings": { "properties": { "title": { "type": "text" } } },
    });
    create_index(&router, &id, index_name, Some(&created), "the create").await;
    let before = read_index(&router, &id, index_name, "before the write").await;

    let (status, code, answer) = call(
        &router,
        "UpdateIndex",
        json!({
            "id": &id,
            "indexName": index_name,
            "indexSchema": { "mappings": { "properties": { "rating": { "type": "float" } } } },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case UpdateIndex(written): expected 200, got {status} {code} with {answer}"
    );

    let after = read_index(&router, &id, index_name, "after the write").await;
    let reported = mappings_in(&after, index_name, "after the write");
    let expected = json!({
        "properties": { "title": { "type": "text" }, "rating": { "type": "float" } },
    });
    assert_eq!(
        reported, expected,
        "case GetIndex(after the write): expected the merged mappings {expected}, got {reported}"
    );

    let settled = index_settings_in(&after, index_name, "after the write");
    let started = index_settings_in(&before, index_name, "before the write");
    for named in ["uuid", "creation_date", "provided_name", "number_of_shards"] {
        assert_eq!(
            settled.get(named),
            started.get(named),
            "case GetIndex(after the write): expected {named} unchanged by the write, got \
             {settled} after {started}"
        );
    }
}

/// (case, the schema the first create stored, the schema the second create submits) — the
/// rows span how a repeat's schema compares with the stored one: the same document, a
/// different one, none where one is stored, and one where none is stored.
fn repeats() -> Vec<(&'static str, Option<Value>, Option<Value>)> {
    vec![
        (
            "the same schema again",
            Some(json!({ "mappings": { "properties": { "title": { "type": "text" } } } })),
            Some(json!({ "mappings": { "properties": { "title": { "type": "text" } } } })),
        ),
        (
            "a different schema under the same name",
            Some(json!({ "mappings": { "properties": { "title": { "type": "text" } } } })),
            Some(json!({ "mappings": { "properties": { "title": { "type": "keyword" } } } })),
        ),
        (
            "no schema where one is stored",
            Some(json!({ "settings": { "index": { "number_of_shards": 2 } } })),
            None,
        ),
        (
            "a schema where none is stored",
            None,
            Some(json!({ "mappings": { "properties": { "body": { "type": "text" } } } })),
        ),
        ("no schema either time", None, None),
        (
            "a schema that is not an object, again",
            Some(json!("text")),
            Some(json!("text")),
        ),
    ]
}

/// A create addressing a name the collection already holds is refused as a conflict, whatever
/// schema it carries, and the index the name holds is left exactly as it was.
#[tokio::test]
async fn a_create_of_a_name_the_collection_already_holds_is_refused() {
    let router = emulator();
    let collection = active_collection(&router, "claimed-index-names").await;
    let id = text(&collection, "id");

    for (position, (case, stored, submitted)) in repeats().into_iter().enumerate() {
        let index_name = format!("claimed-{position}");
        create_index(&router, &id, &index_name, stored.as_ref(), case).await;

        let mut request = json!({ "id": &id, "indexName": &index_name });
        if let Some(schema) = &submitted {
            request["indexSchema"] = schema.clone();
        }
        let (status, code, answer) = call(&router, "CreateIndex", request).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, CONFLICT),
            "case CreateIndex({case}): expected {CLIENT_ERROR} {CONFLICT}, got {status} {code} \
             with {answer}"
        );
        let got = text(&answer, "message");
        let expected = already_exists_message(&index_name);
        assert_eq!(
            got, expected,
            "case CreateIndex({case}): expected {expected:?}, got {got:?}"
        );

        // The refused create wrote nothing: the index still reports what the FIRST create
        // stored.
        assert_reports_index(&router, &id, &index_name, stored.as_ref(), case).await;

        // And the refusal is about the NAME: another name in the same collection is still
        // created.
        let other = format!("unclaimed-{position}");
        create_index(&router, &id, &other, submitted.as_ref(), case).await;
        assert_reports_index(&router, &id, &other, submitted.as_ref(), case).await;
    }
}

/// The name a delete frees is claimable again: the conflict is about the name the store
/// HOLDS, not about a name that was ever used.
#[tokio::test]
async fn a_name_a_delete_freed_is_claimable_again() {
    let router = emulator();
    let collection = active_collection(&router, "reclaimed-index-names").await;
    let id = text(&collection, "id");
    let index_name = "reclaimed";
    let first = json!({ "mappings": { "properties": { "title": { "type": "text" } } } });
    create_index(&router, &id, index_name, Some(&first), "the first create").await;

    let (status, code, answer) = call(
        &router,
        "DeleteIndex",
        json!({ "id": &id, "indexName": index_name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case DeleteIndex(reclaimed): expected 200, got {status} {code} with {answer}"
    );

    let second = json!({ "mappings": { "properties": { "body": { "type": "keyword" } } } });
    create_index(&router, &id, index_name, Some(&second), "the second create").await;
    assert_reports_index(&router, &id, index_name, Some(&second), "the second create").await;
}
