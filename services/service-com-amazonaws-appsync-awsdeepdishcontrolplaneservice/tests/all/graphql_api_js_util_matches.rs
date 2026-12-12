// SPDX-License-Identifier: CC0-1.0

//! `util.matches` as an APPSYNC_JS resolver reaches it, driven over the address the API
//! publishes.
//!
//! The rules these cases assert, each one level above the recorded pairs they came from:
//!
//! > `util.matches(pattern, subject)` answers whether the pattern describes the WHOLE subject
//! > — not whether it matches some part of it — and is case-sensitive unless the pattern itself
//! > states otherwise, a flag it states inline being honoured.
//!
//! > A `pattern` that is not a regular expression at all makes the call answer `undefined`:
//! > there is no verdict, the resolver carries on, the field resolves normally and the response
//! > reports NO error for it.
//!
//! The rows span what the rules generalise over: whether the pattern describes the whole
//! subject or only part of it, WHERE that part sits (the start, the middle, the end), whether
//! the pattern anchors itself, the quantifiers, classes, escapes and alternations it uses, the
//! case it is written in, the flags it states inline, and — for the second rule — WHICH way the
//! pattern fails to compile.
//!
//! The harness is the one the runtime suite carries
//! ([`crate::graphql_api_js_runtime_library`]: the emulator the router mounts, `create_api`,
//! `create_unit_resolver`, `computed` and `post_graphql`), reused rather than copied.

use serde_json::{json, Value};

use crate::graphql_api_js_runtime_library::{
    computed, create_api, create_unit_resolver, post_graphql,
};
use crate::graphql_api_mapping_template_resolvers::emulator;

/// One pair the verdict table asks about: the pattern, the subject, and the verdict AWS
/// answers for them.
struct Pair {
    case: &'static str,
    pattern: &'static str,
    subject: &'static str,
    verdict: bool,
}

/// The pairs, each written as the resolver writes it.
///
/// Source of the rule: the AppSync resolver-utility reference for `util.matches`, which
/// answers whether the pattern matches the supplied data — the whole of it — the way
/// `java.util.regex.Pattern.matches` does.
fn pairs() -> Vec<Pair> {
    let row = |case, pattern, subject, verdict| Pair {
        case,
        pattern,
        subject,
        verdict,
    };
    vec![
        row("a pattern describing the whole subject", "a.c", "abc", true),
        row("a pattern matching one character of it", "b", "abc", false),
        row("a pattern matching the start of it", "ab", "abc", false),
        row("a pattern matching the end of it", "bc", "abc", false),
        row("a class quantified over the whole subject", "[0-9]+", "2048", true),
        row(
            "the same class where the subject carries something else as well",
            "[0-9]+",
            "20x48",
            false,
        ),
        row("an escape class over the whole subject", r"\\d+", "2048", true),
        row("a pattern written in another case", "Ab", "ab", false),
        row(
            "the same pattern stating the case-insensitive flag inline",
            "(?i)Ab",
            "ab",
            true,
        ),
        row(
            "an alternation one branch of which matches only part of the subject",
            "a|ab",
            "ab",
            true,
        ),
        row("a pattern that anchors itself", "^a.c$", "abc", true),
        row(
            "the same anchored pattern where the subject carries a prefix",
            "^a.c$",
            "xabc",
            false,
        ),
        row("an empty pattern over an empty subject", "", "", true),
        row(
            "an empty pattern over a subject that carries text",
            "",
            "abc",
            false,
        ),
    ]
}

/// The field the verdict table is answered under.
const VERDICTS_FIELD: &str = "verdicts";

/// The probe fields: the control, whose pattern IS an expression, and one per way a pattern
/// fails to compile.
fn probes() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        (
            "a pattern that is an expression",
            "wellFormed",
            "a.c",
            "boolean:true",
        ),
        (
            "a class that is never closed",
            "unclosedClass",
            "a[c",
            "undefined:",
        ),
        (
            "a group that is never closed",
            "unclosedGroup",
            "(ab",
            "undefined:",
        ),
        (
            "a quantifier with nothing to quantify",
            "strayQuantifier",
            "*ab",
            "undefined:",
        ),
    ]
}

/// The schema both tests install: the verdict table as one JSON answer, and one text field per
/// probe.
fn schema() -> String {
    let fields: String = probes()
        .iter()
        .map(|(_, field, _, _)| format!("  {field}: String\n"))
        .collect();
    format!(
        "schema {{ query: Query }}\n\
         \n\
         type Query {{\n  \
         {VERDICTS_FIELD}: AWSJSON\n\
         {fields}\
         }}\n"
    )
}

/// The resolver a probe field carries: it renders the TYPE of what the call answered and the
/// value beside it, so a call that answered nothing at all is told apart from one that
/// answered a boolean or a null.
fn probe(pattern: &str) -> String {
    format!(
        "export function request(ctx) {{ return {{payload: null}}; }}\n\
         export function response(ctx) {{\n  \
           const verdict = util.matches('{pattern}', 'abc');\n  \
           return typeof verdict + ':' + (verdict === undefined ? '' : String(verdict));\n\
         }}\n"
    )
}

#[tokio::test]
async fn a_pattern_is_matched_against_the_whole_subject() {
    let rows = pairs();
    let router = emulator();
    let api = create_api(&router, "matches-whole", &schema()).await;
    let verdicts = rows
        .iter()
        .map(|row| format!("util.matches('{}', '{}')", row.pattern, row.subject))
        .collect::<Vec<String>>()
        .join(", ");
    create_unit_resolver(
        &router,
        &api.api_id,
        "Query",
        VERDICTS_FIELD,
        &computed(&format!("[{verdicts}]")),
    )
    .await;

    let case = "every pair, in one request";
    let (status, answered) = post_graphql(
        case,
        &api,
        &json!({"query": format!("query {{ {VERDICTS_FIELD} }}")}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an executed document is answered 200, got {status} and {answered}"
    );
    assert!(
        answered.get("errors").is_none(),
        "case {case:?}: every pair answers a verdict, got {answered}"
    );
    let carried = &answered["data"][VERDICTS_FIELD];
    let reported: Vec<Value> = carried
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    assert_eq!(
        reported.len(),
        rows.len(),
        "case {case:?}: expected one verdict per pair, got {carried}"
    );
    for (row, answered_verdict) in rows.iter().zip(&reported) {
        assert_eq!(
            answered_verdict,
            &json!(row.verdict),
            "case {:?}: expected {} for {:?} over {:?}, got {answered_verdict}",
            row.case,
            row.verdict,
            row.pattern,
            row.subject
        );
    }
}

#[tokio::test]
async fn a_pattern_that_is_no_expression_answers_nothing_and_fails_no_field() {
    let router = emulator();
    let api = create_api(&router, "matches-malformed", &schema()).await;
    for (_, field, pattern, _) in probes() {
        create_unit_resolver(&router, &api.api_id, "Query", field, &probe(pattern)).await;
    }

    // Every probe in ONE request, so what a malformed pattern does to the response is read
    // beside a sibling whose pattern compiled.
    let case = "every probe, in one request";
    let selection: String = probes()
        .iter()
        .map(|(_, field, _, _)| format!("{field} "))
        .collect();
    let (status, answered) = post_graphql(
        case,
        &api,
        &json!({"query": format!("query {{ {selection}}}")}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} and {answered}"
    );
    for (row, field, pattern, expected) in probes() {
        let carried = &answered["data"][field];
        assert_eq!(
            carried,
            &json!(expected),
            "case {row:?}: expected {expected:?} for {pattern:?}, got {carried}"
        );
    }
    // Every field resolved, so the response reports no error at all: a pattern that does not
    // compile is a comparison that was not applicable rather than a failure of the field.
    assert!(
        answered.get("errors").is_none(),
        "case {case:?}: expected no errors member, got {answered}"
    );
}
