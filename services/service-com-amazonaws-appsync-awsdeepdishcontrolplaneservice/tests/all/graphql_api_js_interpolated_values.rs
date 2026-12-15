// SPDX-License-Identifier: CC0-1.0

//! What a value CONTRIBUTES to a string an APPSYNC_JS resolver composes out of it, driven over
//! the address the API publishes.
//!
//! The rule this suite asserts, one level above the recorded case it came from:
//!
//! > Where the APPSYNC_JS runtime composes a string out of values — the substitutions of a
//! > template literal — a value that is `undefined` contributes the EMPTY string, while every
//! > other value contributes the text the language renders it as, and `typeof` still reports an
//! > absent value as `undefined`.
//!
//! The rows span what the rule generalises over: WHERE the absent value came from (the literal,
//! the `void` operator, a helper that answered no verdict, a member the arguments do not carry,
//! an entry nothing put in the stash, a function that returned nothing), WHICH kind of value is
//! interpolated beside it (a boolean, a number, a string, `null`, a list, an object), WHERE in
//! the template the value sits (its only substitution, the first, the middle, the last) and how
//! many of them there are, and whether the template is one the runtime converts at all (a template
//! a TAG is applied to is handed the value itself, so no conversion happens in it).
//!
//! The harness is the one the runtime suite carries
//! ([`crate::graphql_api_js_runtime_library`]: the emulator the router mounts, `create_api`,
//! `create_unit_resolver`, `computed` and `post_graphql`), reused rather than copied.

use serde_json::json;

use crate::graphql_api_js_runtime_library::{
    computed, create_api, create_unit_resolver, post_graphql,
};
use crate::graphql_api_mapping_template_resolvers::emulator;

/// One row: the field it is answered under, the expression the resolver's response half returns,
/// and the string the field must carry.
struct Row {
    case: &'static str,
    field: &'static str,
    expression: &'static str,
    expected: &'static str,
}

/// The rows, each written as a resolver writes its answer.
fn rows() -> Vec<Row> {
    let row = |case, field, expression, expected| Row {
        case,
        field,
        expression,
        expected,
    };
    vec![
        row(
            "an absent value as a template's only substitution",
            "alone",
            "`${undefined}`",
            "",
        ),
        row(
            "an absent value beside its own type",
            "besideItsType",
            "`${typeof undefined}:${undefined}`",
            "undefined:",
        ),
        row(
            "a helper that answered no verdict at all",
            "noVerdict",
            "`${typeof util.matches('a[c', 'abc')}:${util.matches('a[c', 'abc')}`",
            "undefined:",
        ),
        row(
            "the same helper where the pattern is an expression",
            "verdict",
            "`${typeof util.matches('a.c', 'abc')}:${util.matches('a.c', 'abc')}`",
            "boolean:true",
        ),
        row(
            "a member the arguments do not carry",
            "absentArgument",
            "`[${ctx.args.missing}]`",
            "[]",
        ),
        row(
            "an entry nothing put in the stash",
            "absentStashEntry",
            "`[${ctx.stash.missing}]`",
            "[]",
        ),
        row(
            "the void operator",
            "voided",
            "`[${void 0}]`",
            "[]",
        ),
        row(
            "a function that returned nothing",
            "returnedNothing",
            "`[${((value) => value)(undefined)}]`",
            "[]",
        ),
        row(
            "absent values at the start, the middle and the end",
            "allThreePlaces",
            "`${undefined}a${undefined}b${undefined}`",
            "ab",
        ),
        row(
            "an absent value inside a template inside a template",
            "nested",
            "`${`${undefined}x`}`",
            "x",
        ),
        row("a boolean that is true", "boolTrue", "`${true}`", "true"),
        row("a boolean that is false", "boolFalse", "`${false}`", "false"),
        row("a number", "number", "`${1 + 1}`", "2"),
        row("the number zero", "zero", "`${0}`", "0"),
        row("a string", "text", "`${'written'}`", "written"),
        row("a null", "nulled", "`${null}`", "null"),
        row(
            "a list one entry of which is absent",
            "listed",
            "`${[1, undefined, 2]}`",
            "1,,2",
        ),
        row("an object", "object", "`${ {a: 1} }`", "[object Object]"),
        row(
            "a sequence of expressions, whose value is the last of them",
            "sequence",
            "`${undefined, 'last'}`",
            "last",
        ),
        row(
            "the same sequence ending in an absent value",
            "sequenceEndingAbsent",
            "`[${'first', undefined}]`",
            "[]",
        ),
        row(
            "a template a tag is applied to, which is handed the value itself",
            "tagged",
            "((parts, value) => typeof value)`${undefined}`",
            "undefined",
        ),
    ]
}

/// The schema the cases install: one text field per row.
fn schema() -> String {
    let fields: String = rows()
        .iter()
        .map(|row| format!("  {}: String\n", row.field))
        .collect();
    format!("schema {{ query: Query }}\n\ntype Query {{\n{fields}}}\n")
}

#[tokio::test]
async fn an_absent_value_contributes_nothing_to_a_composed_string() {
    let rows = rows();
    let router = emulator();
    let api = create_api(&router, "interpolated-values", &schema()).await;
    for row in &rows {
        create_unit_resolver(
            &router,
            &api.api_id,
            "Query",
            row.field,
            &computed(row.expression),
        )
        .await;
    }

    // Every row in ONE request, so what an absent value contributes is read beside the values
    // that contribute their own text.
    let case = "every row, in one request";
    let selection: String = rows.iter().map(|row| format!("{} ", row.field)).collect();
    let (status, answered) = post_graphql(
        case,
        &api,
        &json!({"query": format!("query {{ {selection}}}")}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an executed document is answered 200, got {status} and {answered}"
    );
    assert!(
        answered.get("errors").is_none(),
        "case {case:?}: every field composes a string, got {answered}"
    );
    for row in &rows {
        let carried = &answered["data"][row.field];
        assert_eq!(
            carried,
            &json!(row.expected),
            "case {:?}: expected {:?} for {:?}, got {carried}",
            row.case,
            row.expected,
            row.expression
        );
    }
}
