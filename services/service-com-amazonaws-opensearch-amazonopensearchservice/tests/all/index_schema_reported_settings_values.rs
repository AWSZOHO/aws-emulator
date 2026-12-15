// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning WHAT EACH VALUE IS WORTH in the `settings` block the modelled
//! index read serves — the third reading of that document, beside the sibling suites that pin
//! which sections and members stand in it ([`super::index_schema_document_sections`]) and
//! which settings a write establishes ([`super::index_schema_projection`]).
//!
//! The rules asserted, each over a table rather than over one call:
//!
//! * every setting a read reports is the TEXT that value spells, whatever JSON type the write
//!   carried it as and however deep below the index section it stands — so a count written as
//!   a number, a flag written as a boolean, a fraction and the elements of a list all read
//!   back as text, and nothing in the whole block reads back as a number or a boolean;
//! * the members the cluster fills in carry the form the service gives them, each derived from
//!   the index's own record rather than remembered: the name the index was created under, an
//!   id written in the form the engine names an index by, the creation instant in epoch
//!   milliseconds and the engine build of the release the domain runs — all four as text, and
//!   the same on a second read.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    engine_build_id, epoch_millis, index_uuid, CREATION_DATE, PROVIDED_NAME, SETTING_VERSION, UUID,
    VERSION_CREATED,
};

use super::domain_lifecycle::Emulator;
use super::index_registry::{created_index, index_serving_domain};
use super::index_schema_updates::read_schema;

/// The domain every case of this suite drives.
const DOMAIN: &str = "settings-values";

/// The value standing at a `/`-separated path of the reported document.
fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
    let mut node = document;
    for section in path.split('/') {
        node = node.get(section)?;
    }
    Some(node)
}

/// One create whose reported settings a case asserts: the settings the create carries and,
/// for each, the path below the index section it is reported at and the value it must be
/// reported as.
struct Row {
    case: &'static str,
    index: &'static str,
    settings: Value,
    reported: Vec<(&'static str, Value)>,
}

/// The table: one row per JSON type a settings value can be written as, plus one per place it
/// can stand — directly in the index section, a section down, and several sections down.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a count written as a whole number",
            index: "numeric-settings",
            settings: json!({ "number_of_shards": 3, "max_result_window": 20_000 }),
            reported: vec![
                ("number_of_shards", json!("3")),
                ("max_result_window", json!("20000")),
            ],
        },
        Row {
            case: "a count written as zero",
            index: "zero-settings",
            settings: json!({ "number_of_replicas": 0 }),
            reported: vec![("number_of_replicas", json!("0"))],
        },
        Row {
            case: "a count already written as text",
            index: "textual-settings",
            settings: json!({ "number_of_shards": "2", "refresh_interval": "30s" }),
            reported: vec![
                ("number_of_shards", json!("2")),
                ("refresh_interval", json!("30s")),
            ],
        },
        Row {
            case: "a flag written as a boolean, at the top of the section and below it",
            index: "boolean-settings",
            settings: json!({ "knn": true, "blocks": { "read_only": false } }),
            reported: vec![
                ("knn", json!("true")),
                ("blocks/read_only", json!("false")),
                ("blocks", json!({ "read_only": "false" })),
            ],
        },
        Row {
            case: "a fraction, several sections below the index section",
            index: "fractional-settings",
            settings: json!({ "merge": { "policy": { "deletes_pct_allowed": 12.5 } } }),
            reported: vec![("merge/policy/deletes_pct_allowed", json!("12.5"))],
        },
        Row {
            case: "a list, whose every element is a value of its own",
            index: "listed-settings",
            settings: json!({ "sort": { "field": ["title", 2, true] } }),
            reported: vec![("sort/field", json!(["title", "2", "true"]))],
        },
    ]
}

/// RULE, asserted over the whole block: no value a read reports in the settings block is a
/// number or a boolean — a setting is reported as the text it spells, all the way down.
fn assert_every_leaf_is_text(value: &Value, path: &str, case: &str) {
    match value {
        Value::Object(members) => {
            for (member, value) in members {
                assert_every_leaf_is_text(value, &format!("{path}/{member}"), case);
            }
        }
        Value::Array(elements) => {
            for (position, element) in elements.iter().enumerate() {
                assert_every_leaf_is_text(element, &format!("{path}/{position}"), case);
            }
        }
        leaf => assert!(
            leaf.is_string(),
            "case {case}: expected the setting at {path} reported as text, got {leaf:?}"
        ),
    }
}

#[tokio::test]
async fn every_reported_setting_is_the_text_that_value_spells() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    for row in rows() {
        created_index(
            &emulator,
            DOMAIN,
            row.index,
            &json!({ "settings": { "index": row.settings } }),
            row.case,
        )
        .await;
        let reported = read_schema(&emulator, DOMAIN, row.index, row.case).await;

        for (setting, expected) in &row.reported {
            let path = format!("settings/index/{setting}");
            assert_eq!(
                at(&reported, &path),
                Some(expected),
                "case {}: expected {setting} reported as {expected:?}, got {:?}",
                row.case,
                at(&reported, &path)
            );
        }

        let block = at(&reported, "settings/index").unwrap_or_else(|| {
            panic!(
                "case {}: expected a settings.index block, got {reported:?}",
                row.case
            )
        });
        assert_every_leaf_is_text(block, "settings/index", row.case);
    }
}

/// The domain's own ARN and engine version, and when the store says `index` was created —
/// read the way a handler reaches the store, so the case asserts the reported members are
/// DERIVED from the index's record rather than merely well formed.
fn record(emulator: &Emulator, index: &str) -> (String, String, std::time::SystemTime) {
    let store = emulator.store();
    let guard = store.lock();
    let domain = guard
        .domains
        .get(DOMAIN)
        .unwrap_or_else(|| panic!("expected the store to hold domain {DOMAIN}"));
    let held = domain
        .indexes
        .get(index)
        .unwrap_or_else(|| panic!("expected the store to hold index {index}"));
    (
        domain.arn.clone(),
        domain.engine_version.clone(),
        held.created_at,
    )
}

/// How many characters an index id is written with: 16 bytes in the URL-safe base64 alphabet
/// without padding, the form every reader of an index's id carries it in (the engine's own
/// index id, as `state::index_uuid` states it).
const INDEX_ID_LENGTH: usize = 22;

/// Whether `id` is written that way: that many characters, each of the URL-safe base64
/// alphabet.
fn is_index_id(id: &str) -> bool {
    id.chars().count() == INDEX_ID_LENGTH
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character))
}

#[tokio::test]
async fn the_cluster_filled_settings_are_derived_from_the_indexs_own_record() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;

    // Several indexes of one domain, so each case asserts the members are the INDEX's rather
    // than the domain's: two indexes of one domain differ in every one of them but the engine
    // build they were created on.
    let indexes = ["first-index", "second-index", "third-index"];
    for index in indexes {
        created_index(
            &emulator,
            DOMAIN,
            index,
            &json!({ "mappings": { "properties": { "title": { "type": "text" } } } }),
            index,
        )
        .await;
    }

    let mut ids: Vec<String> = Vec::new();
    for index in indexes {
        let reported = read_schema(&emulator, DOMAIN, index, index).await;
        let (arn, engine_version, created_at) = record(&emulator, index);
        let expected = json!({
            PROVIDED_NAME: index,
            UUID: index_uuid(&arn, index),
            CREATION_DATE: epoch_millis(created_at).to_string(),
        });
        for (member, expected) in expected.as_object().into_iter().flatten() {
            let path = format!("settings/index/{member}");
            assert_eq!(
                at(&reported, &path),
                Some(expected),
                "case {index}: expected {member} reported as {expected:?}, got {:?}",
                at(&reported, &path)
            );
        }
        let build = engine_build_id(&engine_version).to_string();
        let path = format!("settings/index/{SETTING_VERSION}/{VERSION_CREATED}");
        assert_eq!(
            at(&reported, &path),
            Some(&json!(build)),
            "case {index}: expected the engine build {build:?}, got {:?}",
            at(&reported, &path)
        );

        let id = at(&reported, &format!("settings/index/{UUID}"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            is_index_id(&id),
            "case {index}: expected an index id of {INDEX_ID_LENGTH} URL-safe base64 \
             characters, got {id:?}"
        );
        assert!(
            !ids.contains(&id),
            "case {index}: expected an id of this index's own, got {id:?} again after {ids:?}"
        );
        ids.push(id);

        // A read reports, it does not mint: the next caller is told the same four members.
        let again = read_schema(&emulator, DOMAIN, index, index).await;
        assert_eq!(
            at(&again, "settings/index"),
            at(&reported, "settings/index"),
            "case {index}: expected a second read to report the same settings, got {:?}",
            at(&again, "settings/index")
        );
    }
}
