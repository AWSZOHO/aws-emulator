// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests pinning the `aliases` block of the document the modelled index read
//! serves — the one section the sibling suites assert only for an index NO name points at
//! ([`super::index_schema_document_sections`], [`super::index_schema_enriched_read_members`]
//! and [`super::index_schema_projection`] each read it as the empty object).
//!
//! The rule asserted, over a table of indexes rather than over one call: the read reports the
//! index as the cluster holds it, so its `aliases` member carries the names that point at
//! that index — EMPTY for an index no alias names rather than a member a client has to test
//! for, and otherwise one member per alias, under the alias's own name and carrying what the
//! write that established it declared. The names are established by either write that can
//! point one at an index: the index create's own `aliases` section, and the alias actions a
//! client applies later.
//!
//! The rows differ along how many names point at the index, what each declaration carries
//! (nothing, the write flag, a filter, a routing value), and which write established it, so no
//! row's expectation can be met by a case keyed to the shape of one request.
//!
//! Beside the read, each case asserts the name is BACKED on the cluster: a document write
//! addressed to the alias lands in the index the alias names, which is what makes the name an
//! address rather than a member of a report.

use serde_json::{json, Value};

use super::domain_lifecycle::{Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_data_plane::{endpoint_of, rest};
use super::index_registry::{created_index, index_serving_domain};
use super::index_schema_updates::read_schema;

/// The domain every case of this suite drives, created and settled once per test.
const DOMAIN: &str = "declared-aliases";

/// The value standing at a `/`-separated path of the reported document.
fn at<'v>(document: &'v Value, path: &str) -> Option<&'v Value> {
    let mut node = document;
    for section in path.split('/') {
        node = node.get(section)?;
    }
    Some(node)
}

/// One index whose reported `aliases` block a case asserts: the aliases its create declares,
/// the ones an alias action adds afterwards, and the alias a write is then addressed to.
struct Row {
    case: &'static str,
    index: &'static str,
    /// The `aliases` section the create carries, as a client writes it — `None` for a create
    /// that declares none at all.
    declared: Option<Value>,
    /// The aliases an action adds after the create, as `(the alias, what it declares)`.
    added: Vec<(&'static str, Value)>,
    /// The alias a document write is then addressed to, which must land in `index`.
    write_alias: Option<&'static str>,
}

/// The table: one row per way an index comes to be pointed at by the names it is pointed at
/// by, and per kind of declaration one of those names can carry.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an index no name points at",
            index: "unaliased-index",
            declared: None,
            added: Vec::new(),
            write_alias: None,
        },
        Row {
            case: "an index whose create declares one name carrying nothing",
            index: "catalog-index",
            declared: Some(json!({ "catalog": {} })),
            added: Vec::new(),
            write_alias: Some("catalog"),
        },
        Row {
            case: "an index whose create declares a write alias beside a filtered one",
            index: "journal-index",
            declared: Some(json!({
                "journal-write": { "is_write_index": true },
                "journal-drafts": { "filter": { "term": { "state": "draft" } } }
            })),
            added: Vec::new(),
            write_alias: Some("journal-write"),
        },
        Row {
            case: "an index whose create declares one name and an action adds two more",
            index: "ledger-index",
            declared: Some(json!({ "ledger": { "is_write_index": false } })),
            added: vec![
                ("ledger-shard", json!({ "routing": "north" })),
                ("ledger-write", json!({ "is_write_index": true })),
            ],
            write_alias: Some("ledger-write"),
        },
        Row {
            case: "an index only an action points a name at",
            index: "archive-index",
            declared: None,
            added: vec![("archive", json!({}))],
            write_alias: Some("archive"),
        },
    ]
}

/// The `aliases` block the read must report for a row: every name either write established,
/// under its own name and carrying exactly what that write declared — the write flag included,
/// which is what a client rotating an alias reads back.
fn expected_aliases(row: &Row) -> Value {
    let mut expected = serde_json::Map::new();
    for (alias, declaration) in row
        .declared
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|section| section.iter().map(|(name, body)| (name.clone(), body.clone())))
        .chain(
            row.added
                .iter()
                .map(|(alias, body)| ((*alias).to_string(), body.clone())),
        )
    {
        expected.insert(alias, declaration);
    }
    Value::Object(expected)
}

/// The schema a create carries for a row: a mapping, plus the `aliases` section where the row
/// declares one.
fn create_schema(row: &Row) -> Value {
    let mut schema = json!({ "mappings": { "properties": { "title": { "type": "text" } } } });
    if let Some(declared) = &row.declared {
        schema["aliases"] = declared.clone();
    }
    schema
}

/// `POST /_aliases` adding `alias` to `index`, asserting the cluster acknowledged it.
async fn added_alias(
    emulator: &Emulator,
    host: &str,
    index: &str,
    alias: &str,
    declaration: &Value,
    case: &str,
) {
    let mut action = declaration.as_object().cloned().unwrap_or_default();
    action.insert("index".to_string(), json!(index));
    action.insert("alias".to_string(), json!(alias));
    let answer = rest(
        emulator,
        DEFAULT_ACCESS_KEY_ID,
        host,
        "POST",
        "/_aliases",
        Some(json!({ "actions": [{ "add": Value::Object(action) }] })),
    )
    .await;
    assert_eq!(
        (answer.status, answer.body["acknowledged"].as_bool()),
        (200, Some(true)),
        "case {case}: expected the alias {alias:?} to be added, got {} with {:?}",
        answer.status,
        answer.body
    );
}

#[tokio::test]
async fn the_read_reports_every_name_that_points_at_the_index() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;
    let host = endpoint_of(&emulator, DOMAIN);

    let rows = rows();
    for row in &rows {
        created_index(&emulator, DOMAIN, row.index, &create_schema(row), row.case).await;
        for (alias, declaration) in &row.added {
            added_alias(&emulator, &host, row.index, alias, declaration, row.case).await;
        }
    }

    for row in &rows {
        let reported = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        let expected = expected_aliases(row);
        assert_eq!(
            at(&reported, "aliases"),
            Some(&expected),
            "case {}: expected the aliases {expected:?}, got {:?}",
            row.case,
            at(&reported, "aliases")
        );

        // A read reports, it does not change: the next caller is told the same names.
        let again = read_schema(&emulator, DOMAIN, row.index, row.case).await;
        assert_eq!(
            at(&again, "aliases"),
            Some(&expected),
            "case {}: expected a second read to report the same names, got {:?}",
            row.case,
            at(&again, "aliases")
        );

        // The names are the INDEX's own: no other index of the domain reports them.
        for other in &rows {
            if other.index == row.index {
                continue;
            }
            let theirs = read_schema(&emulator, DOMAIN, other.index, other.case).await;
            let theirs = at(&theirs, "aliases").cloned().unwrap_or(Value::Null);
            for alias in expected.as_object().into_iter().flatten().map(|(name, _)| name) {
                assert!(
                    theirs.get(alias).is_none(),
                    "case {}: expected {alias:?} to point at {} alone, yet {} reports {theirs:?}",
                    row.case,
                    row.index,
                    other.index
                );
            }
        }
    }
}

#[tokio::test]
async fn every_reported_name_is_an_address_a_write_reaches_the_index_through() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;
    let host = endpoint_of(&emulator, DOMAIN);

    for row in rows() {
        created_index(&emulator, DOMAIN, row.index, &create_schema(&row), row.case).await;
        for (alias, declaration) in &row.added {
            added_alias(&emulator, &host, row.index, alias, declaration, row.case).await;
        }
        let Some(alias) = row.write_alias else {
            continue;
        };

        // The name the read reports is an address on the cluster: a write through it lands in
        // the index it names, which an index nothing established the alias on could not serve.
        let written = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &host,
            "POST",
            &format!("/{alias}/_doc/one"),
            Some(json!({ "title": "first" })),
        )
        .await;
        assert_eq!(
            (written.status, written.body["_index"].as_str()),
            (201, Some(row.index)),
            "case {}: expected a write through {alias:?} to land in {}, got {} with {:?}",
            row.case,
            row.index,
            written.status,
            written.body
        );
    }
}

#[tokio::test]
async fn a_name_an_action_takes_away_is_no_longer_reported() {
    let emulator = Emulator::new();
    index_serving_domain(&emulator, DOMAIN).await;
    let host = endpoint_of(&emulator, DOMAIN);

    // Two names point at the index, one from each write that can establish one, so removing
    // either leaves the other: the read reports the records the cluster holds rather than the
    // section a write once carried.
    let index = "rotated-index";
    let case = "an alias action takes a name away";
    created_index(
        &emulator,
        DOMAIN,
        index,
        &json!({ "aliases": { "rotated-by-create": {} } }),
        case,
    )
    .await;
    added_alias(
        &emulator,
        &host,
        index,
        "rotated-by-action",
        &json!({}),
        case,
    )
    .await;

    for removed in ["rotated-by-create", "rotated-by-action"] {
        let answer = rest(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &host,
            "POST",
            "/_aliases",
            Some(json!({ "actions": [
                { "remove": { "index": index, "alias": removed } }
            ] })),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected {removed:?} to be removed, got {} with {:?}",
            answer.status, answer.body
        );

        let reported = read_schema(&emulator, DOMAIN, index, case).await;
        let reported = at(&reported, "aliases").cloned().unwrap_or(Value::Null);
        assert!(
            reported.get(removed).is_none(),
            "case {case}: expected {removed:?} gone from the report, got {reported:?}"
        );
    }

    let reported = read_schema(&emulator, DOMAIN, index, case).await;
    assert_eq!(
        at(&reported, "aliases"),
        Some(&json!({})),
        "case {case}: expected the empty object once no name points at the index, got {:?}",
        at(&reported, "aliases")
    );
}
