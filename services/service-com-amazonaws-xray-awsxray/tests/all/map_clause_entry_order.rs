// SPDX-License-Identifier: CC0-1.0

//! The ORDER a constraint clause states a submitted MAP's entries in, written out
//! here rather than derived from the service.
//!
//! The rule: a map refused for breaking the `@length` its model declares is quoted
//! in the clause as `{<key>=<value>, …}` over the entries in the order the HASH
//! TABLE holding them is walked — ascending bucket, the bucket being the low bits
//! of the key's 31-based string hash folded by its own high half, taken at the
//! table width the entry COUNT decides (sixteen buckets, doubled whenever the
//! entries pass three quarters of the width). So the stated order is a function of
//! the KEYS and the entry count alone: not the order the request wrote them in, not
//! key order, and not the order of any one operation or member.
//!
//! `quoted_collection_clause.rs` is the suite about WHAT such a clause quotes, over
//! both forms of a collection, with its expected order taken from the one
//! derivation of it (`service_common::submitted_collections::hashed_entry_order`).
//! This one is about the order ALONE and takes nothing from that derivation: every
//! order below is WRITTEN OUT, worked out by hand from the rule above
//! (`service_common::submitted_collections::map_entry_table_buckets` and
//! `map_entry_bucket` state the width and the bucket; `AttributeMap`'s maximum of
//! five comes from the model, `smithy_query(query="shape",shape="AttributeMap")`),
//! so the derivation itself is asserted instead of restated.
//!
//! The rows differ along what the rule generalises over: the LENGTH and text of the
//! keys (a long shared prefix, single characters, keys mixing digits with letters),
//! the number of entries (six, and thirteen — past three quarters of sixteen, so
//! the table has doubled and the same keys would be stated differently at the width
//! six of them are held at), and the order the request wrote the entries in
//! (ascending for one row, descending for another, stated the same way either way).
//!
//! The bodies are JSON TEXT rather than documents, because the order a JSON object
//! writes its members in is exactly what these cases vary and a document would hold
//! them in an order of its own.

use serde_json::json;

use super::xray_wire::{Answer, Xray};

/// The modelled maximum of `AttributeMap`
/// (`smithy_query(query="shape",shape="AttributeMap")`).
const MAX_ATTRIBUTES: usize = 5;

/// The rule name every refused body below carries; nothing may be created for it.
const PROBE_RULE: &str = "order-probe";

/// The refusal message of an answer, or the empty string.
fn said(answer: &Answer) -> &str {
    answer.message().unwrap_or_default()
}

/// The entries as the request's JSON object writes them, in the order given.
fn submitted_object(entries: &[(&str, &str)]) -> String {
    let written: Vec<String> = entries
        .iter()
        .map(|(key, value)| format!("\"{key}\":\"{value}\""))
        .collect();
    format!("{{{}}}", written.join(","))
}

/// The map as a clause quotes it, over the entries in the order given — which for
/// an expectation below is the order written out by hand.
fn quoted(entries: &[(&str, &str)]) -> String {
    let rendered: Vec<String> = entries
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// AWS's one-error validation envelope over a `@length` MAXIMUM clause, spelled
/// here so the test pins the text.
fn too_long_clause(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'samplingRule.attributes' failed to \
         satisfy constraint: Member must have length less than or equal to {MAX_ATTRIBUTES}"
    )
}

/// A `CreateSamplingRule` body whose every other member is accepted, so the map's
/// own `@length` is the only constraint a row breaks.
fn create_with(entries: &[(&str, &str)]) -> String {
    format!(
        r#"{{"SamplingRule":{{"RuleName":"{PROBE_RULE}","ResourceARN":"*","Priority":500,"FixedRate":0.05,"ReservoirSize":1,"ServiceName":"*","ServiceType":"*","Host":"*","HTTPMethod":"*","URLPath":"*","Version":1,"Attributes":{}}}}}"#,
        submitted_object(entries)
    )
}

/// One case: the entries as the request writes them, and the order the clause must
/// state them in.
struct Row {
    case: &'static str,
    /// The entries in the order the request's JSON object writes them.
    submitted: Vec<(&'static str, &'static str)>,
    /// The entries in the order the clause states them, written out by hand.
    stated: Vec<(&'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The six keys share a ten-character prefix and differ in their last
            // character, so their hashes are one apart; folded against that prefix's
            // own high half they land in buckets 6, 5, 4, 3, 2, 1 of the sixteen
            // buckets a six-entry table has — so the LAST key written is stated
            // first, which is the whole of the order.
            case: "six attributes under a long shared key prefix, written ascending",
            submitted: vec![
                ("probe_key_0", "probe_value_0"),
                ("probe_key_1", "probe_value_1"),
                ("probe_key_2", "probe_value_2"),
                ("probe_key_3", "probe_value_3"),
                ("probe_key_4", "probe_value_4"),
                ("probe_key_5", "probe_value_5"),
            ],
            stated: vec![
                ("probe_key_5", "probe_value_5"),
                ("probe_key_4", "probe_value_4"),
                ("probe_key_3", "probe_value_3"),
                ("probe_key_2", "probe_value_2"),
                ("probe_key_1", "probe_value_1"),
                ("probe_key_0", "probe_value_0"),
            ],
        },
        Row {
            // A single-character key hashes to its own code unit, so `u`..`z` sit in
            // buckets 5..10 and are stated in THAT order however the request wrote
            // them: this row writes them descending and is stated ascending.
            case: "six single-character keys, written descending",
            submitted: vec![
                ("z", "zone"),
                ("y", "yield"),
                ("x", "cross"),
                ("w", "west"),
                ("v", "volume"),
                ("u", "unit"),
            ],
            stated: vec![
                ("u", "unit"),
                ("v", "volume"),
                ("w", "west"),
                ("x", "cross"),
                ("y", "yield"),
                ("z", "zone"),
            ],
        },
        Row {
            // Thirteen entries pass three quarters of sixteen, so the table has
            // doubled to thirty-two buckets: `a0`..`a9` sit in buckets 15..24 while
            // `aA`, `aB`, `aC` wrap round to 0, 1, 2 — so the letter-suffixed keys
            // are stated FIRST although they sort last, and the ten digit-suffixed
            // ones follow in the order they were written. A sixteen-bucket table
            // would fold these same keys differently, so this row is the one that
            // shows the width is decided by the entry count.
            case: "thirteen attributes, past the width a table starts at",
            submitted: vec![
                ("a0", "v0"),
                ("a1", "v1"),
                ("a2", "v2"),
                ("a3", "v3"),
                ("a4", "v4"),
                ("a5", "v5"),
                ("a6", "v6"),
                ("a7", "v7"),
                ("a8", "v8"),
                ("a9", "v9"),
                ("aA", "vA"),
                ("aB", "vB"),
                ("aC", "vC"),
            ],
            stated: vec![
                ("aA", "vA"),
                ("aB", "vB"),
                ("aC", "vC"),
                ("a0", "v0"),
                ("a1", "v1"),
                ("a2", "v2"),
                ("a3", "v3"),
                ("a4", "v4"),
                ("a5", "v5"),
                ("a6", "v6"),
                ("a7", "v7"),
                ("a8", "v8"),
                ("a9", "v9"),
            ],
        },
    ]
}

#[tokio::test]
async fn a_refused_map_is_quoted_in_the_order_its_table_is_walked() {
    let xray = Xray::new();

    for row in rows() {
        let refused = xray
            .call_raw("/CreateSamplingRule", &create_with(&row.submitted))
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {:?}: expected 400 ValidationException, got {refused:?}",
            row.case
        );
        let expected = too_long_clause(&quoted(&row.stated));
        assert_eq!(
            said(&refused),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            said(&refused)
        );
    }

    // The refusals created nothing: the clause is the whole of what a client sees
    // differ, so the store must still hold no rule under the probed name.
    let listed = xray.call("/GetSamplingRules", &json!({})).await;
    assert_eq!(
        listed.status, 200,
        "the rules must be readable, got {listed:?}"
    );
    let named: Vec<String> = listed
        .get("SamplingRuleRecords")
        .as_array()
        .map(|records| {
            records
                .iter()
                .filter_map(|record| {
                    record
                        .get("SamplingRule")?
                        .get("RuleName")?
                        .as_str()
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !named.iter().any(|name| name == PROBE_RULE),
        "case \"nothing is created for a refused map\": expected no rule named \
         {PROBE_RULE:?}, got {named:?}"
    );
}
