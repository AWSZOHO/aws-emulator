// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning the MEMBERSHIP of the document the modelled index read serves:
//! which sections `GetIndex` reports for an index, and which members stand inside them.
//!
//! The sibling suite [`super::index_schema_projection`] asserts what each reported member is
//! worth; these cases assert that none of them can go MISSING — the whole `settings.index`
//! block, the `aliases` object and the enrichment descriptor of EVERY enriched property are
//! part of the document a read serves, so a projection that reported mappings only would
//! fail here whatever the index was created with.
//!
//! The rules asserted, each over a table rather than over one call:
//!
//! * a read reports exactly one index, keyed by the name it was asked about, carrying the
//!   three sections the engine's own index API carries — `aliases` (an object, empty for an
//!   index no alias names), `mappings` and `settings`;
//! * `settings.index` holds exactly the members the index's own configuration accounts for:
//!   the layout the create cut it with, every setting the create named, the pipelines an
//!   ENRICHED index is wired to, and the members the cluster fills in itself (the name it was
//!   created under, its id, when it was created and the engine build it was created on);
//! * every property whose mapping asks for automatic semantic enrichment carries its
//!   descriptor — the embedding field and the language option — whether the index enriches
//!   one property or several, and whether the enrichment was configured by the create or by a
//!   later update; a property that asks for none carries no descriptor at all;
//! * the read changes nothing: two reads of one index report the same document.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};

use super::domain_lifecycle::Emulator;
use super::index_registry::{created_index, get, index_serving_domain};
use super::index_schema_updates::{read_schema, updated_index};

/// The domain every case of this suite drives.
const DOMAIN: &str = "schema-document";

/// The sections the engine's own read of one index carries, and which the modelled read
/// therefore carries too.
const SECTIONS: [&str; 3] = ["aliases", "mappings", "settings"];

/// The members of `settings.index` the cluster fills in for every index, whatever it was
/// created with: the name it was created under, the id the cluster gave it, when it was
/// created and the engine build it was created on.
const CLUSTER_FILLED: [&str; 4] = ["provided_name", "uuid", "creation_date", "version"];

/// The members of `settings.index` naming the layout an index is cut with — each settled by
/// the create where the schema names none.
const LAYOUT: [&str; 3] = ["number_of_shards", "number_of_replicas", "replication"];

/// The members of `settings.index` naming the pipelines an ENRICHED index's writes and
/// searches are routed through.
const ENRICHMENT_PIPELINES: [&str; 2] = ["default_pipeline", "search"];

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

/// The member names of the object standing at that path, in order.
fn members(document: &Value, path: &str) -> BTreeSet<String> {
    at(document, path)
        .and_then(Value::as_object)
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default()
}

/// One index whose reported document a case asserts: the schema the create carries, the
/// properties the index must report an enrichment descriptor for, and the settings its
/// `settings.index` block must hold beside the layout and the cluster-filled members.
struct Row {
    case: &'static str,
    index: &'static str,
    schema: Value,
    enriched: Vec<&'static str>,
    plain: Vec<&'static str>,
    named_settings: Vec<&'static str>,
}

/// A text property, enriched or not, as a create maps one.
fn property(enriched: bool) -> Value {
    if enriched {
        json!({ "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } })
    } else {
        json!({ "type": "text" })
    }
}

/// The table: one row per way the document's membership can differ — an index enriching
/// nothing, one enriching a single property, one enriching several beside plain ones, and one
/// whose create names settings of its own beside the layout.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an index enriching nothing",
            index: "plain-index",
            schema: json!({ "mappings": { "properties": { "title": property(false) } } }),
            enriched: vec![],
            plain: vec!["title"],
            named_settings: vec![],
        },
        Row {
            case: "an index enriching one property",
            index: "one-enriched",
            schema: json!({
                "mappings": { "properties": { "title": property(true), "level": property(false) } }
            }),
            enriched: vec!["title"],
            plain: vec!["level"],
            named_settings: vec![],
        },
        Row {
            case: "an index enriching several properties",
            index: "many-enriched",
            schema: json!({
                "mappings": {
                    "properties": {
                        "title": property(true),
                        "summary": property(true),
                        "body": property(true),
                        "level": property(false)
                    }
                }
            }),
            enriched: vec!["title", "summary", "body"],
            plain: vec!["level"],
            named_settings: vec![],
        },
        Row {
            case: "an enriched index whose create names settings of its own",
            index: "configured-enriched",
            schema: json!({
                "settings": {
                    "index": { "number_of_shards": 3, "refresh_interval": "30s", "knn": true }
                },
                "mappings": { "properties": { "title": property(true) } }
            }),
            enriched: vec!["title"],
            plain: vec![],
            named_settings: vec!["refresh_interval", "knn"],
        },
    ]
}

/// The member names `settings.index` must hold for a row.
fn expected_settings(row: &Row) -> BTreeSet<String> {
    let mut expected: BTreeSet<String> = LAYOUT
        .iter()
        .chain(CLUSTER_FILLED.iter())
        .chain(row.named_settings.iter())
        .map(|name| (*name).to_string())
        .collect();
    if !row.enriched.is_empty() {
        expected.extend(
            ENRICHMENT_PIPELINES
                .iter()
                .map(|name| (*name).to_string()),
        );
    }
    expected
}

/// RULE, asserted per row: every enriched property of `document` carries its descriptor, and
/// no property that asks for no enrichment carries one.
fn assert_enrichment(document: &Value, row: &Row, case: &str) {
    for enriched in &row.enriched {
        let configuration = format!("mappings/properties/{enriched}/{PROPERTY_ENRICHMENT}");
        assert_eq!(
            text(document, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
            Some(embedding_field(enriched).as_str()),
            "case {case}: expected {enriched} to report its embedding field, got {:?}",
            at(document, &configuration)
        );
        assert_eq!(
            text(document, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
            Some(DEFAULT_LANGUAGE_OPTION),
            "case {case}: expected {enriched} to report its language option, got {:?}",
            at(document, &configuration)
        );
    }
    for plain in &row.plain {
        let configuration = format!("mappings/properties/{plain}/{PROPERTY_ENRICHMENT}");
        assert!(
            at(document, &configuration).is_none(),
            "case {case}: expected no enrichment descriptor for {plain}, got {:?}",
            at(document, &configuration)
        );
    }
}

#[tokio::test]
async fn a_read_reports_every_section_and_settings_member_of_the_index() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &row.schema, row.case).await;
        let read = get(&emulator, DOMAIN, row.index).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected GetIndex to answer 200, got {} with {:?}",
            row.case, read.status, read.body
        );

        // The answer reports exactly the index it was asked about, keyed by its name.
        assert_eq!(
            members(&read.body, "IndexSchema"),
            BTreeSet::from([row.index.to_string()]),
            "case {}: expected the document keyed by the index's own name, got {:?}",
            row.case,
            read.body.get("IndexSchema")
        );

        let document = read.body["IndexSchema"][row.index].clone();
        for section in SECTIONS {
            assert!(
                at(&document, section).is_some_and(Value::is_object),
                "case {}: expected the {section} section, got {:?}",
                row.case,
                at(&document, section)
            );
        }
        assert_eq!(
            at(&document, "aliases"),
            Some(&json!({})),
            "case {}: expected an empty aliases object for an index no alias names, got {:?}",
            row.case,
            at(&document, "aliases")
        );

        // Every member the index's configuration accounts for, and nothing beside them.
        assert_eq!(
            members(&document, "settings/index"),
            expected_settings(&row),
            "case {}: expected the settings block the index's configuration accounts for, got \
             {:?}",
            row.case,
            at(&document, "settings/index")
        );
        assert_enrichment(&document, &row, row.case);

        // The pipelines an enriched index is wired to are the ones the enrichment names.
        if !row.enriched.is_empty() {
            assert_eq!(
                text(&document, "settings/index/default_pipeline").as_deref(),
                Some(ingest_pipeline_id(row.index).as_str()),
                "case {}: expected the index wired to its ingest pipeline, got {:?}",
                row.case,
                at(&document, "settings/index")
            );
            assert_eq!(
                text(&document, "settings/index/search/default_pipeline").as_deref(),
                Some(search_pipeline_id(row.index).as_str()),
                "case {}: expected the index wired to its search pipeline, got {:?}",
                row.case,
                at(&document, "settings/index")
            );
        }

        // A read reports, it does not change: the next caller sees the same document.
        let again = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        assert_eq!(
            again, document,
            "case {}: expected a second read to report the same document, got {again:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_document_grows_an_enrichment_descriptor_for_every_property_an_update_enriches() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    // One enriched property per write, so each read is taken with a different number of
    // enriched properties in the index: the descriptor of every one of them stands in the
    // document, not only of the first.
    let index = "enriched-by-updates";
    created_index(
        &emulator,
        DOMAIN,
        index,
        &json!({ "mappings": { "properties": { "title": property(true) } } }),
        "the create",
    )
    .await;

    let mut row = Row {
        case: "the create",
        index: "enriched-by-updates",
        schema: Value::Null,
        enriched: vec!["title"],
        plain: vec![],
        named_settings: vec![],
    };
    for added in ["summary", "body"] {
        updated_index(
            &emulator,
            DOMAIN,
            index,
            &json!({ "mappings": { "properties": { added: property(true) } } }),
            added,
        )
        .await;
        row.enriched.push(added);

        let document = read_schema(&emulator, DOMAIN, index, added).await;
        assert_enrichment(&document, &row, added);
        assert_eq!(
            members(&document, "settings/index"),
            expected_settings(&row),
            "case {added}: expected the settings block to survive the update, got {:?}",
            at(&document, "settings/index")
        );
        assert_eq!(
            at(&document, "aliases"),
            Some(&json!({})),
            "case {added}: expected the aliases object to survive the update, got {document:?}"
        );
    }
}
