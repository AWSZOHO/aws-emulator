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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::setting_text;

    /// The value standing at a `/`-separated path of a document, so a case states one
    /// expectation per member whatever the nesting around it.
    fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
        let mut node = document;
        for section in path.split('/') {
            node = node.get(section)?;
        }
        Some(node)
    }

    /// One schema put through the completion, and what the index then CARRIES — the stored
    /// state every later read of that index is projected from.
    struct Row {
        case: &'static str,
        /// The index the schema belongs to, which the pipelines are named after.
        index: &'static str,
        /// The schema as a write carries it, before the service completes it.
        schema: Value,
        /// Every property the completion settles a descriptor for, by the path it stands at
        /// below the mappings section, with the field its encoding is written into and the
        /// language it is analysed in.
        enriched: Vec<(&'static str, &'static str, &'static str)>,
        /// Every property that must carry NO embedding field: one whose mapping asks for no
        /// enrichment at all, and one whose configuration declines it.
        plain: Vec<&'static str>,
        /// The pipelines the index's own settings must name — the ingest one and the search
        /// one — and `None` for an index that enriches nothing and is wired to neither.
        pipelines: Option<(&'static str, &'static str)>,
    }

    /// The table: one row per shape of mapping document a write may carry, differing along how
    /// many properties ask for enrichment, where in the mapping tree they stand, what their
    /// configurations name themselves, and what the index already names of its own.
    ///
    /// The expectations are written out rather than derived from the module's own names, so a
    /// row pins the FORM each settled value has (`<property>_embedding`,
    /// `<index>-ingest-pipeline`, `<index>-search-pipeline`) rather than restating the code.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "one property asking by the section alone",
                index: "articles",
                schema: json!({
                    "mappings": { "properties": { "title": {
                        "type": "text",
                        PROPERTY_ENRICHMENT: {}
                    } } }
                }),
                enriched: vec![("properties/title", "title_embedding", "ENGLISH")],
                plain: Vec::new(),
                pipelines: Some((
                    "articles-ingest-pipeline",
                    "articles-search-pipeline",
                )),
            },
            Row {
                case: "several properties of one document, one naming its own language",
                index: "journals",
                schema: json!({
                    "mappings": { "properties": {
                        "title": { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } },
                        "summary": {
                            "type": "text",
                            PROPERTY_ENRICHMENT: { LANGUAGE_OPTION: "FRENCH" }
                        },
                        "body": { "type": "text" }
                    } }
                }),
                enriched: vec![
                    ("properties/title", "title_embedding", "ENGLISH"),
                    ("properties/summary", "summary_embedding", "FRENCH"),
                ],
                plain: vec!["properties/body"],
                pipelines: Some((
                    "journals-ingest-pipeline",
                    "journals-search-pipeline",
                )),
            },
            Row {
                case: "a configuration naming its own field and language keeps both",
                index: "catalogues",
                schema: json!({
                    "mappings": { "properties": { "title": {
                        "type": "text",
                        PROPERTY_ENRICHMENT: {
                            EMBEDDING_FIELD: "title_vector",
                            LANGUAGE_OPTION: "GERMAN"
                        }
                    } } }
                }),
                enriched: vec![("properties/title", "title_vector", "GERMAN")],
                plain: Vec::new(),
                pipelines: Some((
                    "catalogues-ingest-pipeline",
                    "catalogues-search-pipeline",
                )),
            },
            Row {
                case: "an enriched property below an object field and below a multi-field",
                index: "papers",
                schema: json!({
                    "mappings": { "properties": {
                        "author": { "properties": { "name": {
                            "type": "text",
                            PROPERTY_ENRICHMENT: {}
                        } } },
                        "title": {
                            "type": "text",
                            "fields": { "raw": {
                                "type": "keyword",
                                PROPERTY_ENRICHMENT: {}
                            } }
                        }
                    } }
                }),
                enriched: vec![
                    ("properties/author/properties/name", "name_embedding", "ENGLISH"),
                    ("properties/title/fields/raw", "raw_embedding", "ENGLISH"),
                ],
                plain: vec!["properties/title"],
                pipelines: Some(("papers-ingest-pipeline", "papers-search-pipeline")),
            },
            Row {
                case: "a configuration that declines enrichment, spelled as a flag and as its \
                       text",
                index: "ledgers",
                schema: json!({
                    "mappings": { "properties": {
                        "title": {
                            "type": "text",
                            PROPERTY_ENRICHMENT: {
                                "enabled": false,
                                EMBEDDING_FIELD: "title_embedding"
                            }
                        },
                        "summary": {
                            "type": "text",
                            PROPERTY_ENRICHMENT: { "enabled": "false" }
                        }
                    } }
                }),
                enriched: Vec::new(),
                plain: vec!["properties/title", "properties/summary"],
                pipelines: None,
            },
            Row {
                case: "a document that asks for no enrichment anywhere",
                index: "invoices",
                schema: json!({
                    "mappings": { "properties": { "title": { "type": "text" } } }
                }),
                enriched: Vec::new(),
                plain: vec!["properties/title"],
                pipelines: None,
            },
            Row {
                case: "an index naming an ingest pipeline of its own keeps it",
                index: "reports",
                schema: json!({
                    "settings": { "index": { "default_pipeline": "house-pipeline" } },
                    "mappings": { "properties": { "title": {
                        "type": "text",
                        PROPERTY_ENRICHMENT: {}
                    } } }
                }),
                enriched: vec![("properties/title", "title_embedding", "ENGLISH")],
                plain: Vec::new(),
                pipelines: Some(("house-pipeline", "reports-search-pipeline")),
            },
        ]
    }

    /// RULE: an index write PERSISTS the enrichment the service settles — every property whose
    /// mapping asks for automatic semantic enrichment carries, wherever in the mapping tree it
    /// stands, the field its encoding is written into and the language it is analysed in, and
    /// an index with at least one such property names the pipelines its writes and its searches
    /// are routed through in its own settings — while a property that asks for none carries no
    /// descriptor and an index that enriches nothing is wired to no pipeline.
    #[test]
    fn every_enriched_property_is_completed_and_its_index_wired_to_its_pipelines() {
        for row in rows() {
            let stored = configured(&document_from_json(&row.schema), row.index);
            let reported = json_from_document(&stored);

            for (path, field, language) in &row.enriched {
                let configuration = format!("{SCHEMA_MAPPINGS}/{path}/{PROPERTY_ENRICHMENT}");
                let held = at(&reported, &configuration).cloned();
                assert_eq!(
                    at(&reported, &format!("{configuration}/{EMBEDDING_FIELD}"))
                        .and_then(Value::as_str),
                    Some(*field),
                    "case {}: expected {path} to carry the embedding field {field:?}, got {held:?}",
                    row.case
                );
                assert_eq!(
                    at(&reported, &format!("{configuration}/{LANGUAGE_OPTION}"))
                        .and_then(Value::as_str),
                    Some(*language),
                    "case {}: expected {path} to carry the language {language:?}, got {held:?}",
                    row.case
                );
            }

            for path in &row.plain {
                let field =
                    format!("{SCHEMA_MAPPINGS}/{path}/{PROPERTY_ENRICHMENT}/{EMBEDDING_FIELD}");
                let held = at(&reported, &field).cloned();
                assert!(
                    held.is_none(),
                    "case {}: expected {path} to carry no embedding field, got {held:?}",
                    row.case
                );
            }

            let settings = index_settings(&stored);
            let named = (
                setting_text(&settings, DEFAULT_PIPELINE_SETTING),
                setting_text(&settings, SEARCH_PIPELINE_SETTING),
            );
            let expected = match row.pipelines {
                Some((ingest, search)) => (Some(ingest.to_string()), Some(search.to_string())),
                None => (None, None),
            };
            assert_eq!(
                named, expected,
                "case {}: expected the index to name the pipelines {expected:?}, got {named:?}",
                row.case
            );

            // Completing an already completed schema settles nothing further, so a write that
            // changes nothing about the enrichment leaves the stored index exactly as it was.
            let again = json_from_document(&configured(&stored, row.index));
            assert_eq!(
                again, reported,
                "case {}: expected a second completion to leave {reported:?}, got {again:?}",
                row.case
            );
        }
    }
}
