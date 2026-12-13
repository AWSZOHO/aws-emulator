// SPDX-License-Identifier: CC0-1.0

//! What a READ of one index reports: the index metadata, keyed by the index's own name.
//!
//! An index of a collection is an OpenSearch index, and an index is reported the way
//! OpenSearch reports one — a single member named for the index, holding the index's
//! `settings`, its `mappings` and its `aliases`. The settings are the ones the writer
//! submitted plus the ones the SERVICE owns: the name the index was created under, the
//! instant it was created at, the uuid it carries and the engine version that created it.
//! Every setting value is reported as a STRING, because an index setting is a string
//! whatever JSON type a writer submitted it as, while a mapping keeps the JSON types it was
//! written with.
//!
//! One rule, one implementation: the control plane's `GetIndex` and the collection's own
//! REST surface both render an index through here, so the two planes cannot report one
//! index two ways. The document a writer submitted stays on the record untouched
//! ([`IndexRecord::index_schema`]) — this module only RENDERS it, so a read changes
//! nothing — and every value it adds is a function of the record and the collection, so two
//! reads of one index report one answer.

use std::collections::HashMap;

use ::aws_smithy_types::{Document, Number};

use super::{CollectionRecord, IndexRecord};

/// The member an index's settings are reported under, which is also the member a writer
/// submits them under.
const SETTINGS: &str = "settings";

/// The member an index's field mappings are reported under.
const MAPPINGS: &str = "mappings";

/// The member an index's aliases are reported under. Always present, and an object: an
/// index with no alias has an empty one rather than none.
const ALIASES: &str = "aliases";

/// The member of `settings` holding the index-level settings, which is where every setting
/// the service owns is reported.
const INDEX: &str = "index";

/// `index.number_of_shards`: how many primary shards the index was created with.
const NUMBER_OF_SHARDS: &str = "number_of_shards";

/// `index.number_of_replicas`: how many replicas of each shard the index keeps.
const NUMBER_OF_REPLICAS: &str = "number_of_replicas";

/// `index.provided_name`: the name the index was created under, which is also the member
/// the metadata is keyed by.
const PROVIDED_NAME: &str = "provided_name";

/// `index.creation_date`: the epoch-millisecond instant the index was created at.
const CREATION_DATE: &str = "creation_date";

/// `index.uuid`: the index's own identifier, distinct from the name it was created under.
const UUID: &str = "uuid";

/// `index.version`, whose `created` member is the engine version that created the index.
const VERSION: &str = "version";

/// The member of `index.version` naming the engine version the index was created by.
const CREATED: &str = "created";

/// The OpenSearch version a collection's cluster runs: the version its banner announces and
/// the version an index created in it records as its creating engine. A collection is
/// serverless, so no caller chooses it and nothing in the control plane reports one — it is
/// stated once, here.
pub const ENGINE_VERSION: &str = "2.17.0";

/// The bit an OpenSearch version id carries to tell it from a legacy one, which is part of
/// the number an index records as the engine that created it.
const OPENSEARCH_VERSION_BIT: u64 = 1 << 27;

/// The build component a RELEASED engine version's id carries (a release, not a snapshot).
const RELEASE_BUILD: u64 = 99;

/// How many primary shards an index created without the setting has: OpenSearch's own
/// default for `index.number_of_shards` is one primary shard.
const DEFAULT_NUMBER_OF_SHARDS: &str = "1";

/// How many replicas an index created without the setting keeps: OpenSearch's own default
/// for `index.number_of_replicas` is one replica of each shard.
const DEFAULT_NUMBER_OF_REPLICAS: &str = "1";

/// The metadata of one index, keyed by the index's own name — the whole of what a read of
/// that index answers.
pub fn index_metadata(
    collection: &CollectionRecord,
    index_name: &str,
    index: &IndexRecord,
) -> Document {
    Document::Object(
        [(
            index_name.to_string(),
            index_metadata_body(collection, index_name, index),
        )]
        .into_iter()
        .collect(),
    )
}

/// The metadata of one index WITHOUT the name it is keyed by: its settings, its mappings and
/// its aliases.
pub fn index_metadata_body(
    collection: &CollectionRecord,
    index_name: &str,
    index: &IndexRecord,
) -> Document {
    Document::Object(
        [
            (
                SETTINGS.to_string(),
                index_settings(collection, index_name, index),
            ),
            (MAPPINGS.to_string(), index_mappings(index)),
            (ALIASES.to_string(), index_aliases(index)),
        ]
        .into_iter()
        .collect(),
    )
}

/// The index's settings: the ones the writer submitted, as strings, plus the ones the
/// service owns — the name the index was created under, the instant it was created at, its
/// uuid and the engine version that created it — and the shard counts an index created
/// without them has.
pub fn index_settings(
    collection: &CollectionRecord,
    index_name: &str,
    index: &IndexRecord,
) -> Document {
    let mut settings = match submitted_member(index, SETTINGS) {
        Some(Document::Object(members)) => setting_members(members),
        _ => HashMap::new(),
    };
    let mut held = match settings.get(INDEX) {
        Some(Document::Object(members)) => members.clone(),
        None => HashMap::new(),
        // A writer that submitted something other than an object under `index` has its own
        // value reported back as it was stored: the settings the service owns cannot be
        // placed inside a value that holds no members.
        Some(_) => return Document::Object(settings),
    };
    held.entry(NUMBER_OF_SHARDS.to_string())
        .or_insert_with(|| Document::String(DEFAULT_NUMBER_OF_SHARDS.to_string()));
    held.entry(NUMBER_OF_REPLICAS.to_string())
        .or_insert_with(|| Document::String(DEFAULT_NUMBER_OF_REPLICAS.to_string()));
    held.insert(
        CREATION_DATE.to_string(),
        Document::String(index.created_date.to_string()),
    );
    held.insert(
        UUID.to_string(),
        Document::String(index_uuid(collection, index_name)),
    );
    held.insert(
        PROVIDED_NAME.to_string(),
        Document::String(index_name.to_string()),
    );
    held.insert(
        VERSION.to_string(),
        Document::Object(
            [(
                CREATED.to_string(),
                Document::String(engine_index_version()),
            )]
            .into_iter()
            .collect(),
        ),
    );
    settings.insert(INDEX.to_string(), Document::Object(held));
    Document::Object(settings)
}

/// The index's field mappings: the `mappings` the writer submitted, or an empty object for
/// an index whose writer submitted none.
pub fn index_mappings(index: &IndexRecord) -> Document {
    object_or_empty(submitted_member(index, MAPPINGS))
}

/// The index's aliases, which is an object whether or not the writer submitted one.
pub fn index_aliases(index: &IndexRecord) -> Document {
    object_or_empty(submitted_member(index, ALIASES))
}

/// The `uuid` an index of `collection` carries: a stable function of the collection's own
/// ARN and the index name, so every read of one index reports one uuid, two indexes never
/// share one, and nothing has to be remembered for it.
pub fn index_uuid(collection: &CollectionRecord, index_name: &str) -> String {
    stable_uuid(&format!("{}/index/{index_name}", collection.arn))
}

/// A hyphenated UUID derived from `seed`: a version-5 (name-based) UUID in the OID
/// namespace, so the id of a thing is a function of the thing — stable across reads,
/// distinct per seed, and written in the form a UUID is written in, without anything having
/// to be remembered for it.
pub fn stable_uuid(seed: &str) -> String {
    ::uuid::Uuid::new_v5(&::uuid::Uuid::NAMESPACE_OID, seed.as_bytes()).to_string()
}

/// The number an index records as the engine version that created it, as the string a
/// setting value is: OpenSearch encodes a version as
/// `major * 1_000_000 + minor * 10_000 + patch * 100` plus the build component, with
/// [`OPENSEARCH_VERSION_BIT`] set — so the one engine version this emulator serves
/// ([`ENGINE_VERSION`]) is what every index it creates records.
fn engine_index_version() -> String {
    let mut components = ENGINE_VERSION
        .split('.')
        .map(|component| component.parse::<u64>().unwrap_or_default());
    let major = components.next().unwrap_or_default();
    let minor = components.next().unwrap_or_default();
    let patch = components.next().unwrap_or_default();
    let id = OPENSEARCH_VERSION_BIT + major * 1_000_000 + minor * 10_000 + patch * 100
        + RELEASE_BUILD;
    id.to_string()
}

/// `document` when it is an object, and an empty object for anything else — what a member
/// that is reported as an object whatever was submitted under its name resolves to.
fn object_or_empty(document: Option<&Document>) -> Document {
    match document {
        Some(Document::Object(members)) => Document::Object(members.clone()),
        _ => Document::Object(HashMap::new()),
    }
}

/// The named member of the schema the index's writer submitted, or `None` when the index
/// carries no schema, carries one that is not an object, or that object has no such member.
fn submitted_member<'i>(index: &'i IndexRecord, name: &str) -> Option<&'i Document> {
    match index.index_schema.as_ref()? {
        Document::Object(members) => members.get(name),
        _ => None,
    }
}

/// [`setting_value`] over every member of a settings object.
fn setting_members(members: &HashMap<String, Document>) -> HashMap<String, Document> {
    members
        .iter()
        .map(|(name, member)| (name.clone(), setting_value(member)))
        .collect()
}

/// One submitted settings value as a setting is reported: a scalar as the string it reads
/// as, and a container with every value inside it rendered the same way.
///
/// Bounded by [`super::MAX_DOCUMENT_DEPTH`], which every stored document is within
/// ([`super::document_from_json`] is the only way one is built), so the walk cannot recurse
/// past that depth.
fn setting_value(value: &Document) -> Document {
    match value {
        Document::Object(members) => Document::Object(setting_members(members)),
        Document::Array(items) => Document::Array(items.iter().map(setting_value).collect()),
        // An absent setting is the one value with no text: it stays as it was submitted
        // rather than becoming the word "null".
        Document::Null => Document::Null,
        Document::Bool(held) => Document::String(held.to_string()),
        Document::String(held) => Document::String(held.clone()),
        Document::Number(held) => Document::String(number_text(held)),
    }
}

/// The text a submitted number reads as, whichever of a document number's forms it took.
fn number_text(number: &Number) -> String {
    match number {
        Number::PosInt(held) => held.to_string(),
        Number::NegInt(held) => held.to_string(),
        Number::Float(held) => held.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a setting value is reported as the string it reads as, at every level of the
    /// settings tree, whatever JSON type it was submitted as.
    #[test]
    fn every_setting_value_is_reported_as_a_string() {
        let rows: &[(&str, Document, Document)] = &[
            (
                "a whole number",
                Document::Number(Number::PosInt(2)),
                Document::String("2".to_string()),
            ),
            (
                "a negative number",
                Document::Number(Number::NegInt(-1)),
                Document::String("-1".to_string()),
            ),
            (
                "a boolean",
                Document::Bool(true),
                Document::String("true".to_string()),
            ),
            (
                "a string",
                Document::String("best_compression".to_string()),
                Document::String("best_compression".to_string()),
            ),
            ("an absent value", Document::Null, Document::Null),
            (
                "a list of numbers",
                Document::Array(vec![Document::Number(Number::PosInt(1))]),
                Document::Array(vec![Document::String("1".to_string())]),
            ),
            (
                "a nested object",
                Document::Object(
                    [("knn".to_string(), Document::Bool(false))]
                        .into_iter()
                        .collect(),
                ),
                Document::Object(
                    [("knn".to_string(), Document::String("false".to_string()))]
                        .into_iter()
                        .collect(),
                ),
            ),
        ];
        for (case, submitted, expected) in rows {
            let reported = setting_value(submitted);
            assert_eq!(
                &reported, expected,
                "case {case}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: the engine version an index records is the one engine version this emulator
    /// serves, encoded as OpenSearch encodes a version id.
    #[test]
    fn the_recorded_engine_version_encodes_the_version_this_emulator_serves() {
        let reported = engine_index_version();
        let expected = (OPENSEARCH_VERSION_BIT + 2 * 1_000_000 + 17 * 10_000 + RELEASE_BUILD)
            .to_string();
        assert_eq!(
            ENGINE_VERSION, "2.17.0",
            "case the served version: this test's expectation is written for 2.17.0, got \
             {ENGINE_VERSION}"
        );
        assert_eq!(
            reported, expected,
            "case {ENGINE_VERSION}: expected {expected}, got {reported}"
        );
    }
}
