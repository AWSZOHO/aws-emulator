// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the INDEX DOCUMENT the modelled index read serves: what
//! `GetIndex` reports for an index of a domain, beside what the index-management writes
//! persisted for it.
//!
//! Every case drives the real wire path — a `restJson1` request through the multi-service
//! router into the mounted service for the control plane, and the domain's own published
//! address for the data plane — so what is asserted is what a client sees.
//!
//! The rules asserted here, each over a TABLE of inputs rather than over one recorded call:
//!
//! * a read reports the index the way the engine's own index API reports one: keyed by the
//!   index's name, carrying `aliases` (an object, EMPTY for an index no alias names),
//!   `mappings` and `settings` — with the settings carrying the layout the create cut the
//!   index with, every setting the writes named, and the members the cluster fills in itself
//!   (the index's own name, its id, when it was created and the engine build it was created
//!   on), each as the TEXT a setting is held as;
//! * a property configured for automatic semantic enrichment carries the descriptor the
//!   SERVICE settles for it — the embedding field named after the property and the language
//!   the configuration asks for — for every enriched property of the index, whichever write
//!   enriched it and wherever in the mapping tree it stands, and for none that asks for no
//!   enrichment;
//! * an enriched index names the pipelines the enrichment runs through in its own settings,
//!   and the ingest pipeline of them is one the domain's cluster really holds — released
//!   with the index;
//! * the two reads of one index agree: the settings the modelled read reports are the ones
//!   the index's own settings API reports.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    index_uuid, CREATED_NUMBER_OF_REPLICAS, CREATED_NUMBER_OF_SHARDS, CREATED_REPLICATION_TYPE,
};

use super::domain_lifecycle::{Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_data_plane::{endpoint_of, rest};
use super::index_deletion::deleted_index;
use super::index_registry::{assert_schema_as_written, created_index, index_serving_domain};
use super::index_schema_updates::{read_schema, updated_index};

/// The domain every case of this suite drives, created and settled once per test.
const DOMAIN: &str = "schema-projection";

/// The value standing at a `/`-separated path of the reported document, so a case states one
/// expectation per member whatever the nesting around it.
fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
    let mut node = document;
    for section in path.split('/') {
        node = node.get(section)?;
    }
    Some(node)
}

/// The text standing at that path, and `None` where nothing or a non-text value stands
/// there.
fn text(document: &Value, path: &str) -> Option<String> {
    at(document, path)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// One create whose read-back document a case asserts: the index's name, the schema the
/// create carries and the settings the read must report for it, each by the dotted name it
/// has below the index section.
struct Projected {
    case: &'static str,
    index: &'static str,
    schema: Value,
    settings: Vec<(&'static str, String)>,
}

/// The projection table: one row per way the settings an index carries differ — a create
/// that names none at all, one that names the shard layout itself, one that names it in the
/// other spelling a client writes settings in, one that names a setting beside the layout,
/// and one that names the replication the layout otherwise defaults to.
fn projected_rows() -> Vec<Projected> {
    let cut_shards = CREATED_NUMBER_OF_SHARDS.to_string();
    let cut_copies = CREATED_NUMBER_OF_REPLICAS.to_string();
    vec![
        Projected {
            case: "a create naming no settings at all",
            index: "cut-by-the-service",
            schema: json!({ "mappings": { "properties": { "title": { "type": "text" } } } }),
            settings: vec![
                ("number_of_shards", cut_shards.clone()),
                ("number_of_replicas", cut_copies.clone()),
                ("replication.type", CREATED_REPLICATION_TYPE.to_string()),
            ],
        },
        Projected {
            case: "a create naming the shard layout itself",
            index: "cut-by-the-client",
            schema: json!({
                "settings": { "index": { "number_of_shards": 3, "number_of_replicas": 0 } },
                "mappings": { "properties": { "title": { "type": "text" } } }
            }),
            settings: vec![
                ("number_of_shards", "3".to_string()),
                ("number_of_replicas", "0".to_string()),
                ("replication.type", CREATED_REPLICATION_TYPE.to_string()),
            ],
        },
        Projected {
            case: "a create naming its settings directly, not under the index section",
            index: "direct-settings",
            schema: json!({ "settings": { "number_of_shards": 2 } }),
            settings: vec![
                ("number_of_shards", "2".to_string()),
                ("number_of_replicas", cut_copies.clone()),
            ],
        },
        Projected {
            case: "a create naming a setting beside the layout",
            index: "settings-beside-the-layout",
            schema: json!({
                "settings": { "index": { "knn": true, "refresh_interval": "30s" } }
            }),
            settings: vec![
                ("knn", "true".to_string()),
                ("refresh_interval", "30s".to_string()),
                ("number_of_shards", cut_shards.clone()),
            ],
        },
        Projected {
            case: "a create naming the replication type",
            index: "replicated-by-segment",
            schema: json!({ "settings": { "index": { "replication": { "type": "SEGMENT" } } } }),
            settings: vec![
                ("replication.type", "SEGMENT".to_string()),
                ("number_of_shards", cut_shards),
                ("number_of_replicas", cut_copies),
            ],
        },
    ]
}

#[tokio::test]
async fn a_read_reports_the_index_with_its_aliases_mappings_and_settings() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in projected_rows() {
        created_index(&emulator, DOMAIN, row.index, &row.schema, row.case).await;
        let reported = read_schema(&emulator, DOMAIN, row.index, row.case).await;

        // The three sections every read of an index carries, and the members the cluster
        // fills in beside the settings the writes wrote.
        assert_schema_as_written(&reported, row.index, &row.schema, row.case);
        assert_eq!(
            at(&reported, "aliases"),
            Some(&json!({})),
            "case {}: expected an empty aliases object for an index no alias names, got {:?}",
            row.case,
            at(&reported, "aliases")
        );
        assert_eq!(
            text(&reported, "settings/index/uuid"),
            Some(index_uuid(&domain_arn(&emulator), row.index)),
            "case {}: expected the id the cluster gives the index, got {reported:?}",
            row.case
        );

        // And every setting the row states, as the TEXT a setting is held as.
        for (setting, expected) in row.settings {
            let path = format!("settings/index/{}", setting.replace('.', "/"));
            assert_eq!(
                text(&reported, &path).as_deref(),
                Some(expected.as_str()),
                "case {}: expected {setting} to be {expected:?}, got {:?}",
                row.case,
                at(&reported, &path)
            );
        }
    }
}

/// The ARN the domain of this suite published, which its indexes' ids are derived from.
fn domain_arn(emulator: &Emulator) -> String {
    let store = emulator.store();
    let guard = store.lock();
    guard
        .domains
        .get(DOMAIN)
        .unwrap_or_else(|| panic!("expected the store to hold domain {DOMAIN}"))
        .arn
        .clone()
}

/// One property an enrichment case drives: where it stands in the mapping tree, the
/// configuration its mapping carries, and the descriptor the service must settle for it —
/// `None` for a property that asks for no enrichment at all.
struct Enriched {
    case: &'static str,
    /// The path of the property's own mapping below the reported `mappings` section.
    path: &'static str,
    /// The property's own name, which its embedding field is named after.
    property: &'static str,
    /// The language the read must report, or `None` where the property is not enriched.
    language: Option<String>,
}

#[tokio::test]
async fn every_enriched_property_carries_the_descriptor_the_service_settles_for_it() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    // The create enriches properties differing along what their configuration names, where
    // they stand in the mapping tree and whether they ask for enrichment at all: a bare
    // configuration, one naming its own language, one naming its own embedding field, a
    // sub-property of an object field, a multi-field, and a configuration turned off.
    let index = "enriched-index";
    let schema = json!({
        "mappings": {
            "properties": {
                "title": { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } },
                "abstract": {
                    "type": "text",
                    PROPERTY_ENRICHMENT: { "enabled": true, LANGUAGE_OPTION: "FRENCH" }
                },
                "byline": {
                    "type": "text",
                    PROPERTY_ENRICHMENT: { EMBEDDING_FIELD: "byline_vector" }
                },
                "article": {
                    "type": "object",
                    "properties": {
                        "body": { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }
                    }
                },
                "headline": {
                    "type": "text",
                    "fields": {
                        "raw": { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }
                    }
                },
                "footnote": { "type": "text", PROPERTY_ENRICHMENT: { "enabled": false } },
                "level": { "type": "keyword" }
            }
        }
    });
    created_index(&emulator, DOMAIN, index, &schema, "the enriched create").await;

    let rows = vec![
        Enriched {
            case: "a bare configuration",
            path: "properties/title",
            property: "title",
            language: Some(DEFAULT_LANGUAGE_OPTION.to_string()),
        },
        Enriched {
            case: "a configuration naming its own language",
            path: "properties/abstract",
            property: "abstract",
            language: Some("FRENCH".to_string()),
        },
        Enriched {
            case: "a configuration naming its own embedding field",
            path: "properties/byline",
            property: "byline",
            language: Some(DEFAULT_LANGUAGE_OPTION.to_string()),
        },
        Enriched {
            case: "a sub-property of an object field",
            path: "properties/article/properties/body",
            property: "body",
            language: Some(DEFAULT_LANGUAGE_OPTION.to_string()),
        },
        Enriched {
            case: "a multi-field of a mapped property",
            path: "properties/headline/fields/raw",
            property: "raw",
            language: Some(DEFAULT_LANGUAGE_OPTION.to_string()),
        },
        Enriched {
            case: "a configuration turned off",
            path: "properties/footnote",
            property: "footnote",
            language: None,
        },
    ];

    let reported = read_schema(&emulator, DOMAIN, index, "the enriched read").await;
    let mappings = at(&reported, "mappings")
        .cloned()
        .unwrap_or_else(|| panic!("expected a mappings section, got {reported:?}"));
    for row in &rows {
        let configuration = format!("{}/{PROPERTY_ENRICHMENT}", row.path);
        match &row.language {
            Some(language) => {
                let expected = if row.property == "byline" {
                    // A configuration that named its own embedding field keeps it: the
                    // service settles what the configuration leaves open, and nothing else.
                    "byline_vector".to_string()
                } else {
                    embedding_field(row.property)
                };
                assert_eq!(
                    text(&mappings, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
                    Some(expected.as_str()),
                    "case {}: expected the embedding field {expected:?}, got {:?}",
                    row.case,
                    at(&mappings, &configuration)
                );
                assert_eq!(
                    text(&mappings, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
                    Some(language.as_str()),
                    "case {}: expected the language {language:?}, got {:?}",
                    row.case,
                    at(&mappings, &configuration)
                );
            }
            None => assert!(
                at(&mappings, &format!("{configuration}/{EMBEDDING_FIELD}")).is_none(),
                "case {}: expected no embedding field for a property that asks for no \
                 enrichment, got {:?}",
                row.case,
                at(&mappings, &configuration)
            ),
        }
    }

    // A property that carries no configuration at all is reported exactly as it was mapped.
    assert_eq!(
        at(&mappings, "properties/level"),
        Some(&json!({ "type": "keyword" })),
        "case a property asking for no enrichment: expected the mapping as written, got {:?}",
        at(&mappings, "properties/level")
    );

    // The index names the pipelines the enrichment runs through, and the ingest pipeline of
    // them is one the domain's cluster really holds.
    assert_eq!(
        text(&reported, "settings/index/default_pipeline").as_deref(),
        Some(ingest_pipeline_id(index).as_str()),
        "case the enriched read: expected the ingest pipeline the enrichment installs, got \
         {reported:?}"
    );
    assert_eq!(
        text(&reported, "settings/index/search/default_pipeline").as_deref(),
        Some(search_pipeline_id(index).as_str()),
        "case the enriched read: expected the search pipeline the enrichment installs, got \
         {reported:?}"
    );
    let host = endpoint_of(&emulator, DOMAIN);
    let held = rest(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        &host,
        "GET",
        &format!("/_ingest/pipeline/{}", ingest_pipeline_id(index)),
        None,
    )
    .await;
    assert_eq!(
        held.status, 200,
        "case the enriched read: expected the cluster to hold the pipeline the settings name, \
         got {} with {:?}",
        held.status, held.body
    );

    // And it goes with the index it enriched.
    deleted_index(&emulator, DOMAIN, index, "the enriched delete").await;
    let gone = rest(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        &host,
        "GET",
        &format!("/_ingest/pipeline/{}", ingest_pipeline_id(index)),
        None,
    )
    .await;
    assert_eq!(
        gone.status, 404,
        "case the enriched delete: expected the pipeline released with the index, got {} with \
         {:?}",
        gone.status, gone.body
    );
}

#[tokio::test]
async fn an_update_enriching_a_second_property_leaves_the_first_ones_descriptor_in_place() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    // Enriched one property at a time, so each step adds one to the set rather than
    // replacing it: the create enriches the first, and each update the next.
    let index = "growing-enrichment";
    created_index(
        &emulator,
        DOMAIN,
        index,
        &json!({
            "mappings": {
                "properties": {
                    "title": { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }
                }
            }
        }),
        "the first enriched property",
    )
    .await;

    let mut enriched = vec!["title"];
    for property in ["summary", "body"] {
        updated_index(
            &emulator,
            DOMAIN,
            index,
            &json!({
                "mappings": {
                    "properties": {
                        property: { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }
                    }
                }
            }),
            property,
        )
        .await;
        enriched.push(property);

        let reported = read_schema(&emulator, DOMAIN, index, property).await;
        for enriched in &enriched {
            let configuration =
                format!("mappings/properties/{enriched}/{PROPERTY_ENRICHMENT}");
            assert_eq!(
                text(&reported, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
                Some(embedding_field(enriched).as_str()),
                "case {property}: expected {enriched} to keep its embedding field, got \
                 {reported:?}"
            );
            assert_eq!(
                text(&reported, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
                Some(DEFAULT_LANGUAGE_OPTION),
                "case {property}: expected {enriched} to keep its language, got {reported:?}"
            );
        }
        // The settings the create established are still the index's own, and the pipelines
        // the enrichment named are still named.
        assert_eq!(
            text(&reported, "settings/index/default_pipeline").as_deref(),
            Some(ingest_pipeline_id(index).as_str()),
            "case {property}: expected the ingest pipeline to survive the update, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn the_modelled_read_and_the_settings_api_report_one_indexs_settings_alike() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;
    let host = endpoint_of(&emulator, DOMAIN);

    for row in projected_rows() {
        created_index(&emulator, DOMAIN, row.index, &row.schema, row.case).await;
        let reported = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        let held = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &host,
            "GET",
            &format!("/{}/_settings", row.index),
            None,
        )
        .await;
        assert_eq!(
            held.status, 200,
            "case {}: expected the settings API to answer 200, got {} with {:?}",
            row.case, held.status, held.body
        );
        assert_eq!(
            at(&reported, "settings"),
            held.body[row.index].get("settings"),
            "case {}: expected the two reads of one index to report the same settings, got {:?} \
             and {:?}",
            row.case,
            at(&reported, "settings"),
            held.body[row.index].get("settings")
        );
    }
}

#[tokio::test]
async fn a_read_reports_the_aliases_that_point_at_the_index() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;
    let host = endpoint_of(&emulator, DOMAIN);

    let index = "aliased-index";
    created_index(
        &emulator,
        DOMAIN,
        index,
        &json!({ "mappings": { "properties": { "title": { "type": "text" } } } }),
        "the aliased create",
    )
    .await;
    let before = read_schema(&emulator, DOMAIN, index, "before the alias").await;
    assert_eq!(
        at(&before, "aliases"),
        Some(&json!({})),
        "case before the alias: expected an empty aliases object, got {before:?}"
    );

    // One alias per shape an action declares: a bare alias, and one carrying members of its
    // own beside the write flag.
    let added = rest(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        &host,
        "POST",
        "/_aliases",
        Some(json!({
            "actions": [
                { "add": { "index": index, "alias": "current" } },
                {
                    "add": {
                        "index": index,
                        "alias": "writable",
                        "is_write_index": true,
                        "routing": "shard-1"
                    }
                }
            ]
        })),
    )
    .await;
    assert_eq!(
        added.status, 200,
        "case the alias actions: expected 200, got {} with {:?}",
        added.status, added.body
    );

    let after = read_schema(&emulator, DOMAIN, index, "after the alias").await;
    assert_eq!(
        at(&after, "aliases/current"),
        Some(&json!({})),
        "case after the alias: expected the bare alias reported, got {after:?}"
    );
    assert_eq!(
        at(&after, "aliases/writable"),
        Some(&json!({ "routing": "shard-1", "is_write_index": true })),
        "case after the alias: expected the alias's own members reported, got {after:?}"
    );
}
