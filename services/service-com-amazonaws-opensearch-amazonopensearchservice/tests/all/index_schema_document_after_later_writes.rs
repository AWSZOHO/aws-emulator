// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning that the document the modelled index read serves is computed
//! from the index's own STORED record, so none of its sections can go missing because
//! something else was written to the index afterwards.
//!
//! The sibling suites read that document for one index straight after the writes that
//! configured it ([`super::index_schema_document_sections`] for which members stand in it,
//! [`super::index_schema_projection`] for what each is worth,
//! [`super::index_schema_reported_settings_values`] for the form each value takes). These
//! cases drive the OTHER writers of one index — the data plane's alias actions, its settings
//! API, its mapping API and a document write, beside a later `UpdateIndex` — and assert the
//! read still serves the whole document afterwards.
//!
//! The rule, asserted over a table of later writes rather than over one call: a read of an
//! index reports `aliases` (the names that point at it, an empty object where none do),
//! `mappings` with the completed enrichment descriptor — the embedding field and the language
//! option — of EVERY property configured for automatic semantic enrichment, and the whole
//! `settings.index` block (the layout the index was cut with, the pipelines an enriched index
//! is wired to, every setting a write named, and the members the cluster fills in itself),
//! whatever has been written to the index since it was created.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CREATED_NUMBER_OF_REPLICAS, CREATED_NUMBER_OF_SHARDS, CREATED_REPLICATION_TYPE, CREATION_DATE,
    PROVIDED_NAME, SETTING_VERSION, UUID, VERSION_CREATED,
};

use super::domain_lifecycle::{Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_data_plane::{endpoint_of, rest};
use super::index_registry::{created_index, get, index_serving_domain};
use super::index_schema_updates::updated_index;

/// The domain every case of this suite drives.
const DOMAIN: &str = "schema-after-writes";

/// The properties the create of every case enriches, and which the read must therefore
/// report a descriptor for however the index is written to afterwards.
const CREATED_ENRICHED: [&str; 2] = ["title", "summary"];

/// The value standing at a `/`-separated path of the reported document.
fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
    let mut node = document;
    for section in path.split('/') {
        node = node.get(section)?;
    }
    Some(node)
}

/// The text standing at that path, and `None` where nothing or a non-text value stands there.
fn text(document: &Value, path: &str) -> Option<String> {
    at(document, path).and_then(Value::as_str).map(str::to_string)
}

/// The write a case makes to the index AFTER it was created, each a writer of its own: the
/// data plane's alias actions, its settings API, its mapping API and a document write, and
/// the control plane's own update.
enum Later {
    /// Nothing at all — the baseline every other row is read against.
    Nothing,
    /// An alias added through `POST /_aliases`.
    Alias(&'static str),
    /// A dynamic setting written through `PUT /{index}/_settings`.
    Setting(&'static str, &'static str),
    /// A plain property mapped through `PUT /{index}/_mapping`.
    Mapping(&'static str),
    /// A document written into the index.
    Document,
    /// A further property enriched through `UpdateIndex`.
    Enriched(&'static str),
}

/// One case: the index it drives, the write it makes after the create, the aliases the read
/// must then report and the extra settings and enriched properties it must report beside the
/// ones the create settled.
struct Row {
    case: &'static str,
    index: &'static str,
    later: Later,
    aliases: Value,
    settings: Vec<(&'static str, &'static str)>,
    enriched: Vec<&'static str>,
}

/// The table: one row per writer of an index, so a read is taken after each of them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no later write at all",
            index: "written-once",
            later: Later::Nothing,
            aliases: json!({}),
            settings: vec![],
            enriched: CREATED_ENRICHED.to_vec(),
        },
        Row {
            case: "an alias added through the alias actions",
            index: "aliased-after-the-create",
            later: Later::Alias("current"),
            aliases: json!({ "current": {} }),
            settings: vec![],
            enriched: CREATED_ENRICHED.to_vec(),
        },
        Row {
            case: "a dynamic setting written through the settings API",
            index: "resettled-index",
            later: Later::Setting("refresh_interval", "30s"),
            aliases: json!({}),
            settings: vec![("refresh_interval", "30s")],
            enriched: CREATED_ENRICHED.to_vec(),
        },
        Row {
            case: "a property mapped through the mapping API",
            index: "remapped-index",
            later: Later::Mapping("level"),
            aliases: json!({}),
            settings: vec![],
            enriched: CREATED_ENRICHED.to_vec(),
        },
        Row {
            case: "a document written into the index",
            index: "written-into-index",
            later: Later::Document,
            aliases: json!({}),
            settings: vec![],
            enriched: CREATED_ENRICHED.to_vec(),
        },
        Row {
            case: "a further property enriched by an update",
            index: "further-enriched-index",
            later: Later::Enriched("body"),
            aliases: json!({}),
            settings: vec![],
            enriched: vec!["title", "summary", "body"],
        },
    ]
}

/// The schema every case creates its index with: two properties configured for automatic
/// semantic enrichment beside a plain one.
fn created_schema() -> Value {
    let properties: serde_json::Map<String, Value> = CREATED_ENRICHED
        .iter()
        .map(|property| {
            (
                (*property).to_string(),
                json!({ "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }),
            )
        })
        .chain([("kind".to_string(), json!({ "type": "keyword" }))])
        .collect();
    json!({ "mappings": { "properties": properties } })
}

/// A one-member JSON object, for a member whose NAME a row carries rather than spells.
fn named_member(name: &str, value: Value) -> Value {
    Value::Object(::serde_json::Map::from_iter([(name.to_string(), value)]))
}

/// Make the row's later write, asserting the writer accepted it — a case asserts what the
/// read reports after a write that LANDED, so a write the emulator refused cannot read as
/// the rule holding.
async fn write_later(emulator: &Emulator, row: &Row) {
    let host = endpoint_of(emulator, DOMAIN);
    let index = row.index;
    let (expected, answer) = match &row.later {
        Later::Nothing => return,
        Later::Alias(alias) => (
            200,
            rest(
                emulator,
                DEFAULT_ACCESS_KEY_ID,
                &host,
                "POST",
                "/_aliases",
                Some(json!({
                    "actions": [{ "add": { "index": index, "alias": alias } }]
                })),
            )
            .await,
        ),
        Later::Setting(name, value) => (
            200,
            rest(
                emulator,
                DEFAULT_ACCESS_KEY_ID,
                &host,
                "PUT",
                &format!("/{index}/_settings"),
                Some(json!({ "index": named_member(name, json!(value)) })),
            )
            .await,
        ),
        Later::Mapping(property) => (
            200,
            rest(
                emulator,
                DEFAULT_ACCESS_KEY_ID,
                &host,
                "PUT",
                &format!(
                    "/{index}/_mapping"
                ),
                Some(json!({
                    "properties": named_member(property, json!({ "type": "keyword" }))
                })),
            )
            .await,
        ),
        Later::Document => (
            201,
            rest(
                emulator,
                DEFAULT_ACCESS_KEY_ID,
                &host,
                "PUT",
                &format!("/{index}/_doc/1"),
                Some(json!({ "title": "a written document" })),
            )
            .await,
        ),
        Later::Enriched(property) => {
            let enriched = named_member(
                property,
                json!({ "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }),
            );
            updated_index(
                emulator,
                DOMAIN,
                index,
                &json!({ "mappings": { "properties": enriched } }),
                row.case,
            )
            .await;
            return;
        }
    };
    assert_eq!(
        answer.status, expected,
        "case {}: expected the later write to be accepted with {expected}, got {} with {:?}",
        row.case, answer.status, answer.body
    );
}

/// Whether `value` is written as a string of digits — the form the members the cluster fills
/// in that count something carry ("settings are returned as strings").
fn is_digits(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value.chars().all(|digit| digit.is_ascii_digit()))
}

/// RULE: the whole document stands in the answer — the aliases the row expects, the enrichment
/// descriptor of every property the row enriched, and the settings block with the layout, the
/// enrichment pipelines, the settings the writes named and the members the cluster fills in.
fn assert_whole_document(document: &Value, row: &Row) {
    let case = row.case;
    for section in ["aliases", "mappings", "settings"] {
        assert!(
            at(document, section).is_some_and(Value::is_object),
            "case {case}: expected the {section} section, got {:?}",
            at(document, section)
        );
    }
    assert_eq!(
        at(document, "aliases"),
        Some(&row.aliases),
        "case {case}: expected the aliases {:?}, got {:?}",
        row.aliases,
        at(document, "aliases")
    );

    for property in &row.enriched {
        let configuration = format!("mappings/properties/{property}/{PROPERTY_ENRICHMENT}");
        assert_eq!(
            text(document, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
            Some(embedding_field(property).as_str()),
            "case {case}: expected {property} to report its embedding field, got {:?}",
            at(document, &configuration)
        );
        assert_eq!(
            text(document, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
            Some(DEFAULT_LANGUAGE_OPTION),
            "case {case}: expected {property} to report its language option, got {:?}",
            at(document, &configuration)
        );
    }
    assert!(
        at(
            document,
            &format!("mappings/properties/kind/{PROPERTY_ENRICHMENT}")
        )
        .is_none(),
        "case {case}: expected no descriptor for a property asking for no enrichment, got {:?}",
        at(document, "mappings/properties/kind")
    );

    // The layout the index was cut with, the pipelines its enrichment runs through and every
    // setting the row's own write named, each as the text a setting is held as.
    let expected: Vec<(String, String)> = [
        (
            "number_of_shards".to_string(),
            CREATED_NUMBER_OF_SHARDS.to_string(),
        ),
        (
            "number_of_replicas".to_string(),
            CREATED_NUMBER_OF_REPLICAS.to_string(),
        ),
        (
            "replication/type".to_string(),
            CREATED_REPLICATION_TYPE.to_string(),
        ),
        (PROVIDED_NAME.to_string(), row.index.to_string()),
        ("default_pipeline".to_string(), ingest_pipeline_id(row.index)),
        (
            "search/default_pipeline".to_string(),
            search_pipeline_id(row.index),
        ),
    ]
    .into_iter()
    .chain(
        row.settings
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    )
    .collect();
    for (setting, value) in expected {
        let path = format!("settings/index/{setting}");
        assert_eq!(
            text(document, &path).as_deref(),
            Some(value.as_str()),
            "case {case}: expected {setting} reported as {value:?}, got {:?}",
            at(document, &path)
        );
    }

    // And the members the cluster fills in itself, each a function of the index's record.
    assert!(
        text(document, &format!("settings/index/{UUID}")).is_some_and(|id| !id.is_empty()),
        "case {case}: expected the id the cluster gave the index, got {:?}",
        at(document, "settings/index")
    );
    assert!(
        is_digits(text(document, &format!("settings/index/{CREATION_DATE}")).as_deref()),
        "case {case}: expected the creation instant in epoch milliseconds, got {:?}",
        at(document, &format!("settings/index/{CREATION_DATE}"))
    );
    let build = format!("settings/index/{SETTING_VERSION}/{VERSION_CREATED}");
    assert!(
        is_digits(text(document, &build).as_deref()),
        "case {case}: expected the engine build the index was created on, got {:?}",
        at(document, &build)
    );
}

#[tokio::test]
async fn the_read_serves_the_whole_document_after_every_other_write_to_the_index() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &created_schema(), row.case).await;
        write_later(&emulator, &row).await;

        let read = get(&emulator, DOMAIN, row.index).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected GetIndex to answer 200, got {} with {:?}",
            row.case, read.status, read.body
        );
        let document = read.body["IndexSchema"][row.index].clone();
        assert_whole_document(&document, &row);

        // A read reports, it does not change: the next caller is served the same document.
        let again = get(&emulator, DOMAIN, row.index).await;
        assert_eq!(
            again.body["IndexSchema"][row.index], document,
            "case {}: expected a second read to serve the same document, got {:?}",
            row.case, again.body
        );
    }
}
