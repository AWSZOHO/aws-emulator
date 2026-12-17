// SPDX-License-Identifier: CC0-1.0

//! The prompt-cache counters a Converse-API usage envelope carries under the SECOND pair of
//! names the live wire reports them with, which this checkout's Smithy model does not
//! declare.
//!
//! # The gap this closes
//!
//! The model a service crate is generated from is a SNAPSHOT of the API, and the live wire
//! has moved past it here. `TokenUsage`
//! (`smithy_query(query="shape",shape="TokenUsage")`) declares `cacheReadInputTokens` and
//! `cacheWriteInputTokens`, and beside those the answered usage carries the same two counts
//! under [`CACHE_READ_COUNT_MEMBER`] and [`CACHE_WRITE_COUNT_MEMBER`] — the spelling the
//! service's own wire has used for them — on every served turn, zero where the turn
//! engaged no prompt cache.
//!
//! Nothing here invents a count: each is READ from the modelled member of the envelope the
//! renderer just wrote, so the two spellings of one count can never disagree, and a turn
//! that engaged no cache reports zero for both because that is what the modelled counters
//! report for it.
//!
//! # Where it is applied
//!
//! A member the model does not declare cannot be a field of a generated shape, so each
//! surface writes it over the bytes its own renderer produced — the unary answer's JSON
//! body (`crate::service`) and the `metadata` frame of the stream
//! (`crate::ops::converse_stream`) — and both read WHAT to write from here, exactly as they
//! do for [`super::server_tool_usage`], so the two surfaces cannot report one turn's usage
//! differently.
//!
//! REMOVE this module when the model is refreshed to a snapshot that declares the members.

/// `cacheReadInputTokenCount` — the tokens of this turn's prompt that were read from the
/// cache, under the name the wire reports them with beside `cacheReadInputTokens`.
pub const CACHE_READ_COUNT_MEMBER: &str = "cacheReadInputTokenCount";

/// `cacheWriteInputTokenCount` — the tokens of this turn's prompt that were written to the
/// cache, under the name the wire reports them with beside `cacheWriteInputTokens`.
pub const CACHE_WRITE_COUNT_MEMBER: &str = "cacheWriteInputTokenCount";

/// The modelled member each of those two restates, in the same order.
const MODELLED_MEMBERS: [(&str, &str); 2] = [
    (CACHE_READ_COUNT_MEMBER, "cacheReadInputTokens"),
    (CACHE_WRITE_COUNT_MEMBER, "cacheWriteInputTokens"),
];

/// Report this turn's cache counters in `usage`, the decoded usage envelope, under the
/// second pair of names the wire carries them with, and answer whether anything was
/// written.
///
/// Each count is the modelled member's own value, and zero where the envelope reports no
/// such count, since a turn that engaged no prompt cache read and wrote no token of one.
/// Nothing is written over a member the envelope already carries, and nothing is written at
/// all to a value that is not an object — a usage envelope the renderer wrote is one, and
/// anything else is left exactly as it is.
pub fn report(usage: &mut serde_json::Value) -> bool {
    let Some(object) = usage.as_object_mut() else {
        return false;
    };
    let mut written = false;
    for (member, modelled) in MODELLED_MEMBERS {
        if object.contains_key(member) {
            continue;
        }
        let counted = object
            .get(modelled)
            .and_then(::serde_json::Value::as_i64)
            .unwrap_or_default();
        object.insert(member.to_string(), ::serde_json::Value::from(counted));
        written = true;
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a served turn's usage reports each prompt-cache counter under both names the
    /// wire carries it with, the second one taking the modelled one's value — zero where
    /// the turn engaged no cache — and an envelope that already reports them, or that is no
    /// envelope at all, is left alone. The rows differ along which cache counts the
    /// envelope carried.
    #[test]
    fn a_usage_envelope_reports_its_cache_counts_under_both_names() {
        // (case, the envelope, whether anything is written, the two counts it then reports)
        for (case, envelope, written, read, write) in [
            (
                "a turn that engaged no cache",
                r#"{"inputTokens":4,"outputTokens":8,"totalTokens":12,
                    "cacheReadInputTokens":0,"cacheWriteInputTokens":0}"#,
                true,
                0,
                0,
            ),
            (
                "a turn that wrote a prefix to the cache",
                r#"{"inputTokens":4,"outputTokens":8,"totalTokens":18,
                    "cacheReadInputTokens":0,"cacheWriteInputTokens":6}"#,
                true,
                0,
                6,
            ),
            (
                "a turn that read a cached prefix",
                r#"{"inputTokens":4,"outputTokens":8,"totalTokens":18,
                    "cacheReadInputTokens":6,"cacheWriteInputTokens":0}"#,
                true,
                6,
                0,
            ),
            (
                "an envelope reporting no cache count at all",
                r#"{"inputTokens":4,"outputTokens":8,"totalTokens":12}"#,
                true,
                0,
                0,
            ),
            (
                "an envelope already reporting them",
                r#"{"cacheReadInputTokens":6,"cacheWriteInputTokens":1,
                    "cacheReadInputTokenCount":6,"cacheWriteInputTokenCount":1}"#,
                false,
                6,
                1,
            ),
        ] {
            let mut usage: ::serde_json::Value =
                ::serde_json::from_str(envelope).expect("a JSON envelope");
            let answered = report(&mut usage);
            assert_eq!(
                answered, written,
                "case {case:?}: expected written={written}, got {answered} for {usage}"
            );
            assert_eq!(
                usage[CACHE_READ_COUNT_MEMBER].as_i64(),
                Some(read),
                "case {case:?}: expected {CACHE_READ_COUNT_MEMBER} to report {read}, got {usage}"
            );
            assert_eq!(
                usage[CACHE_WRITE_COUNT_MEMBER].as_i64(),
                Some(write),
                "case {case:?}: expected {CACHE_WRITE_COUNT_MEMBER} to report {write}, got \
                 {usage}"
            );
        }
    }

    /// A value that is no usage envelope at all is left exactly as it is.
    #[test]
    fn a_value_that_is_no_envelope_is_left_alone() {
        for (case, value) in [("a string", r#""none""#), ("a number", "7"), ("null", "null")] {
            let mut usage: ::serde_json::Value =
                ::serde_json::from_str(value).expect("a JSON value");
            let before = usage.clone();
            assert!(
                !report(&mut usage),
                "case {case:?}: nothing may be written to {usage}"
            );
            assert_eq!(usage, before, "case {case:?}: expected {before} unchanged");
        }
    }
}
