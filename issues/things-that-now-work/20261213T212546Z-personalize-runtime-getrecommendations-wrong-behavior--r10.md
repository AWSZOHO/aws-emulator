Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 051ace35803f0652d29021d384859d570c4684a1

# The metadataColumns cap counts list ENTRIES while the crate's own rule counts dataset FIELDS, so a request naming 10 columns in 11 spellings is refused

_Filed: 2026-12-13T21:25:46Z_
_Operation: GetRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `051ace35803f0652d29021d384859d570c4684a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` states the documented `metadataColumns` maximum ("The maximum number of columns you can provide is 10") in one place, `capped_items_columns`, whose own doc says it measures "The columns the `ITEMS` key names". It measures `requested.len()` — the number of list ENTRIES the caller wrote.

The same module, in the sibling function that admits those columns, states the opposite rule for what counts as ONE column: `metadata_columns_in_catalog`'s doc says "asking twice for one field in two spellings asks for one column", and its code enforces exactly that by de-duplicating the requested list through the crate's field-identity correspondence (`columns::is_among`) before returning it.

So the two halves of the same `metadataColumns` reading disagree about what a "column" is. A request whose `ITEMS` list names 10 distinct Items-dataset fields but writes one of them under two spellings (11 entries, e.g. `RUNTIME_MINUTES` and `runtimeMinutes`) is refused with `InvalidInputException` "at most 10 columns can be provided", although by the crate's own rule — and by the list `metadata_columns_in_catalog` would have admitted — the request provides 10 columns, inside the documented maximum. The same miscount is what `metadata_bounded_max` is built on, so the refusal is reached in both metadata-bearing operations (`GetRecommendations` step 1 and `GetPersonalizedRanking` step 1) before anything is resolved.

The whole point of the `columns` module is that "every reader here asks a row for a FIELD and not for a string" — the cap is the one reader of a column name in this crate that still asks for a string.

## Evidence

The cap, documented as measuring the columns the key NAMES but counting list entries — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:1114-1134`:
```
/// The columns the `ITEMS` key names, measured against "The maximum number of columns
/// you can provide is 10" — the one `metadataColumns` rule whose violation would LOWER
/// the maximum another member is measured against, since a map past the cap is a map
/// that asks for metadata.
...
fn capped_items_columns(
    metadata_columns: Option<&HashMap<String, Vec<String>>>,
) -> Result<Option<&[String]>, Denied> {
    let Some(requested) = items_metadata_columns(metadata_columns) else {
        return Ok(None);
    };
    if requested.len() > MAX_METADATA_COLUMNS {
        return Err(Denied::constraint(
            METADATA_COLUMNS_PATH,
            &format!("at most {MAX_METADATA_COLUMNS} columns can be provided"),
        ));
    }
```

The crate's own rule for what ONE column is — `src/state.rs:1233-1239`:
```
/// A requested column NAMES a field of that dataset, so it is matched against the
/// catalog's columns as a field name ([`columns`]) and not as a string: a request naming
/// the field the way a schema spells it asks for the column whichever spelling the
/// catalog keys the value under, and asking twice for one field in two spellings asks for
/// one column.
```
and the code that enforces it — `src/state.rs:1270-1272`:
```
        if !columns::is_among(columns.iter().map(String::as_str), column) {
            columns.push(column.clone());
        }
```

The modelled sentence the cap is taken from — `smithy_query(query="doc", shape="GetRecommendationsRequest", member="metadataColumns")`: "The map key is `ITEMS` and the value is a list of column names from your Items dataset. The maximum number of columns you can provide is 10." (restated at `src/state.rs:130-133`).

The module whose whole premise the cap breaks — `src/state/columns.rs:16-19`:
```
//! So every reader here asks a row for a FIELD and not for a string: a clause's
//! `Items.<COLUMN>` / `Interactions.<COLUMN>`, a requested `metadataColumns` entry and the
//! `PredictedItem$metadata` map each name a dataset field, and each is matched against a
//! row's keys through that correspondence rather than by exact string equality.
```

Callers that reach it before anything is resolved — `src/ops/get_recommendations.rs:268-269` (`registry::metadata_bounded_max(input.metadata_columns.as_ref()).map_err(deny)?`) and `src/ops/get_personalized_ranking.rs:244-245` (the same call).

Test coverage that does NOT pin this case: every existing cap test feeds DISTINCT names — `tests/all/request_only_refusal_order.rs:218-225` ("`count` distinct Items-dataset column names, for `metadataColumns`", used at `:335`, `:342`, `:454`, `:876`), `tests/all/constraint_clause_value_withholding.rs:93`, `:181-182`, `:344`, and `tests/all/metadata_enabled_requirement_clause.rs:134`, `:193`. The field-identity suite sends ONE reader spelling per request (`tests/all/one_column_per_dataset_field.rs:273-282`, `:294-296`, via `reported_value`), so no test ever puts two spellings of one field in a single `metadataColumns` list — the cap at `state.rs:1128` and the de-duplication at `state.rs:1270` are never exercised against the same list.

## Steps to Reproduce

1. Register a campaign with metadata in recommendations enabled whose Items catalog carries 10 distinct columns, one of them named `RUNTIME_MINUTES` (`registry::register_campaign` with `Campaign::new(..).with_metadata_enabled()`).
2. POST /recommendations with `campaignArn`, `userId` and `metadataColumns: {"ITEMS": ["RUNTIME_MINUTES", "runtimeMinutes", <the 9 other column names>]}` — 11 list entries naming 10 distinct dataset fields.
3. Observe HTTP 400 `InvalidInputException` with "Value at 'metadataColumns' failed to satisfy constraint: at most 10 columns can be provided", produced by `src/state.rs:1128` counting `requested.len() == 11`.
4. Read `src/state.rs:1233-1239` and `:1270-1272`: by the crate's own rule the same list asks for 10 columns, and `metadata_columns_in_catalog` would have admitted exactly 10 — so the refused request is inside the documented maximum the cap claims to measure.
5. Repeat against POST /personalize-ranking with the same `metadataColumns` map: `src/ops/get_personalized_ranking.rs:244-245` reaches the identical refusal through `metadata_bounded_max`.
