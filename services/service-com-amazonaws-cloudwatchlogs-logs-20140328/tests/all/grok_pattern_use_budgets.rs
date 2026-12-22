// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW MANY patterns one grok match pattern may use.
//!
//! RULES:
//!
//! * The costliest patterns share ONE budget: a match pattern may name at most five patterns
//!   drawn from the pooled set between them, however they are spread over it, and one past that
//!   total is refused with the sentence naming the budget and the set.
//! * A pattern that carries a limit of its OWN is held to that limit first, counted per pattern
//!   name: the multi-line run of arbitrary text may be used once, and the other
//!   high-cardinality patterns five times each — so a match pattern over both its own limit and
//!   the pooled budget is refused for its own.
//! * A pattern outside both is bounded only by the total one match pattern may name at all.
//! * The limits are rules about the CONFIGURATION, so both operations that take a transformer
//!   judge a request by them, and a refused put leaves the transformer the group already
//!   carried exactly as it was.
//!
//! The pattern names and the budgets are the published limits of the `grok` processor, as the
//! refusals of a match pattern over each state them — `Grok$match`: "The grok pattern to match
//! against the log event. For a list of supported grok patterns, see Supported grok patterns"
//! (`smithy_query(query="doc",shape="com.amazonaws.cloudwatchlogs#Grok",member="match")`).
//!
//! The tables span what the rules generalise over: how the pooled uses are spread over the set
//! (one member, two, three, one of each), both sides of each budget, which pattern carries which
//! limit, a pattern outside every one of them, and both operations that judge a match pattern.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed from the shared store cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operations under test.
const PUT_TRANSFORMER: &str = "PutTransformer";
const GET_TRANSFORMER: &str = "GetTransformer";
const TEST_TRANSFORMER: &str = "TestTransformer";

/// The code a parameter specified incorrectly is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// How many patterns of the pooled set one match pattern may name between them.
const POOLED_BUDGET: usize = 5;

/// The sentence a match pattern past that budget is refused with: written out here, not read
/// from the crate, so a change of its wording fails this suite.
const POOLED_REFUSAL: &str = "Field 'match' cannot exceed 5 patterns from the set \
     {URI, URIPARAM, URIPATHPARAM, SPACE, DATA, GREEDYDATA, GREEDYDATA_MULTILINE}";

/// The sentence a match pattern using one pattern past that pattern's own limit is refused
/// with, written out here for the same reason.
fn over_limit(name: &str, allowed: usize) -> String {
    format!("Pattern '{name}' is used more than the allowed limit of {allowed} times")
}

/// A `transformerConfig` of one `grok` processor matching `pattern`.
fn grok_config(pattern: &str) -> Value {
    json!([{"grok": {"match": pattern}}])
}

/// The `PutTransformer` body for one group and match pattern.
fn put_body(group: &str, pattern: &str) -> Value {
    json!({"logGroupIdentifier": group, "transformerConfig": grok_config(pattern)})
}

/// The `TestTransformer` body for one match pattern over one event.
fn test_body(pattern: &str, message: &str) -> Value {
    json!({
        "transformerConfig": grok_config(pattern),
        "logEventMessages": [message],
    })
}

/// A match pattern naming `counts`: each entry is a pattern used that many times, every use
/// capturing a field of its own so nothing depends on two captures sharing a name.
fn pattern_of(counts: &[(&str, usize)]) -> String {
    let mut written = Vec::new();
    for (name, uses) in counts {
        for at in 0..*uses {
            written.push(format!("%{{{name}:{}{at}}}", name.to_lowercase()));
        }
    }
    written.join(" ")
}

/// Both operations that judge a match pattern refuse `pattern` with `says`.
async fn assert_both_refuse(logs: &Logs, case: &str, group: &str, pattern: &str, says: &str) {
    for (operation, body) in [
        (PUT_TRANSFORMER, put_body(group, pattern)),
        (TEST_TRANSFORMER, test_body(pattern, "anything at all")),
    ] {
        let (code, said) = logs.refusal(operation, &body).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case} through {operation}: expected {INVALID_PARAMETER}, got {code} ({said})"
        );
        assert_eq!(
            said, says,
            "case {case} through {operation}: expected {says:?}, got {said:?}"
        );
    }
}

/// One row of the pooled-budget table: what it varies, the uses the match pattern makes of each
/// pattern it names, and whether the configuration is accepted.
type PooledRow = (&'static str, Vec<(&'static str, usize)>, bool);

/// RULE: the pooled patterns share one budget of five uses, counted across the set rather than
/// per pattern name.
#[tokio::test]
async fn the_pooled_patterns_share_one_budget() {
    let logs = Logs::new();
    const GROUP: &str = "/grok/pooled-budget";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // (case, the uses the match pattern makes, whether it is accepted). The rows spread the
    // budget over one member of the set, two, three and five, on both sides of the total — and
    // one row spends the whole budget beside a pattern outside the set, which draws on none of
    // it.
    let rows: Vec<PooledRow> = vec![
        ("the whole budget in one member", vec![("DATA", 5)], true),
        (
            "the budget spread over two members",
            vec![("DATA", 4), ("GREEDYDATA", 1)],
            true,
        ),
        (
            "one use past the budget, spread over two members",
            vec![("DATA", 4), ("GREEDYDATA", 2)],
            false,
        ),
        (
            "one use past the budget, spread over three members",
            vec![("URI", 2), ("SPACE", 2), ("URIPATHPARAM", 2)],
            false,
        ),
        (
            "one use of each of five members",
            vec![
                ("URI", 1),
                ("URIPARAM", 1),
                ("URIPATHPARAM", 1),
                ("SPACE", 1),
                ("DATA", 1),
            ],
            true,
        ),
        (
            "one use of each of six members",
            vec![
                ("URI", 1),
                ("URIPARAM", 1),
                ("URIPATHPARAM", 1),
                ("SPACE", 1),
                ("DATA", 1),
                ("GREEDYDATA", 1),
            ],
            false,
        ),
        (
            "the whole budget beside five uses of a pattern outside the set",
            vec![("DATA", POOLED_BUDGET), ("IPORHOST", 5)],
            true,
        ),
    ];

    // The pipeline the group carries while the refusals are made, so what a refused put left
    // behind is readable.
    let stored = pattern_of(&[("WORD", 1)]);
    logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &stored)).await;

    for (case, counts, accepted) in rows {
        let pattern = pattern_of(&counts);
        if accepted {
            logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &pattern)).await;
            let read = logs
                .ok(GET_TRANSFORMER, &json!({"logGroupIdentifier": GROUP}))
                .await;
            assert_eq!(
                read["transformerConfig"],
                grok_config(&pattern),
                "case {case}: the accepted pipeline is the one stored, got {read}"
            );
            // Put the group back to the pipeline the refusals below are measured against.
            logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &stored)).await;
            continue;
        }
        assert_both_refuse(&logs, case, GROUP, &pattern, POOLED_REFUSAL).await;
        let read = logs
            .ok(GET_TRANSFORMER, &json!({"logGroupIdentifier": GROUP}))
            .await;
        assert_eq!(
            read["transformerConfig"],
            grok_config(&stored),
            "case {case}: a refused put leaves the stored transformer, got {read}"
        );
    }
}

/// RULE: a pattern carrying a limit of its own is held to that limit, counted per pattern name
/// — and that limit answers first where the match pattern is over the pooled budget as well.
#[tokio::test]
async fn a_pattern_with_its_own_limit_is_held_to_it() {
    let logs = Logs::new();
    const GROUP: &str = "/grok/own-limits";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // (the pattern, the uses it allows). The multi-line run of arbitrary text, which may be
    // used once; a high-cardinality pattern outside the pooled set, which may be used five
    // times; and a MEMBER of the pooled set, whose own limit of five is what answers a sixth
    // use of it rather than the pooled budget it also spends.
    let rows: [(&str, usize); 3] = [("GREEDYDATA_MULTILINE", 1), ("URIHOST", 5), ("DATA", 5)];

    for (name, allowed) in rows {
        let at_the_limit = pattern_of(&[(name, allowed)]);
        logs.ok(PUT_TRANSFORMER, &put_body(GROUP, &at_the_limit))
            .await;
        let read = logs
            .ok(GET_TRANSFORMER, &json!({"logGroupIdentifier": GROUP}))
            .await;
        assert_eq!(
            read["transformerConfig"],
            grok_config(&at_the_limit),
            "case {name}: as many uses as it allows are stored, got {read}"
        );

        let over = pattern_of(&[(name, allowed + 1)]);
        assert_both_refuse(&logs, name, GROUP, &over, &over_limit(name, allowed)).await;
        let read = logs
            .ok(GET_TRANSFORMER, &json!({"logGroupIdentifier": GROUP}))
            .await;
        assert_eq!(
            read["transformerConfig"],
            grok_config(&at_the_limit),
            "case {name}: a refused put leaves the stored transformer, got {read}"
        );
    }
}

/// RULE: the one use of the multi-line pattern a match pattern may make reads a run of
/// arbitrary text ACROSS the line breaks of the event, which is what that pattern is for.
#[tokio::test]
async fn the_single_use_of_the_multiline_pattern_reads_across_newlines() {
    let logs = Logs::new();
    // (case, the event's message). Rows differ in how many line breaks the text carries and
    // where they fall.
    let rows: [(&str, &str); 3] = [
        ("one line", "a single line"),
        ("two lines", "first line\nsecond line"),
        (
            "a stack trace of several lines",
            "ERROR boom\n\tat one\n\tat two\n",
        ),
    ];
    for (case, message) in rows {
        let answered = logs
            .ok(
                TEST_TRANSFORMER,
                &test_body("%{GREEDYDATA_MULTILINE:body}", message),
            )
            .await;
        let text = answered["transformedLogs"][0]["transformedEventMessage"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a transformed message is text, got {answered}"))
            .to_string();
        let produced: Value = serde_json::from_str(&text).unwrap_or_else(|_| {
            panic!("case {case}: the transformed event is a document, got {text}")
        });
        assert_eq!(
            produced,
            json!({"body": message}),
            "case {case}: the capture keeps every line of the event, got {produced}"
        );
    }
}
