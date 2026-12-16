// SPDX-License-Identifier: CC0-1.0

//! What this service's `ImportTask` projection says about the TAG CONTAINER, end to end
//! over HTTP.
//!
//! THE RULE UNDER TEST: an import task's `tags` is the task's tag container rather than one
//! more optional setting — `ImportTask.tags` targets `TagsMap`, a map of `@length` 0..50
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#TagsMap")`), whose lower bound is a
//! map with no entry — so every answer carrying a task reports `tags`: the pairs the start
//! named, and the EMPTY MAP when it named none. The container is reported by the answer to
//! the start, by the task once it has settled, and by every element of a `ListImports` page,
//! whatever its position on it, so a client reading `importTask.tags[key]` without a null
//! guard never faults.
//!
//! The rows differ along what the start request carries for the member the rule generalises
//! over: no `tags` member at all, an explicitly empty map, one pair, several pairs, and the
//! modelled maximum key and value lengths (`TagKey` @length 0..256, `TagValue` @length
//! 0..256). The recorded `StartImport(s3BucketSource=…)` with no tags is ONE row.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the sheet the imports read is
//! staged in the emulator's own Amazon S3. The harness (`Imports`) is the one
//! `inventory_import.rs` defines.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::inventory_import::Imports;

/// The key the sheet every row of this suite imports is staged under. `.csv`, as the
/// modelled `S3Key` pattern (`^[^\x00]{1,1020}\.csv$`) requires of an import source.
const SHEET_KEY: &str = "inventory/tagged.csv";

/// The sheet those imports read: the import template's own headings, one row.
const SHEET: &str = "mgn:wave:name,mgn:app:name\ncutover-wave,billing\n";

/// The class a start request spans for its `tags` member.
fn tag_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("no tags member at all", json!({})),
        ("an explicitly empty tag map", json!({"tags": {}})),
        ("one pair", json!({"tags": {"env": "dev"}})),
        (
            "several pairs",
            json!({"tags": {"env": "dev", "team": "migration"}}),
        ),
        (
            // The modelled maxima: `TagKey` @length 0..256, `TagValue` @length 0..256.
            "the modelled maximum key and value lengths",
            json!({"tags": {"k".repeat(256): "v".repeat(256)}}),
        ),
    ]
}

/// The tag container a start carrying `request` owes every answer about the task: the pairs
/// it named, and the empty map when it named none.
fn requested_tags(request: &Value) -> Value {
    request.get("tags").cloned().unwrap_or_else(|| json!({}))
}

/// Assert that `task` carries the tag container `owed`.
fn assert_tag_container(case: &str, answered_by: &str, owed: &Value, task: &Value) {
    assert_eq!(
        task.get("tags"),
        Some(owed),
        "case {case:?}: {answered_by} must carry the tag container {owed:?}, got {:?}",
        task.get("tags")
    );
}

/// The `importID` the task `answered` carries.
fn id_of(case: &str, answered: &Value) -> String {
    answered["importID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no importID in {answered:?}"))
        .to_string()
}

/// Every element of every `ListImports` page, walked at `max_results` elements a page
/// through the token the previous page answered, keyed by the `importID` each element
/// carries — so an assertion reads the element for a task and never "the first one on the
/// page".
async fn every_listed(imports: &Imports, case: &str, max_results: usize) -> BTreeMap<String, Value> {
    let mut found: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    // A generous bound on the pages one listing can take, so a token that never settles
    // fails the case instead of looping forever.
    for _ in 0..64 {
        let mut request = json!({"maxResults": max_results});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let page = imports.list_imports(&request).await;
        for item in page["items"].as_array().cloned().unwrap_or_default() {
            found.insert(id_of(case, &item), item);
        }
        match page["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return found,
        }
    }
    panic!("case {case:?}: the listing never stopped answering a nextToken")
}

/// Every answer about an import task carries its tag container — the start's own answer, the
/// task once it has settled, and each element of a `ListImports` page — as the pairs the
/// start named or, when it named none, the empty map.
#[tokio::test]
async fn every_answer_about_an_import_task_carries_its_tag_container() {
    let imports = Imports::new().await;
    imports.stage(SHEET_KEY, SHEET).await;

    let mut owed: BTreeMap<String, Value> = BTreeMap::new();
    for (case, request) in tag_rows() {
        let task = imports.started(case, SHEET_KEY, request.clone()).await;
        let tags = requested_tags(&request);
        assert_tag_container(case, "StartImport", &tags, &task);

        // The container is a property of the record, so the task reports it once it has
        // settled too — the same map, from the same stored tags.
        let import_id = id_of(case, &task);
        let settled = imports.settled(case, &import_id).await;
        assert_tag_container(case, "the settled task", &tags, &settled);
        owed.insert(import_id, tags);
    }

    // Pages of one, of two, of exactly the set and of one more than it: the same container
    // for the same task, wherever it falls.
    for size in [1usize, 2, owed.len(), owed.len() + 1] {
        let reached = format!("pages of {size}");
        let listed = every_listed(&imports, &reached, size).await;
        assert_eq!(
            listed.len(),
            owed.len(),
            "case {reached:?}: the listing must carry every import, got {listed:?}"
        );
        for (import_id, tags) in &owed {
            let item = listed
                .get(import_id)
                .unwrap_or_else(|| panic!("case {reached:?}: {import_id:?} is not listed"));
            assert_tag_container(&reached, "ListImports", tags, item);
        }
    }
}
