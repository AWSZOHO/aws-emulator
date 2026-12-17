// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning that the document the modelled index read serves is computed from
//! the ADDRESSED DOMAIN's own index record — the one reading the sibling suites leave open,
//! because each of them drives a single domain
//! ([`super::index_schema_enriched_read_members`] the whole member set of an enriched index,
//! [`super::index_schema_reported_settings_values`] what each settings value is worth,
//! [`super::index_schema_declared_aliases`] the names that point at the index).
//!
//! The rule asserted, over a table of (domain, index) pairs rather than over one call: the
//! read reports the index the request names, OF the domain the request names, with its three
//! sections — `aliases`, `mappings` and `settings` — and every member of them a function of
//! that domain and that index. So two domains holding an index of the SAME NAME are each
//! reported their own document:
//!
//! * the id the cluster gave the index and the engine build it was created on follow from the
//!   domain the index belongs to and the release that domain runs, so neither can be a
//!   constant the service hands every read;
//! * the enrichment descriptor — the field the enrichment writes the property's encoding into
//!   and the language it analyses the property in — stands on exactly the properties THAT
//!   index enriches, whichever write enriched them, and on no other mapped property;
//! * the ingest and search pipelines the enrichment installs are named after the index that
//!   carries them, and an index enriching nothing names neither.
//!
//! The rows differ along the release the domain runs, how many properties the index enriches,
//! which write enriched them (the create, a later update, or both), and whether the same index
//! name is held by another domain, so no row's expectation can be met by a case keyed to the
//! shape of one request.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::semantic_enrichment::{
    embedding_field, ingest_pipeline_id, search_pipeline_id, DEFAULT_LANGUAGE_OPTION,
    EMBEDDING_FIELD, LANGUAGE_OPTION, PROPERTY_ENRICHMENT,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    engine_build_id, epoch_millis, index_uuid, CREATION_DATE, INDEX_MANAGEMENT_ENGINE_VERSION,
    PROVIDED_NAME, SETTING_VERSION, UUID, VERSION_CREATED,
};

use super::domain_lifecycle::{settled_domain, Emulator};
use super::index_registry::created_index;
use super::index_schema_updates::{read_schema, updated_index};

/// The domain running the OLDEST release that serves the index-management operations.
const EARLY_DOMAIN: &str = "schema-origin-early";

/// The domain running the release a create that names no `EngineVersion` picks, which is a
/// later one — so the two domains cannot report one engine build between them.
const LATEST_DOMAIN: &str = "schema-origin-latest";

/// The index name BOTH domains hold, which is what makes each read's members the addressed
/// domain's own rather than the name's.
const SHARED_INDEX: &str = "items";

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

/// One index whose reported document a case asserts: the domain that holds it, the properties
/// its CREATE enriches, the ones a later UPDATE enriches and the ones it maps without asking
/// for enrichment at all.
struct Row {
    case: &'static str,
    domain: &'static str,
    index: &'static str,
    enriched: &'static [&'static str],
    updated: &'static [&'static str],
    plain: &'static [&'static str],
}

impl Row {
    /// Every property this index enriches, whichever write enriched it — what the read must
    /// report a descriptor for.
    fn all_enriched(&self) -> impl Iterator<Item = &&'static str> {
        self.enriched.iter().chain(self.updated.iter())
    }
}

/// The table: one row per (domain, index) pair, spanning the release the domain runs, how many
/// properties the index enriches, and the index name two domains share.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the early domain's shared name, enriching one property",
            domain: EARLY_DOMAIN,
            index: SHARED_INDEX,
            enriched: &["title"],
            updated: &[],
            plain: &["summary"],
        },
        Row {
            case: "the later domain's shared name, enriching another property",
            domain: LATEST_DOMAIN,
            index: SHARED_INDEX,
            enriched: &["summary"],
            updated: &[],
            plain: &["title"],
        },
        Row {
            case: "an index of the early domain enriching two properties",
            domain: EARLY_DOMAIN,
            index: "journal",
            enriched: &["title", "summary"],
            updated: &[],
            plain: &[],
        },
        Row {
            case: "an index of the later domain enriching nothing",
            domain: LATEST_DOMAIN,
            index: "journal",
            enriched: &[],
            updated: &[],
            plain: &["title", "summary"],
        },
        Row {
            case: "an index of the early domain a later update enriches a second property of",
            domain: EARLY_DOMAIN,
            index: "ledger",
            enriched: &["title"],
            updated: &["summary"],
            plain: &[],
        },
        Row {
            case: "an index of the later domain only a later update enriches",
            domain: LATEST_DOMAIN,
            index: "ledger",
            enriched: &[],
            updated: &["summary"],
            plain: &["title"],
        },
    ]
}

/// The mapping document enriching `property`, as a write carries it: the property asks for
/// enrichment by the flag alone and the service settles the rest.
fn enriching(property: &str) -> Value {
    json!({
        "mappings": {
            "properties": {
                property: { "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }
            }
        }
    })
}

/// The schema a row's create carries: every property its create enriches asking for enrichment
/// by the flag alone, and every plain property mapped without the section at all.
fn create_schema(row: &Row) -> Value {
    let properties: serde_json::Map<String, Value> = row
        .enriched
        .iter()
        .map(|property| {
            (
                (*property).to_string(),
                json!({ "type": "text", PROPERTY_ENRICHMENT: { "enabled": true } }),
            )
        })
        .chain(
            row.plain
                .iter()
                .map(|property| ((*property).to_string(), json!({ "type": "text" }))),
        )
        .collect();
    json!({ "mappings": { "properties": properties } })
}

/// The domain's own ARN and engine version, and when the store says its index `index` was
/// created — read the way a handler reaches the store, so a case asserts the reported members
/// are DERIVED from that domain's record rather than merely well formed.
fn record(
    emulator: &Emulator,
    domain: &str,
    index: &str,
) -> (String, String, std::time::SystemTime) {
    let store = emulator.store();
    let guard = store.lock();
    let held = guard
        .domains
        .get(domain)
        .unwrap_or_else(|| panic!("expected the store to hold domain {domain}"));
    let held_index = held
        .indexes
        .get(index)
        .unwrap_or_else(|| panic!("expected domain {domain} to hold index {index}"));
    (
        held.arn.clone(),
        held.engine_version.clone(),
        held_index.created_at,
    )
}

/// `CreateDomain` on `engine_version` — `None` for a create that names none — and the wait a
/// client makes before it drives the index API, which the domain's own cluster serves.
async fn serving_domain(emulator: &Emulator, name: &str, engine_version: Option<&str>) {
    let mut body = json!({ "DomainName": name });
    if let Some(version) = engine_version {
        body["EngineVersion"] = json!(version);
    }
    let answer = emulator.create(body).await;
    assert_eq!(
        answer.status, 200,
        "case CreateDomain({name:?}, {engine_version:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    settled_domain(emulator, name).await;
}

#[tokio::test]
async fn each_read_reports_the_addressed_domains_own_index_document() {
    let emulator = Emulator::new();
    serving_domain(
        &emulator,
        EARLY_DOMAIN,
        Some(INDEX_MANAGEMENT_ENGINE_VERSION),
    )
    .await;
    serving_domain(&emulator, LATEST_DOMAIN, None).await;

    let rows = rows();
    for row in &rows {
        created_index(&emulator, row.domain, row.index, &create_schema(row), row.case).await;
        // The properties a LATER write enriches, one update each: the descriptor of such a
        // property is settled by that update and has to survive into the read the same way.
        for property in row.updated {
            updated_index(
                &emulator,
                row.domain,
                row.index,
                &enriching(property),
                row.case,
            )
            .await;
        }
    }

    // What each read reported, by the pair it was asked about, so the cases below can compare
    // the two domains' answers for one index name.
    let mut reported_by_pair: Vec<(&str, &str, Value)> = Vec::new();

    for row in &rows {
        let reported = read_schema(&emulator, row.domain, row.index, row.case).await;

        // The three sections every read of an index carries, the aliases of an index no name
        // points at among them: an empty object, present.
        for section in ["aliases", "mappings", "settings"] {
            assert!(
                at(&reported, section).is_some(),
                "case {}: expected the {section} section, got {reported:?}",
                row.case
            );
        }
        assert_eq!(
            at(&reported, "aliases"),
            Some(&json!({})),
            "case {}: expected an empty aliases object, got {:?}",
            row.case,
            at(&reported, "aliases")
        );

        // The members the cluster fills in, each a function of THIS domain's record.
        let (arn, engine_version, created_at) = record(&emulator, row.domain, row.index);
        let derived = [
            (PROVIDED_NAME, row.index.to_string()),
            (UUID, index_uuid(&arn, row.index)),
            (CREATION_DATE, epoch_millis(created_at).to_string()),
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
        // The id's own FORM, stated here rather than taken from the function that mints it: a
        // client reads it as an opaque token of the alphabet the engine names an index in, so
        // it names nothing of the request and carries no separator.
        let id = text(&reported, &format!("settings/index/{UUID}")).unwrap_or_default();
        assert!(
            !id.is_empty()
                && id != row.index
                && id
                    .chars()
                    .all(|part| part.is_ascii_alphanumeric() || "-_".contains(part)),
            "case {}: expected the id the cluster gave the index as an opaque token, got {id:?}",
            row.case
        );

        let build = engine_build_id(&engine_version).to_string();
        let version_path = format!("settings/index/{SETTING_VERSION}/{VERSION_CREATED}");
        assert_eq!(
            text(&reported, &version_path).as_deref(),
            Some(build.as_str()),
            "case {}: expected the engine build of {engine_version} ({build}), got {:?}",
            row.case,
            at(&reported, &version_path)
        );

        // The descriptor of every property this index enriches, whichever write enriched it,
        // and of no other property it maps.
        for property in row.all_enriched() {
            let configuration = format!("mappings/properties/{property}/{PROPERTY_ENRICHMENT}");
            let field = embedding_field(property);
            assert_eq!(
                text(&reported, &format!("{configuration}/{EMBEDDING_FIELD}")).as_deref(),
                Some(field.as_str()),
                "case {}: expected {property} to carry the embedding field {field:?}, got {:?}",
                row.case,
                at(&reported, &configuration)
            );
            assert_eq!(
                text(&reported, &format!("{configuration}/{LANGUAGE_OPTION}")).as_deref(),
                Some(DEFAULT_LANGUAGE_OPTION),
                "case {}: expected {property} to carry the language {DEFAULT_LANGUAGE_OPTION:?}, \
                 got {:?}",
                row.case,
                at(&reported, &configuration)
            );
        }
        for property in row.plain {
            let mapping = format!("mappings/properties/{property}");
            assert!(
                at(&reported, &mapping).is_some(),
                "case {}: expected {property} to be mapped at all, got {:?}",
                row.case,
                at(&reported, "mappings")
            );
            assert!(
                at(&reported, &format!("{mapping}/{PROPERTY_ENRICHMENT}")).is_none(),
                "case {}: expected no enrichment on the plain property {property}, got {:?}",
                row.case,
                at(&reported, &mapping)
            );
        }

        // The pipelines the enrichment installs, named after this index — and neither member
        // at all for an index that enriches nothing, which has no pipeline to be routed
        // through.
        let pipelines = [
            (
                "settings/index/default_pipeline",
                ingest_pipeline_id(row.index),
            ),
            (
                "settings/index/search/default_pipeline",
                search_pipeline_id(row.index),
            ),
        ];
        for (path, expected) in pipelines {
            let found = text(&reported, path);
            if row.all_enriched().next().is_none() {
                assert!(
                    found.is_none(),
                    "case {}: expected no {path} for an index enriching nothing, got {found:?}",
                    row.case
                );
            } else {
                assert_eq!(
                    found.as_deref(),
                    Some(expected.as_str()),
                    "case {}: expected {path} reported as {expected:?}, got {found:?}",
                    row.case
                );
            }
        }

        reported_by_pair.push((row.domain, row.index, reported));
    }

    // One index NAME, two domains: each read is of the index of the domain it addressed, so
    // the id and the engine build differ and neither domain reports the other's enrichment.
    let shared: Vec<&(&str, &str, Value)> = reported_by_pair
        .iter()
        .filter(|(_, index, _)| *index == SHARED_INDEX)
        .collect();
    assert_eq!(
        shared.len(),
        2,
        "the table must hold one row per domain for {SHARED_INDEX}, got {}",
        shared.len()
    );
    for member in [
        UUID.to_string(),
        format!("{SETTING_VERSION}/{VERSION_CREATED}"),
    ] {
        let path = format!("settings/index/{member}");
        let first = text(&shared[0].2, &path);
        let second = text(&shared[1].2, &path);
        assert!(
            first.is_some() && first != second,
            "case the shared index name: expected {member} to follow from the domain, got \
             {first:?} on {} and {second:?} on {}",
            shared[0].0,
            shared[1].0
        );
    }
    for (domain, _, reported) in &shared {
        let (ours, theirs) = if *domain == EARLY_DOMAIN {
            ("title", "summary")
        } else {
            ("summary", "title")
        };
        assert!(
            at(reported, &format!("mappings/properties/{ours}/{PROPERTY_ENRICHMENT}")).is_some(),
            "case the shared index name on {domain}: expected {ours} enriched, got {:?}",
            at(reported, "mappings")
        );
        assert!(
            at(reported, &format!("mappings/properties/{theirs}/{PROPERTY_ENRICHMENT}")).is_none(),
            "case the shared index name on {domain}: expected no enrichment on {theirs}, which \
             the other domain's index of this name enriches, got {:?}",
            at(reported, "mappings")
        );
    }
}
