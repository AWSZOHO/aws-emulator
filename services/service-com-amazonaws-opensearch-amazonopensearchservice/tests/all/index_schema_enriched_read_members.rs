// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning the WHOLE member set the modelled index read serves for a
//! SEMANTICALLY ENRICHED index — the one reading the sibling suites leave open, because each
//! of them asserts one section of that document at a time
//! ([`super::index_schema_projection`] the sections a write establishes,
//! [`super::index_schema_reported_settings_values`] what each settings value is worth).
//!
//! The rule asserted, over a table of indexes rather than over one call: a read of one index
//! reports that index's document keyed by the index's own name, and that document carries, in
//! ONE answer,
//!
//! * `aliases` as an object, EMPTY for an index no alias names rather than a member a client
//!   has to test for;
//! * `settings.index` carrying every member the index holds — the layout and the replication
//!   the create settled, the ingest and search pipelines the enrichment attached, and the
//!   members the cluster fills in itself (the name the index was created under, the id the
//!   cluster gave it, when it was created and the engine build it was created on) — each as
//!   the TEXT a setting is held as, and each derived from the index's own record;
//! * `mappings` carrying, for EVERY property the index enriches, the descriptor the service
//!   settles for it: the field the enrichment writes the property's encoding into and the
//!   language it analyses the property in.
//!
//! The rows differ along how many properties the index enriches, which write enriched them
//! (the create, a later update, several updates one at a time) and what each configuration
//! names, so no row's expectation can be met by a case keyed to the shape of one request.
//!
//! The id, the creation instant and the engine build are values the cluster draws per index
//! and per domain: the cases assert they are PRESENT and of the form a settings read carries
//! them in, never a literal.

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
const DOMAIN: &str = "enriched-read-members";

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

/// One property an index enriches: its name, the configuration its mapping carries and the
/// language the read must then report for it.
struct Enriched {
    property: &'static str,
    configuration: Value,
    language: &'static str,
}

/// The mapping document enriching `properties`, as a write carries it.
fn enriching(properties: &[Enriched]) -> Value {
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

/// One index whose read-back document a case asserts: the properties the create enriches and
/// the ones later updates enrich, one update per property.
struct Row {
    case: &'static str,
    index: &'static str,
    created: Vec<Enriched>,
    updated: Vec<Enriched>,
}

/// An enrichment a client turns on by the flag the configuration carries, in the language the
/// service settles where none is named.
fn enabled(property: &'static str) -> Enriched {
    Enriched {
        property,
        configuration: json!({ "enabled": true }),
        language: DEFAULT_LANGUAGE_OPTION,
    }
}

/// The table: one row per way an index comes to enrich the properties it enriches.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one property enriched by the create",
            index: "enriched-by-the-create",
            created: vec![enabled("title")],
            updated: Vec::new(),
        },
        Row {
            case: "a second property enriched by a later update",
            index: "enriched-again",
            created: vec![enabled("title")],
            updated: vec![enabled("summary")],
        },
        Row {
            case: "further properties enriched one update at a time, one naming its language",
            index: "enriched-one-at-a-time",
            created: vec![enabled("title")],
            updated: vec![
                Enriched {
                    property: "summary",
                    configuration: json!({ LANGUAGE_OPTION: "FRENCH" }),
                    language: "FRENCH",
                },
                enabled("body"),
            ],
        },
        Row {
            case: "every property enriched by one create, one of them asking by the section \
                   alone",
            index: "enriched-at-once",
            created: vec![
                enabled("title"),
                enabled("summary"),
                Enriched {
                    property: "abstract",
                    configuration: json!({}),
                    language: DEFAULT_LANGUAGE_OPTION,
                },
            ],
            updated: Vec::new(),
        },
    ]
}

/// Whether `value` is written the way a settings read carries a number: as the TEXT of a
/// decimal, which is what makes a client's `settings.index` block parseable at all.
fn is_decimal_text(value: Option<&String>) -> bool {
    value.is_some_and(|text| !text.is_empty() && text.chars().all(|digit| digit.is_ascii_digit()))
}

#[tokio::test]
async fn an_enriched_index_is_read_back_with_its_aliases_settings_and_every_descriptor() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &enriching(&row.created), row.case).await;
        for property in &row.updated {
            updated_index(
                &emulator,
                DOMAIN,
                row.index,
                &enriching(std::slice::from_ref(property)),
                row.case,
            )
            .await;
        }

        let reported = read_schema(&emulator, DOMAIN, row.index, row.case).await;

        // The aliases of an index no alias names: an empty object, present.
        assert_eq!(
            at(&reported, "aliases"),
            Some(&json!({})),
            "case {}: expected an empty aliases object, got {:?}",
            row.case,
            at(&reported, "aliases")
        );

        // Every member of the settings block whose value FOLLOWS from the index's record.
        let derived = [
            (PROVIDED_NAME, row.index.to_string()),
            (NUMBER_OF_SHARDS, CREATED_NUMBER_OF_SHARDS.to_string()),
            (NUMBER_OF_REPLICAS, CREATED_NUMBER_OF_REPLICAS.to_string()),
            ("replication/type", CREATED_REPLICATION_TYPE.to_string()),
            ("default_pipeline", ingest_pipeline_id(row.index)),
            ("search/default_pipeline", search_pipeline_id(row.index)),
        ];
        for (member, expected) in derived {
            let path = format!("settings/index/{member}");
            assert_eq!(
                text(&reported, &path).as_deref(),
                Some(expected.as_str()),
                "case {}: expected {member} reported as {expected:?}, got {:?}",
                row.case,
                at(&reported, &path)
            );
        }

        // And the three the cluster DRAWS: present, and of the form a settings read carries
        // them in — the id as text, the creation instant and the engine build as decimals.
        let id = text(&reported, &format!("settings/index/{UUID}"));
        assert!(
            id.as_ref().is_some_and(|id| !id.is_empty()),
            "case {}: expected the id the cluster gave the index, got {:?}",
            row.case,
            at(&reported, &format!("settings/index/{UUID}"))
        );
        for member in [
            CREATION_DATE.to_string(),
            format!("{SETTING_VERSION}/{VERSION_CREATED}"),
        ] {
            let path = format!("settings/index/{member}");
            assert!(
                is_decimal_text(text(&reported, &path).as_ref()),
                "case {}: expected {member} reported as the text of a decimal, got {:?}",
                row.case,
                at(&reported, &path)
            );
        }

        // The descriptor of EVERY property the index enriches, whichever write enriched it.
        for enriched in row.created.iter().chain(row.updated.iter()) {
            let property = enriched.property;
            let configuration = format!("mappings/properties/{property}/{PROPERTY_ENRICHMENT}");
            let expected = embedding_field(property);
            assert_eq!(
                text(&reported, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
                Some(expected.as_str()),
                "case {}: expected {property} to carry the embedding field {expected:?}, got {:?}",
                row.case,
                at(&reported, &configuration)
            );
            assert_eq!(
                text(&reported, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
                Some(enriched.language),
                "case {}: expected {property} to carry the language {:?}, got {:?}",
                row.case,
                enriched.language,
                at(&reported, &configuration)
            );
        }
    }
}
