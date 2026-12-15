// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning that the modelled index read serves the whole document —
//! `mappings`, `settings` and `aliases` — for a property an index comes to enrich through an
//! update that maps it DEEPER in the mapping tree than the top level.
//!
//! The sibling suites drive the other halves of the same rule: which members the document
//! carries for an index enriched at the top level ([`super::index_schema_enriched_read_members`]),
//! what each of its settings values is worth ([`super::index_schema_reported_settings_values`]),
//! where a CREATE may place an enriched property ([`super::index_schema_projection`]) and that
//! the document survives every other writer of an index
//! ([`super::index_schema_document_after_later_writes`]). What is left open there, and asserted
//! here, is the combination of the two: enrichment configured by a later update on a property
//! that stands below another one.
//!
//! The rule, over a table rather than one call: a read of an index reports that index's
//! document keyed by its own name, carrying `aliases` (an empty object for an index no alias
//! names), `mappings` with the descriptor the service settles for EVERY property configured for
//! automatic semantic enrichment — the field the enrichment writes the property's encoding into
//! and the language it analyses it in — wherever in the mapping tree that property stands and
//! whichever write configured it, and the whole `settings.index` block, including the pipelines
//! an enriched index is wired to.
//!
//! The rows differ along where the update places the enriched property (an object field's
//! sub-property, a multi-field of a mapped property, a sub-property of an object field the
//! update itself adds, a sub-property two levels down) and along what its configuration names,
//! so no row's expectation can be met by a case keyed to the shape of one request.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CREATION_DATE, PROVIDED_NAME, SETTING_VERSION, UUID, VERSION_CREATED,
};

use super::domain_lifecycle::Emulator;
use super::index_registry::{created_index, index_serving_domain};
use super::index_schema_updates::{read_schema, updated_index};

/// The domain every case of this suite drives, created and settled once per test.
const DOMAIN: &str = "nested-enrichment";

/// The property the CREATE of every case enriches, at the top level: the descriptor the read
/// must keep reporting for it however the update below extends the mappings.
const CREATED_ENRICHED: &str = "title";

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

/// One descriptor a read must report: the path of the property's own mapping below the
/// reported `mappings` section, the field the enrichment writes its encoding into and the
/// language it analyses it in.
struct Descriptor {
    path: String,
    embedding: String,
    language: &'static str,
}

/// The descriptor the service settles for a property it enriches in the language it settles
/// where the configuration names none.
fn settled(path: &str, property: &str) -> Descriptor {
    Descriptor {
        path: path.to_string(),
        embedding: embedding_field(property),
        language: DEFAULT_LANGUAGE_OPTION,
    }
}

/// One case: the index it drives, the mappings its update adds and every descriptor the read
/// must then report, the create's own among them.
struct Row {
    case: &'static str,
    index: &'static str,
    update: Value,
    descriptors: Vec<Descriptor>,
}

/// The schema every case creates its index with: one enriched property at the top level, an
/// object field holding a plain sub-property, and a mapped property with a plain multi-field —
/// so an update has a container to reach into as well as one to add.
fn created_schema() -> Value {
    json!({
        "mappings": {
            "properties": {
                CREATED_ENRICHED: { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } },
                "article": { "type": "object", "properties": { "kind": { "type": "keyword" } } },
                "headline": { "type": "text", "fields": { "raw": { "type": "keyword" } } }
            }
        }
    })
}

/// The table: one row per place an update may configure enrichment below the top level.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a sub-property added to an object field the create mapped",
            index: "enriched-sub-property",
            update: json!({
                "mappings": {
                    "properties": {
                        "article": {
                            "properties": {
                                "body": {
                                    "type": "text",
                                    PROPERTY_ENRICHMENT: { "enabled": true }
                                }
                            }
                        }
                    }
                }
            }),
            descriptors: vec![
                settled("properties/title", CREATED_ENRICHED),
                settled("properties/article/properties/body", "body"),
            ],
        },
        Row {
            case: "a multi-field added to a property the create mapped",
            index: "enriched-multi-field",
            update: json!({
                "mappings": {
                    "properties": {
                        "headline": {
                            "fields": {
                                "vector": {
                                    "type": "text",
                                    PROPERTY_ENRICHMENT: { "enabled": true }
                                }
                            }
                        }
                    }
                }
            }),
            descriptors: vec![
                settled("properties/title", CREATED_ENRICHED),
                settled("properties/headline/fields/vector", "vector"),
            ],
        },
        Row {
            case: "a sub-property of an object field the update itself adds, naming its language",
            index: "enriched-added-object",
            update: json!({
                "mappings": {
                    "properties": {
                        "review": {
                            "type": "object",
                            "properties": {
                                "note": {
                                    "type": "text",
                                    PROPERTY_ENRICHMENT: { LANGUAGE_OPTION: "FRENCH" }
                                }
                            }
                        }
                    }
                }
            }),
            descriptors: vec![
                settled("properties/title", CREATED_ENRICHED),
                Descriptor {
                    path: "properties/review/properties/note".to_string(),
                    embedding: embedding_field("note"),
                    language: "FRENCH",
                },
            ],
        },
        Row {
            case: "a sub-property two object fields down, naming its own embedding field",
            index: "enriched-two-down",
            update: json!({
                "mappings": {
                    "properties": {
                        "article": {
                            "properties": {
                                "section": {
                                    "type": "object",
                                    "properties": {
                                        "lead": {
                                            "type": "text",
                                            PROPERTY_ENRICHMENT: {
                                                EMBEDDING_FIELD: "lead_vector"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }),
            descriptors: vec![
                settled("properties/title", CREATED_ENRICHED),
                Descriptor {
                    path: "properties/article/properties/section/properties/lead".to_string(),
                    // A configuration that names its own embedding field keeps it: the service
                    // settles what the configuration leaves open, and nothing else.
                    embedding: "lead_vector".to_string(),
                    language: DEFAULT_LANGUAGE_OPTION,
                },
            ],
        },
    ]
}

/// Whether `value` is written as a string of digits — the form the members the cluster fills
/// in that count something carry, since settings are reported as strings.
fn is_digits(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value.chars().all(|digit| digit.is_ascii_digit()))
}

/// RULE: the read reports the three sections under the index's own name, with the aliases of an
/// index no alias names as an empty object and the settings block the cluster materialised for
/// it — the name it was created under, the pipelines its enrichment runs through, and the id,
/// the creation instant and the engine build the cluster draws per index.
fn assert_sections(document: &Value, index: &str, case: &str) {
    for section in ["aliases", "mappings", "settings"] {
        assert!(
            at(document, section).is_some_and(Value::is_object),
            "case {case}: expected the {section} section, got {:?}",
            at(document, section)
        );
    }
    assert_eq!(
        at(document, "aliases"),
        Some(&json!({})),
        "case {case}: expected no alias to name the index, got {:?}",
        at(document, "aliases")
    );
    for (setting, value) in [
        (PROVIDED_NAME.to_string(), index.to_string()),
        ("default_pipeline".to_string(), ingest_pipeline_id(index)),
        (
            "search/default_pipeline".to_string(),
            search_pipeline_id(index),
        ),
    ] {
        let path = format!("settings/index/{setting}");
        assert_eq!(
            text(document, &path).as_deref(),
            Some(value.as_str()),
            "case {case}: expected {setting} reported as {value:?}, got {:?}",
            at(document, &path)
        );
    }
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
async fn enrichment_an_update_configures_below_the_top_level_is_read_back_with_the_whole_document()
{
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &created_schema(), row.case).await;
        updated_index(&emulator, DOMAIN, row.index, &row.update, row.case).await;

        let document = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        assert_sections(&document, row.index, row.case);

        for descriptor in &row.descriptors {
            let configuration =
                format!("mappings/{}/{PROPERTY_ENRICHMENT}", descriptor.path);
            assert_eq!(
                text(&document, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
                Some(descriptor.embedding.as_str()),
                "case {}: expected {} to report the embedding field {:?}, got {:?}",
                row.case,
                descriptor.path,
                descriptor.embedding,
                at(&document, &configuration)
            );
            assert_eq!(
                text(&document, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
                Some(descriptor.language),
                "case {}: expected {} to report the language {:?}, got {:?}",
                row.case,
                descriptor.path,
                descriptor.language,
                at(&document, &configuration)
            );
        }

        // A property the writes asked no enrichment for carries no descriptor, so a client
        // cannot be told to query a field nothing fills.
        for plain in [
            "properties/article/properties/kind",
            "properties/headline/fields/raw",
        ] {
            let configuration = format!("mappings/{plain}/{PROPERTY_ENRICHMENT}");
            assert!(
                at(&document, &configuration).is_none(),
                "case {}: expected no descriptor for {plain}, got {:?}",
                row.case,
                at(&document, &configuration)
            );
        }
    }
}
