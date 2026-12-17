// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning that the document the modelled index read serves is a document a
//! client can READ BACK INTO the index — the reading the sibling suites leave open, because
//! each of them asserts what one read answers
//! ([`super::index_schema_projection`] the sections a write establishes,
//! [`super::index_schema_reported_settings_values`] what each settings value is worth,
//! [`super::index_schema_enriched_read_members`] the whole member set of an enriched index).
//!
//! The rule asserted, over a table of indexes rather than over one call: a read of one index
//! answers that index's whole record, keyed by the index's own name — `aliases` as an object
//! (empty for an index no alias names), `mappings` carrying the completed enrichment
//! descriptor (the embedding field and the language option) of EVERY property configured for
//! automatic semantic enrichment, and the `settings.index` block with the layout the index was
//! cut with, the pipelines its enrichment runs through and the members the cluster fills in
//! itself — and that record is INVARIANT under being written back: an update carrying the
//! mapping tree the read just served leaves the next read serving the identical document, so
//! a client that round-trips a read into an update loses none of it.
//!
//! The rows differ along whether the create named the index's own layout, how many properties
//! the index enriches, which write enriched each of them and what each configuration names, so
//! no row's expectation can be met by a case keyed to the shape of one request. The id, the
//! creation instant and the engine build are values the cluster draws per index and per
//! domain: the cases assert they are PRESENT, of the form a settings read carries them in and
//! unchanged by the round trip, never a literal.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::cluster_health::{
    NUMBER_OF_REPLICAS, NUMBER_OF_SHARDS,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CREATED_NUMBER_OF_REPLICAS, CREATED_NUMBER_OF_SHARDS, CREATED_REPLICATION_TYPE, CREATION_DATE,
    PROVIDED_NAME, SETTING_VERSION, UUID, VERSION_CREATED,
};

use super::domain_lifecycle::Emulator;
use super::index_registry::{created_index, index_serving_domain};
use super::index_schema_updates::{read_schema, updated_index};

/// The domain every case of this suite drives, created and settled once per test.
const DOMAIN: &str = "schema-round-trip";

/// The value standing at a `/`-separated path of the reported document, so a case states one
/// expectation per member whatever the nesting around it.
fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
    let mut node = document;
    for section in path.split('/') {
        node = node.get(section)?;
    }
    Some(node)
}

/// The text standing at that path, and `None` where nothing or a non-text value stands there.
fn text(document: &Value, path: &str) -> Option<String> {
    at(document, path)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Whether `value` is written as a string of digits — the form the members the cluster fills
/// in that count something carry, since every reported setting is the text that value spells.
fn is_digits(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value.chars().all(|digit| digit.is_ascii_digit()))
}

/// One property an index enriches: the configuration its mapping carries, and the descriptor
/// the read must then report for it.
struct Enriched {
    property: &'static str,
    configuration: Value,
    embedding: Option<&'static str>,
    language: &'static str,
}

/// An enrichment a client turns on by the flag alone, which the service names the embedding
/// field of after the property and analyses in the language it settles where none is named.
fn enabled(property: &'static str) -> Enriched {
    Enriched {
        property,
        configuration: json!({ "enabled": true }),
        embedding: None,
        language: DEFAULT_LANGUAGE_OPTION,
    }
}

/// The embedding field the read must report for `enriched`.
fn expected_embedding(enriched: &Enriched) -> String {
    enriched
        .embedding
        .map_or_else(|| embedding_field(enriched.property), str::to_string)
}

/// The mapping document enriching `properties`, as a write carries it: each property mapped as
/// text beside the configuration it asks for.
fn enriching(properties: &[&Enriched]) -> Value {
    let mapped: serde_json::Map<String, Value> = properties
        .iter()
        .map(|enriched| {
            (
                enriched.property.to_string(),
                json!({
                    "type": "text",
                    PROPERTY_ENRICHMENT: enriched.configuration.clone()
                }),
            )
        })
        .collect();
    json!({ "mappings": { "properties": mapped } })
}

/// One index whose served document a case asserts and then writes back: the layout its create
/// named (or none at all), the properties that create enriched, the properties later updates
/// enrich one at a time, and the layout the read must therefore report.
struct Row {
    case: &'static str,
    index: &'static str,
    layout: Option<Value>,
    created: Vec<Enriched>,
    updated: Vec<Enriched>,
    shards: String,
    replicas: String,
}

/// The table: one row per way an index comes to hold the layout and the enrichment it holds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create naming its own layout and enriching one property",
            index: "laid-out-and-enriched",
            layout: Some(json!({ NUMBER_OF_SHARDS: 5, NUMBER_OF_REPLICAS: 1 })),
            created: vec![enabled("title")],
            updated: Vec::new(),
            shards: "5".to_string(),
            replicas: "1".to_string(),
        },
        Row {
            case: "a second property enriched by a later update",
            index: "enriched-then-updated",
            layout: Some(json!({ NUMBER_OF_SHARDS: 2, NUMBER_OF_REPLICAS: 0 })),
            created: vec![enabled("title")],
            updated: vec![enabled("summary")],
            shards: "2".to_string(),
            replicas: "0".to_string(),
        },
        Row {
            case: "a create naming no layout, further properties enriched one update at a \
                   time, one of them naming its language",
            index: "enriched-stepwise",
            layout: None,
            created: vec![enabled("title")],
            updated: vec![
                Enriched {
                    property: "summary",
                    configuration: json!({ LANGUAGE_OPTION: "FRENCH" }),
                    embedding: None,
                    language: "FRENCH",
                },
                enabled("body"),
            ],
            shards: CREATED_NUMBER_OF_SHARDS.to_string(),
            replicas: CREATED_NUMBER_OF_REPLICAS.to_string(),
        },
        Row {
            case: "a configuration naming its own embedding field beside one the service \
                   names",
            index: "named-embedding",
            layout: Some(json!({ NUMBER_OF_SHARDS: 1 })),
            created: vec![
                enabled("title"),
                Enriched {
                    property: "byline",
                    configuration: json!({ EMBEDDING_FIELD: "byline_vector" }),
                    embedding: Some("byline_vector"),
                    language: DEFAULT_LANGUAGE_OPTION,
                },
            ],
            updated: Vec::new(),
            shards: "1".to_string(),
            replicas: CREATED_NUMBER_OF_REPLICAS.to_string(),
        },
    ]
}

/// The schema the row's create carries: the layout it names, where it names one, beside the
/// mappings enriching the properties the create enriches.
fn created_schema(row: &Row) -> Value {
    let mut schema = enriching(&row.created.iter().collect::<Vec<_>>());
    if let Some(layout) = &row.layout {
        schema["settings"] = json!({ "index": layout.clone() });
    }
    schema
}

/// RULE: the whole record stands in the document the read serves — the aliases of an index no
/// alias names, the descriptor of every property enriched so far, and the settings block with
/// the layout, the enrichment pipelines and the members the cluster fills in itself.
fn assert_whole_record(document: &Value, row: &Row, enriched: &[&Enriched], stage: &str) {
    let case = format!("{} ({stage})", row.case);
    for section in ["aliases", "mappings", "settings"] {
        assert!(
            at(document, section).is_some_and(Value::is_object),
            "case {case}: expected the {section} section as an object, got {:?}",
            at(document, section)
        );
    }
    assert_eq!(
        at(document, "aliases"),
        Some(&json!({})),
        "case {case}: expected an empty aliases object for an index no alias names, got {:?}",
        at(document, "aliases")
    );

    for enriched in enriched {
        let configuration =
            format!("mappings/properties/{}/{PROPERTY_ENRICHMENT}", enriched.property);
        let expected = expected_embedding(enriched);
        assert_eq!(
            text(document, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
            Some(expected.as_str()),
            "case {case}: expected {} to carry the embedding field {expected:?}, got {:?}",
            enriched.property,
            at(document, &configuration)
        );
        assert_eq!(
            text(document, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
            Some(enriched.language),
            "case {case}: expected {} to carry the language {:?}, got {:?}",
            enriched.property,
            enriched.language,
            at(document, &configuration)
        );
    }

    // Every settings member whose value FOLLOWS from the index's own record.
    let derived = [
        (PROVIDED_NAME.to_string(), row.index.to_string()),
        (NUMBER_OF_SHARDS.to_string(), row.shards.clone()),
        (NUMBER_OF_REPLICAS.to_string(), row.replicas.clone()),
        (
            "replication/type".to_string(),
            CREATED_REPLICATION_TYPE.to_string(),
        ),
        ("default_pipeline".to_string(), ingest_pipeline_id(row.index)),
        (
            "search/default_pipeline".to_string(),
            search_pipeline_id(row.index),
        ),
    ];
    for (member, expected) in derived {
        let path = format!("settings/index/{member}");
        assert_eq!(
            text(document, &path).as_deref(),
            Some(expected.as_str()),
            "case {case}: expected {member} reported as {expected:?}, got {:?}",
            at(document, &path)
        );
    }

    // And the members the cluster DRAWS: present, and of the form a settings read carries
    // them in — the id as text, the creation instant and the engine build as decimals.
    assert!(
        text(document, &format!("settings/index/{UUID}")).is_some_and(|id| !id.is_empty()),
        "case {case}: expected the id the cluster gave the index, got {:?}",
        at(document, &format!("settings/index/{UUID}"))
    );
    for member in [
        CREATION_DATE.to_string(),
        format!("{SETTING_VERSION}/{VERSION_CREATED}"),
    ] {
        let path = format!("settings/index/{member}");
        assert!(
            is_digits(text(document, &path).as_deref()),
            "case {case}: expected {member} reported as the text of a decimal, got {:?}",
            at(document, &path)
        );
    }
}

#[tokio::test]
async fn an_indexs_whole_record_is_served_at_every_stage_and_survives_being_written_back() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &created_schema(&row), row.case).await;

        // The read after the create, and the read after each further enrichment: the whole
        // record every time, with the properties enriched SO FAR.
        let mut enriched: Vec<&Enriched> = row.created.iter().collect();
        let mut document = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        assert_whole_record(&document, &row, &enriched, "after the create");

        for property in &row.updated {
            updated_index(
                &emulator,
                DOMAIN,
                row.index,
                &enriching(&[property]),
                row.case,
            )
            .await;
            enriched.push(property);
            document = read_schema(&emulator, DOMAIN, row.index, row.case).await;
            assert_whole_record(
                &document,
                &row,
                &enriched,
                "after enriching a further property",
            );
        }

        // And the record is invariant under being written back: an update carrying the
        // mapping tree the read just served — the one section an update writes — leaves the
        // next read serving the identical document, so nothing a client round-trips is lost.
        let served_mappings = at(&document, "mappings")
            .cloned()
            .unwrap_or_else(|| panic!("case {}: expected a mappings section", row.case));
        updated_index(
            &emulator,
            DOMAIN,
            row.index,
            &json!({ "mappings": served_mappings }),
            row.case,
        )
        .await;

        let again = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        assert_whole_record(&again, &row, &enriched, "after the round trip");
        assert_eq!(
            again, document,
            "case {}: expected the document the read served to survive being written back, \
             got {again:?}",
            row.case
        );
    }
}
