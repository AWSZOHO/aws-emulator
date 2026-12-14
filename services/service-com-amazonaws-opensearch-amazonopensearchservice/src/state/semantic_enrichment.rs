// SPDX-License-Identifier: CC0-1.0

//! AUTOMATIC SEMANTIC ENRICHMENT of an index's text fields: what the index-management
//! operations configure when a mapped property asks for it, and what the index then carries.
//!
//! "Creates an OpenSearch index with optional automatic semantic enrichment for specified
//! text fields": a property asks for enrichment by carrying a [`PROPERTY_ENRICHMENT`] section
//! in its own mapping, and the SERVICE completes that configuration — the configuration a
//! client writes says WHICH fields to enrich, and the service decides the rest:
//!
//! * [`EMBEDDING_FIELD`] — the field the enrichment writes the property's encoding into,
//!   named after the property it belongs to ([`embedding_field`]), so a client can build a
//!   query against the enriched field without being told the name out of band;
//! * [`LANGUAGE_OPTION`] — the language the enrichment analyses the property's text in,
//!   [`DEFAULT_LANGUAGE_OPTION`] where the configuration names none;
//! * the PIPELINES the enrichment runs through, named after the index they belong to
//!   ([`ingest_pipeline_id`], [`search_pipeline_id`]) and attached to the index as its own
//!   `default_pipeline` and `search.default_pipeline` settings, which is how every write into
//!   the index and every search of it is routed through them.
//!
//! The ingest pipeline is a pipeline of the domain's cluster like any other
//! ([`super::IngestPipeline`]): it is installed when the enrichment is configured
//! ([`install`]) and released with the index ([`released`]), so the pipeline the index's
//! settings name is one the cluster's own pipeline API reports and one a write into the index
//! resolves.
//!
//! Every rule here is a pure function of the stored document and the index's own name, so the
//! same schema is configured the same way twice, and the configuration is persisted by the
//! write rather than synthesised per read.

use ::serde_json::{json, Map, Value};

use super::{
    document_from_json, index_settings, json_from_document, with_index_settings, Domain,
    IngestPipeline, INDEX_SCHEMA_MAX_DEPTH, MAPPING_CONTAINERS, SCHEMA_MAPPINGS,
};

/// The member a property's mapping asks for automatic semantic enrichment with, and which
/// carries the whole of that property's enrichment configuration.
pub const PROPERTY_ENRICHMENT: &str = "semantic_enrichment";

/// The member of an enrichment configuration that turns it OFF: a configuration carrying no
/// such member asks for enrichment, and one carrying a false value asks for none.
const ENRICHMENT_ENABLED: &str = "enabled";

/// The member naming the field an enriched property's encoding is written into.
pub const EMBEDDING_FIELD: &str = "embedding_field";

/// The member naming the language the enrichment analyses an enriched property in.
pub const LANGUAGE_OPTION: &str = "language_option";

/// What an enriched property's embedding field is named after its own name
/// ([`embedding_field`]).
const EMBEDDING_SUFFIX: &str = "_embedding";

/// The language an enrichment is configured in where its configuration names none — the
/// service's own default for the option.
pub const DEFAULT_LANGUAGE_OPTION: &str = "ENGLISH";

/// What the ingest pipeline the enrichment installs for an index is named after the index
/// ([`ingest_pipeline_id`]).
const INGEST_PIPELINE_SUFFIX: &str = "-ingest-pipeline";

/// The same, for the search pipeline ([`search_pipeline_id`]).
const SEARCH_PIPELINE_SUFFIX: &str = "-search-pipeline";

/// The index setting naming the pipeline every write into the index is preprocessed by.
const DEFAULT_PIPELINE_SETTING: &str = "default_pipeline";

/// The index setting naming the pipeline every search of the index runs through.
const SEARCH_PIPELINE_SETTING: &str = "search.default_pipeline";

/// The field the enrichment of the property `property` writes its encoding into: the
/// property's own name with the suffix the service gives an embedding field, so the name
/// follows from the mapping rather than from anything a client has to be told.
#[must_use]
pub fn embedding_field(property: &str) -> String {
    format!("{property}{EMBEDDING_SUFFIX}")
}

/// The ingest pipeline the enrichment of the index `index_name` runs its writes through,
/// named after the index it belongs to.
#[must_use]
pub fn ingest_pipeline_id(index_name: &str) -> String {
    format!("{index_name}{INGEST_PIPELINE_SUFFIX}")
}

/// The search pipeline the enrichment of the index `index_name` runs its searches through,
/// named after the index it belongs to ([`ingest_pipeline_id`]).
#[must_use]
pub fn search_pipeline_id(index_name: &str) -> String {
    format!("{index_name}{SEARCH_PIPELINE_SUFFIX}")
}

/// `schema` as an index write PERSISTS it once the service has completed the enrichment the
/// document asks for: every enriched property carries the descriptor the service fills in
/// for it, and an index with at least one enriched property carries the pipelines the
/// enrichment runs through in its own settings.
///
/// The completion is idempotent and it never overwrites what the document already states: a
/// configuration naming its own embedding field or language keeps it, and an index already
/// naming a pipeline of its own keeps that pipeline. So a write that changes nothing about
/// the enrichment leaves the stored schema exactly as it was, and the second enriched
/// property of an index is completed exactly as the first was.
#[must_use]
pub fn configured(
    schema: &::aws_smithy_types::Document,
    index_name: &str,
) -> ::aws_smithy_types::Document {
    let mut document = json_from_document(schema);
    if let Some(Value::Object(mappings)) = document.get_mut(SCHEMA_MAPPINGS) {
        completed_section(mappings, 0);
    }
    let configured = document_from_json(&document);
    if enriched_properties(&configured).is_empty() {
        return configured;
    }
    let held = index_settings(&configured);
    let attached: Vec<(String, Option<Value>)> = [
        (DEFAULT_PIPELINE_SETTING, ingest_pipeline_id(index_name)),
        (SEARCH_PIPELINE_SETTING, search_pipeline_id(index_name)),
    ]
    .into_iter()
    .filter(|(setting, _)| super::setting_text(&held, setting).is_none())
    .map(|(setting, pipeline)| (setting.to_string(), Some(json!(pipeline))))
    .collect();
    if attached.is_empty() {
        return configured;
    }
    // The names are the service's own and carry as many sections as they are written with,
    // so no name of them can be past the bound a settings write is held to.
    with_index_settings(&configured, &attached).unwrap_or(configured)
}

/// One mapping SECTION's properties, each completed, and the sections below them — the walk
/// a mapping tree is read by, `depth` levels below the mappings section.
///
/// [`INDEX_SCHEMA_MAX_DEPTH`] bounds it, the bound every stored schema was written under, so
/// the walk costs no more than the document a write may carry.
fn completed_section(section: &mut Map<String, Value>, depth: usize) {
    if depth >= INDEX_SCHEMA_MAX_DEPTH {
        return;
    }
    for container in MAPPING_CONTAINERS {
        let Some(Value::Object(fields)) = section.get_mut(container) else {
            continue;
        };
        for (property, mapping) in fields.iter_mut() {
            let Some(mapping) = mapping.as_object_mut() else {
                continue;
            };
            completed_property(property, mapping);
            completed_section(mapping, depth + 1);
        }
    }
}

/// The property `property`'s own mapping with its enrichment configuration completed: the
/// descriptor the service fills in for an enriched property, and nothing at all for a
/// property that asks for no enrichment.
///
/// A configuration a later write turns OFF loses its embedding field with it: the field the
/// enrichment wrote is not part of an index that no longer enriches the property, so a
/// client reading the mapping back cannot be told to query a field nothing fills.
fn completed_property(property: &str, mapping: &mut Map<String, Value>) {
    let Some(Value::Object(configuration)) = mapping.get_mut(PROPERTY_ENRICHMENT) else {
        return;
    };
    if !asks_for_enrichment(configuration) {
        configuration.remove(EMBEDDING_FIELD);
        return;
    }
    configuration
        .entry(EMBEDDING_FIELD.to_string())
        .or_insert_with(|| json!(embedding_field(property)));
    configuration
        .entry(LANGUAGE_OPTION.to_string())
        .or_insert_with(|| json!(DEFAULT_LANGUAGE_OPTION));
}

/// Whether an enrichment configuration asks for enrichment: one is asked for by the section
/// being there at all, and declined by an [`ENRICHMENT_ENABLED`] member carrying false —
/// spelled as the boolean or as the text of one, the two spellings this engine reads a flag
/// in.
fn asks_for_enrichment(configuration: &Map<String, Value>) -> bool {
    match configuration.get(ENRICHMENT_ENABLED) {
        Some(Value::Bool(enabled)) => *enabled,
        Some(Value::String(text)) => text.trim() != "false",
        _ => true,
    }
}

/// The properties `schema` configures automatic semantic enrichment on, by the name each has
/// in the mapping section it stands in, in the order the walk meets them.
///
/// What makes an index an enriched one, so every reader of that fact — the pipelines the
/// index is given, the pipeline the cluster is handed and the pipeline released with the
/// index — reads it the same way.
#[must_use]
pub fn enriched_properties(schema: &::aws_smithy_types::Document) -> Vec<String> {
    let mut enriched = Vec::new();
    let document = json_from_document(schema);
    let Some(Value::Object(mappings)) = document.get(SCHEMA_MAPPINGS) else {
        return enriched;
    };
    // Each pending entry is one mapping section and how far below the mappings it stands,
    // so the walk costs no stack of its own.
    let mut pending = vec![(mappings, 0_usize)];
    while let Some((section, depth)) = pending.pop() {
        if depth >= INDEX_SCHEMA_MAX_DEPTH {
            continue;
        }
        for container in MAPPING_CONTAINERS {
            let Some(Value::Object(fields)) = section.get(container) else {
                continue;
            };
            for (property, mapping) in fields {
                let Some(mapping) = mapping.as_object() else {
                    continue;
                };
                if let Some(Value::Object(configuration)) = mapping.get(PROPERTY_ENRICHMENT) {
                    if asks_for_enrichment(configuration) {
                        enriched.push(property.clone());
                    }
                }
                pending.push((mapping, depth + 1));
            }
        }
    }
    enriched
}

/// The description the pipeline the enrichment installs carries, naming the index it enriches
/// and the properties it was installed for.
fn pipeline_description(index_name: &str, enriched: &[String]) -> String {
    format!(
        "Automatic semantic enrichment of index [{index_name}], for the fields [{}]",
        enriched.join(", ")
    )
}

/// Install the pipeline the enrichment of `index_name` runs its writes through on the
/// domain's cluster, for an index whose stored schema enriches a property — so the pipeline
/// the index's settings name is one the cluster holds, which is what a write into the index
/// resolves and what the cluster's pipeline API reports.
///
/// Called by the index writes AFTER the schema they store is persisted, so the properties the
/// pipeline is installed for are the ones the index really carries. Installing is idempotent
/// in the pipeline's identity — one index has one such pipeline, under the name the index
/// gives it — and the declaration is kept current with the properties the index enriches.
pub fn install(domain: &mut Domain, index_name: &str) {
    let Some(index) = domain.indexes.get(index_name) else {
        return;
    };
    let enriched = enriched_properties(&index.schema);
    if enriched.is_empty() {
        return;
    }
    let id = ingest_pipeline_id(index_name);
    // The processors are the service's own and this engine runs none of them itself: the
    // encoding an enriched field is filled with is produced by a model this cluster does not
    // hold, so the pipeline is declared with the description it has and no processor of its
    // own rather than with a processor that would claim to have encoded anything.
    let definition = json!({ "description": pipeline_description(index_name, &enriched) });
    domain
        .ingest_pipelines
        .insert(id.clone(), IngestPipeline { id, definition });
}

/// Release the pipeline the enrichment of `index_name` installed, for an index that is being
/// deleted: the pipeline belongs to the index it enriches, so it goes with it rather than
/// staying on the cluster under the name of an index nothing holds.
pub fn released(domain: &mut Domain, index_name: &str) {
    domain.ingest_pipelines.remove(&ingest_pipeline_id(index_name));
}
