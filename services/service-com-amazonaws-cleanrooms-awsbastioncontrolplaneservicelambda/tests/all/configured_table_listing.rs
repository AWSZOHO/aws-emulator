// SPDX-License-Identifier: CC0-1.0

//! `ListConfiguredTables`: the configured tables this account and region hold.
//!
//! The rules under test:
//!
//! * the listing reports one summary per stored configured table, in creation order,
//!   projected from the SAME record `GetConfiguredTable` returns and narrowed to the
//!   members `ConfiguredTableSummary` declares;
//! * it pages on `maxResults`/`nextToken`, so a page never carries more rows than asked
//!   and resuming on the returned token yields every table exactly once;
//! * it follows state: an empty store reports an empty list, a create adds exactly its own
//!   row, a create of an analysis rule shows up in that row's `analysisRuleTypes`, and a
//!   delete removes the row;
//! * a `maxResults` outside the declared range and a `nextToken` the service never handed
//!   out are refused with the modelled error for that failure, and a read changes nothing
//!   a later caller sees.
//!
//! The tables vary what those rules generalise over: every `TableReference` member and
//! every `AnalysisMethod`, tables with and without a selected-analysis-method list, page
//! sizes that divide the set evenly and unevenly plus each published bound of
//! `maxResults`, and stores holding zero, one and several tables. Every request goes over
//! the wire through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{error_code, is_model_uuid, Emulator};
use super::cleanrooms_configured_table::{
    create_body, COLUMN_NAMES, ALL_ANALYSIS_METHODS, ALL_SELECTED_ANALYSIS_METHODS,
    ALL_TABLE_REFERENCE_TYPES,
};

/// The published bounds of `ListConfiguredTablesInput$maxResults` (model shape
/// `MaxResults`, range 1..100).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The members `ConfiguredTableSummary` declares (model shape `ConfiguredTableSummary`),
/// each of which the full `ConfiguredTable` carries under the same name.
const SUMMARY_MEMBERS: [&str; 9] = [
    "id",
    "arn",
    "name",
    "tableType",
    "createTime",
    "updateTime",
    "analysisRuleTypes",
    "analysisMethod",
    "selectedAnalysisMethods",
];

/// The members of the full `ConfiguredTable` that `ConfiguredTableSummary` does NOT
/// declare (model shapes `ConfiguredTable` and `ConfiguredTableSummary`).
const MEMBERS_NOT_IN_SUMMARY: [&str; 3] = ["description", "tableReference", "allowedColumns"];

impl Emulator {
    /// `ListConfiguredTables`, with `query` appended to the path as given.
    async fn list_configured_tables(&self, query: &str) -> (u16, Value) {
        self.call("GET", &format!("/configuredTables{query}"), None)
            .await
    }
}

/// The ids the listing reports, walking every page at `max_results`.
async fn listed_ids(emulator: &Emulator, max_results: Option<i64>) -> Vec<String> {
    let case = format!("maxResults={max_results:?}");
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match (&token, max_results) {
            (Some(t), Some(max)) => format!("?maxResults={max}&nextToken={t}"),
            (Some(t), None) => format!("?nextToken={t}"),
            (None, Some(max)) => format!("?maxResults={max}"),
            (None, None) => String::new(),
        };
        let (status, body) = emulator.list_configured_tables(&query).await;
        assert_eq!(
            status, 200,
            "case {case}: expected ListConfiguredTables 200, got {status} with {body}"
        );
        let page = body["configuredTableSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: no configuredTableSummaries in {body}"));
        if let Some(max) = max_results {
            assert!(
                page.len() as i64 <= max,
                "case {case}: page carried {} rows, more than asked",
                page.len()
            );
        }
        for summary in page {
            seen.push(
                summary["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: a summary carried no id: {summary}"))
                    .to_string(),
            );
        }
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        pages += 1;
        assert!(
            pages <= 50,
            "case {case}: pagination did not terminate, saw {seen:?}"
        );
        if token.is_none() {
            break;
        }
    }
    seen
}

/// Create one configured table per row of the round-trip table and return the ids in
/// creation order. Rows differ in `TableReference` member, `AnalysisMethod`, how many
/// allowed columns they name, and whether they configure `selectedAnalysisMethods`.
async fn create_table_set(emulator: &Emulator) -> Vec<String> {
    let mut created = Vec::new();
    for (row, table_type) in ALL_TABLE_REFERENCE_TYPES.iter().enumerate() {
        let analysis_method = ALL_ANALYSIS_METHODS[row % ALL_ANALYSIS_METHODS.len()];
        let description = if row % 2 == 0 {
            Some("a configured table the listing reports")
        } else {
            None
        };
        let mut body = create_body(
            &format!("listed-{row}"),
            table_type,
            analysis_method,
            description,
            row % COLUMN_NAMES.len() + 1,
        );
        // "When configured, you must specify at least two analysis methods", so the rows
        // that configure a selection name the whole `SelectedAnalysisMethod` catalog, and
        // only under the `MULTIPLE` method that allows both.
        if row % 2 == 1 {
            body["analysisMethod"] = json!("MULTIPLE");
            body["selectedAnalysisMethods"] = json!(ALL_SELECTED_ANALYSIS_METHODS.to_vec());
        }
        let (status, created_body) = emulator.create_configured_table(body).await;
        assert_eq!(
            status, 200,
            "setup row {row} ({table_type}): expected CreateConfiguredTable 200, got {status} \
             with {created_body}"
        );
        created.push(
            created_body["configuredTable"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("setup row {row}: no configuredTable.id in {created_body}"))
                .to_string(),
        );
    }
    created
}

#[tokio::test]
async fn list_configured_tables_pages_every_stored_table_exactly_once() {
    let emulator = Emulator::new();

    // An empty store: the required member is present and carries no rows, and a complete
    // page carries no token.
    let (status, body) = emulator.list_configured_tables("").await;
    assert_eq!(status, 200, "case empty: expected 200, got {status}: {body}");
    assert_eq!(
        body["configuredTableSummaries"].as_array().map(Vec::len),
        Some(0),
        "case empty: expected an empty configuredTableSummaries array, got {body}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case empty: a complete page must carry no nextToken, got {:?}",
        body.get("nextToken")
    );

    let created = create_table_set(&emulator).await;

    // Rows differ in page size: both published bounds of `maxResults`, a size that
    // divides the set evenly, one that does not, and unpaged.
    for max_results in [
        Some(MAX_RESULTS_MIN),
        Some(2),
        Some(3),
        Some(MAX_RESULTS_MAX),
        None,
    ] {
        let seen = listed_ids(&emulator, max_results).await;
        assert_eq!(
            seen, created,
            "case maxResults={max_results:?}: paging must yield every configured table once, in \
             creation order"
        );
    }
}

#[tokio::test]
async fn each_listed_summary_is_the_stored_table_narrowed_to_the_summary_shape() {
    let emulator = Emulator::new();
    let created = create_table_set(&emulator).await;

    // One of the tables carries an analysis rule, so `analysisRuleTypes` is exercised with
    // both an empty and a non-empty list. `AnalysisRuleList` requires joinColumns (len 1..)
    // and listColumns.
    let with_rule = &created[2];
    let (status, rule) = emulator
        .create_analysis_rule(
            with_rule,
            "LIST",
            json!({
                "v1": {
                    "list": {
                        "joinColumns": [COLUMN_NAMES[0]],
                        "listColumns": COLUMN_NAMES[1..].to_vec(),
                    }
                }
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateConfiguredTableAnalysisRule 200, got {status} with {rule}"
    );

    let (status, listed) = emulator.list_configured_tables("").await;
    assert_eq!(status, 200, "listing failed with {status}: {listed}");
    let summaries = listed["configuredTableSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("no configuredTableSummaries in {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        created.len(),
        "expected one summary per created table, got {listed}"
    );

    for summary in &summaries {
        let id = summary["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a summary carried no id: {summary}"));
        assert!(
            is_model_uuid(id),
            "case {id:?}: the summary id must have the modelled form, got {id:?}"
        );
        let (status, read) = emulator.get_configured_table(id).await;
        assert_eq!(
            status, 200,
            "case {id:?}: the listed table must be readable, got {status} with {read}"
        );
        let stored = &read["configuredTable"];
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary.get(member),
                stored.get(member),
                "case {id:?}: summary {member} must be the stored table's, got {:?} vs {:?}",
                summary.get(member),
                stored.get(member)
            );
        }
        for member in MEMBERS_NOT_IN_SUMMARY {
            assert!(
                summary.get(member).is_none(),
                "case {id:?}: the summary shape declares no {member}, got {:?}",
                summary.get(member)
            );
        }
        let expected_rule_types = if id == with_rule {
            json!(["LIST"])
        } else {
            json!([])
        };
        assert_eq!(
            summary["analysisRuleTypes"], expected_rule_types,
            "case {id:?}: expected analysisRuleTypes {expected_rule_types}, got {}",
            summary["analysisRuleTypes"]
        );
    }
}

#[tokio::test]
async fn the_listing_follows_every_create_and_delete() {
    let emulator = Emulator::new();

    let seen = listed_ids(&emulator, None).await;
    assert!(
        seen.is_empty(),
        "before any create the listing must be empty, got {seen:?}"
    );

    // Rows: a create at a time, each a different `TableReference` member, so the reported
    // order is the order the creates happened in rather than a fixed order of the catalog.
    let mut expected: Vec<String> = Vec::new();
    for (row, table_type) in ALL_TABLE_REFERENCE_TYPES.iter().rev().enumerate() {
        let (status, created) = emulator
            .create_configured_table(create_body(
                &format!("follows-{row}"),
                table_type,
                ALL_ANALYSIS_METHODS[0],
                None,
                1,
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {table_type}: create failed with {status}: {created}"
        );
        expected.push(
            created["configuredTable"]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {table_type}: no configuredTable.id in {created}"))
                .to_string(),
        );
        let seen = listed_ids(&emulator, None).await;
        assert_eq!(
            seen, expected,
            "case {table_type}: the listing must report exactly the created tables"
        );
    }

    // A delete removes exactly its own row, and the rest keep their order. Deleting from
    // the middle outwards, so no row is privileged.
    while !expected.is_empty() {
        let gone = expected.remove(expected.len() / 2);
        let (status, body) = emulator.delete_configured_table(&gone).await;
        assert_eq!(
            status, 204,
            "case {gone:?}: delete failed with {status}: {body}"
        );
        let seen = listed_ids(&emulator, None).await;
        assert_eq!(
            seen, expected,
            "case {gone:?}: a deleted configured table must leave the listing"
        );
    }
}

#[tokio::test]
async fn the_listing_refuses_input_the_model_or_the_state_cannot_satisfy() {
    let emulator = Emulator::new();
    let created = create_table_set(&emulator).await;

    // One past each published bound of `maxResults`.
    for max_results in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1] {
        let (status, refused) = emulator
            .list_configured_tables(&format!("?maxResults={max_results}"))
            .await;
        assert_eq!(
            status, 400,
            "case maxResults={max_results}: expected a 400 refusal, got {status} with {refused}"
        );
    }
    // And each bound itself is accepted.
    for max_results in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        let (status, body) = emulator
            .list_configured_tables(&format!("?maxResults={max_results}"))
            .await;
        assert_eq!(
            status, 200,
            "case maxResults={max_results}: a published bound must be accepted, got {status} \
             with {body}"
        );
    }

    // A token the service never handed out: not hex at all, hex of an id no create minted,
    // and the empty token.
    for token in ["not-hex", "6e6f742d612d6b6e6f776e2d6964", ""] {
        let (status, refused) = emulator
            .list_configured_tables(&format!("?nextToken={token}"))
            .await;
        assert_eq!(
            status, 400,
            "case nextToken={token:?}: expected a 400 refusal, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case nextToken={token:?}: expected ValidationException, got {refused}"
        );
    }

    // The refusals left the store exactly where it was.
    let seen = listed_ids(&emulator, None).await;
    assert_eq!(
        seen, created,
        "a refused listing must not change what the store holds"
    );
}

#[tokio::test]
async fn listing_configured_tables_does_not_change_what_a_later_caller_sees() {
    let emulator = Emulator::new();
    create_table_set(&emulator).await;

    // Rows: the same request repeated at each page size, including a partial first page.
    for max_results in [Some(MAX_RESULTS_MIN), Some(2), Some(MAX_RESULTS_MAX), None] {
        let query = match max_results {
            Some(max) => format!("?maxResults={max}"),
            None => String::new(),
        };
        let (_, first) = emulator.list_configured_tables(&query).await;
        let (_, again) = emulator.list_configured_tables(&query).await;
        assert_eq!(
            first, again,
            "case maxResults={max_results:?}: a read must answer the same twice"
        );
        let whole = listed_ids(&emulator, max_results).await;
        let after = listed_ids(&emulator, max_results).await;
        assert_eq!(
            whole, after,
            "case maxResults={max_results:?}: paging through the listing must not consume it"
        );
    }
}
