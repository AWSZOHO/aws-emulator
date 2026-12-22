// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the three CloudWatch Logs Insights functions a query computes with
//! beside the ones the published function list writes: `jsonStringify`, `regexReplace` and
//! `variance`.
//!
//! The rules under test, each judged through `StartQuery` and the rows `GetQueryResults`
//! reports:
//!
//! * `jsonStringify(<field>)` writes the STRUCTURE the field holds back as the JSON text it is
//!   — the reading `jsonParse` does, undone — and answers NO TEXT for a field holding no
//!   structure: a JSON scalar, text that is no JSON, and a field the record does not carry;
//! * `regexReplace(<subject>, <pattern>, <replacement>)` replaces every match of the pattern
//!   read as a REGULAR EXPRESSION, the groups it captured substituted into the replacement
//!   where it names them (`$1`, `${name}`) — the one difference between it and the literal
//!   `replace` beside it, which looks for its second operand as the text it is;
//! * `variance(<field>)` is the spread of the group's numbers around their own mean, as the
//!   mean of their squared distances from it, and `stddev` is the square root of that same
//!   spread — the spread of the values the group HOLDS rather than one estimated from a sample.
//!
//! A query that calls any of the three COMPILES: a call the execution computes is never refused
//! as an unrecognized function name.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! a handler does not compute from the shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one query string each: what a
//! field's text holds (an object, a nested object, a list, a scalar, text that is no JSON,
//! nothing at all), which metacharacter a pattern carries and whether its replacement names a
//! group, and how many numbers a group holds and whether the records carry the field at all.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for
/// a span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Stand up `group` with `stream` holding `messages`, one event per message a second apart, and
/// answer the window a query of it is started with, in the epoch SECONDS `StartQuery` documents.
async fn seeded(logs: &Logs, group: &str, stream: &str, messages: &[String]) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": stream}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let stamped: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * (index as i64 + 1), message.as_str()))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": stream,
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Run `query_string` over `group` in `window`, poll it to `Complete` and answer its rows, each
/// as the field/value pairs it carries.
async fn queried(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            return rows(case, &results);
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Failed" && status != "Cancelled",
            "case {case:?}: the query must complete, got status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rows of a `GetQueryResults` answer, each as the field/value pairs it carries.
fn rows(case: &str, answer: &Value) -> Vec<BTreeMap<String, String>> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .map(|field| {
                    let read = |member: &str| {
                        field[member]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: a result field's {member} is a string, got \
                                     {field}"
                                )
                            })
                            .to_string()
                    };
                    (read("field"), read("value"))
                })
                .collect()
        })
        .collect()
}

/// What the row whose `key` column carries `value` holds under `column` — `None` for a row that
/// carries no value for it, which is how a row states a field its record does not have.
fn under(
    reported: &[BTreeMap<String, String>],
    key: &str,
    value: &str,
    column: &str,
) -> Option<String> {
    reported
        .iter()
        .find(|row| row.get(key).map(String::as_str) == Some(value))
        .and_then(|row| row.get(column).cloned())
}

/// The same for the suites whose rows are tagged by the `tag` field their event carries.
fn tagged(reported: &[BTreeMap<String, String>], tag: &str, column: &str) -> Option<String> {
    under(reported, "tag", tag, column)
}

/// RULE: `jsonStringify` writes the structure its argument holds back as the JSON text it is,
/// and answers no text for an argument holding no structure.
#[tokio::test]
async fn json_stringify_writes_a_structure_back_as_json_and_nothing_else() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-functions/json-stringify";
    const STREAM: &str = "documents";

    // (tag, the text the event carries under `raw`, the JSON text the round trip answers)
    //
    // The rows span what a field's text can hold: an object, an object inside an object, a
    // list, each of the JSON scalars, text that is no JSON at all, and — through the `absent`
    // row, whose event carries no `raw` at all — a field the record does not have. A structure
    // is written back in the form JSON writes it, so the padded row's blanks are gone from the
    // text it answers.
    let cases: Vec<(&str, Option<&str>, &str)> = vec![
        ("object", Some(r#"{"k":"v"}"#), r#"{"k":"v"}"#),
        (
            "nested",
            Some(r#"{"outer":{"inner":[1,2]}}"#),
            r#"{"outer":{"inner":[1,2]}}"#,
        ),
        ("list", Some(r#"["x","y"]"#), r#"["x","y"]"#),
        ("padded", Some("   {\"k\":\"v\"}  "), r#"{"k":"v"}"#),
        ("empty_object", Some("{}"), "{}"),
        ("empty_list", Some("[]"), "[]"),
        // A JSON scalar is no structure: there is no member to address, so the parse answers
        // nothing and the round trip answers no text.
        ("number", Some("42"), ""),
        ("string", Some(r#""text""#), ""),
        ("bool", Some("true"), ""),
        ("null", Some("null"), ""),
        // Text that is no JSON at all, and a field there is nothing under.
        ("not_json", Some("plain words"), ""),
        ("truncated", Some(r#"{"k":"v""#), ""),
        ("absent", None, ""),
    ];

    let messages: Vec<String> = cases
        .iter()
        .map(|(tag, raw, _)| match raw {
            Some(raw) => json!({"tag": tag, "raw": raw}).to_string(),
            None => json!({"tag": tag}).to_string(),
        })
        .collect();
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    let reported = queried(
        &logs,
        "jsonStringify over every kind of text",
        GROUP,
        window,
        "fields tag, jsonParse(raw) as doc | fields tag, jsonStringify(doc) as written",
    )
    .await;
    for (tag, raw, expected) in &cases {
        let written = tagged(&reported, tag, "written");
        assert_eq!(
            written.as_deref(),
            Some(*expected),
            "case {tag:?} over {raw:?}: expected the round trip to write {expected:?}, got \
             {written:?} in {reported:?}"
        );
    }

    // The call reads any expression, not only a field a parse defined: a field holding JSON
    // text is written back as that JSON, and one holding no structure answers no text — so the
    // rule holds wherever the argument comes from.
    let direct = queried(
        &logs,
        "jsonStringify over the event's own field",
        GROUP,
        window,
        "fields tag, jsonStringify(raw) as written",
    )
    .await;
    for (tag, raw, expected) in &cases {
        let written = tagged(&direct, tag, "written");
        assert_eq!(
            written.as_deref(),
            Some(*expected),
            "case {tag:?} over {raw:?}: expected the field's own text to write {expected:?}, got \
             {written:?} in {direct:?}"
        );
    }
}

/// RULE: a field holding a STRUCTURE a stage parsed holds no string, so the string-emptiness
/// tests of the query language answer for it the way they answer for a field there is no text
/// under — while the event's own text field, which IS a string, answers for the text it holds.
#[tokio::test]
async fn the_string_tests_find_no_string_under_a_parsed_structure() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-functions/structure-is-no-string";
    const STREAM: &str = "documents";

    // (tag, the text under `raw`, whether the text holds a structure)
    //
    // The rows span the structures — an object, a list, each of them empty, and an object
    // written with blanks around it — beside the scalars and the text that is no JSON, which
    // hold no structure and so define no field at all.
    let cases: Vec<(&str, &str, bool)> = vec![
        ("obj", r#"{"k":"v"}"#, true),
        ("arr", r#"[1,2]"#, true),
        ("empty_obj", "{}", true),
        ("empty_arr", "[]", true),
        ("padded", "  {\"k\":\"v\"} ", true),
        ("num", "42", false),
        ("str", r#""text""#, false),
        ("bool", "true", false),
        ("nil", "null", false),
        ("words", "not json", false),
    ];
    let messages: Vec<String> = cases
        .iter()
        .map(|(tag, raw, _)| json!({"tag": tag, "raw": raw}).to_string())
        .collect();
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    let reported = queried(
        &logs,
        "the string tests over a parsed structure",
        GROUP,
        window,
        "fields tag, jsonParse(raw) as doc | fields tag, isempty(doc) as blank, \
         isblank(doc) as space, isempty(raw) as raw_blank, strlen(raw) as raw_length",
    )
    .await;
    for (tag, raw, _) in &cases {
        let read = |column: &str| tagged(&reported, tag, column);
        assert_eq!(
            (read("blank").as_deref(), read("space").as_deref()),
            (Some("1"), Some("1")),
            "case {tag:?} over {raw:?}: the string tests find no string under the parsed \
             structure, got {reported:?}"
        );
        // The event's OWN field is a string, so the same tests answer for the text it holds —
        // which is what makes the answer above about the structure rather than about the field
        // name.
        assert_eq!(
            (
                read("raw_blank").as_deref(),
                read("raw_length").as_deref()
            ),
            (Some("0"), Some(raw.chars().count().to_string().as_str())),
            "case {tag:?} over {raw:?}: the event's own text is the string it is, got \
             {reported:?}"
        );
    }
}

/// RULE: `jsonParse` reads the JSON its text holds beyond what strict JSON writes — a
/// single-quoted string and a trailing comma are the same document — and text that writes no
/// JSON at all parses to nothing.
#[tokio::test]
async fn json_parse_reads_relaxed_json_and_refuses_text_that_is_no_json() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-functions/json-parse-relaxed";
    const STREAM: &str = "documents";

    // (tag, the text under `raw`, the value `doc.k` carries — `None` where the text holds no
    // structure at all)
    let cases: Vec<(&str, &str, Option<&str>)> = vec![
        ("strict", r#"{"k":"v"}"#, Some("v")),
        ("single_quoted", "{'k':'v'}", Some("v")),
        ("trailing_comma", r#"{"k":"v",}"#, Some("v")),
        ("unquoted_key", r#"{k:"v"}"#, None),
        ("unterminated", r#"{"k":"v""#, None),
        ("words", "not json at all", None),
        ("scalar", "42", None),
    ];

    let messages: Vec<String> = cases
        .iter()
        .map(|(tag, raw, _)| json!({"tag": tag, "raw": raw}).to_string())
        .collect();
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    let reported = queried(
        &logs,
        "jsonParse over relaxed and malformed text",
        GROUP,
        window,
        "fields tag, jsonParse(raw) as doc | fields tag, doc.k as k",
    )
    .await;
    for (tag, raw, expected) in &cases {
        let read = tagged(&reported, tag, "k");
        assert_eq!(
            read.as_deref(),
            *expected,
            "case {tag:?} over {raw:?}: expected the member to read {expected:?}, got {read:?} \
             in {reported:?}"
        );
    }
}

/// RULE: `regexReplace` replaces every match of its pattern READ AS A REGULAR EXPRESSION, the
/// groups it captured substituted where the replacement names them — the one difference between
/// it and the literal `replace` beside it.
#[tokio::test]
async fn regex_replace_matches_a_pattern_where_replace_matches_text() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-functions/regex-replace";
    const STREAM: &str = "subjects";

    // One event per subject, each tagged so a row can be found by what it carries.
    //
    // (tag, the text under `s`)
    let subjects: Vec<(&str, &str)> = vec![
        ("letters", "a.b.c"),
        ("digits", "x12y345z"),
        ("pair", "ada lovelace"),
        ("plain", "no metacharacters here"),
    ];
    let messages: Vec<String> = subjects
        .iter()
        .map(|(tag, subject)| json!({"tag": tag, "s": subject}).to_string())
        .collect();
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    // (case, the tag whose subject it is computed over, the expression, the value it answers)
    //
    // The rows span which metacharacter the pattern carries (`.`, a quantifier, a class, an
    // alternation, an anchor), whether the replacement names a group (`$1`, `${name}`, `$0`),
    // whether the pattern matches at all, and a pattern that is no regular expression — beside
    // the LITERAL `replace` over the same operands, which is what makes the difference the rule
    // states visible.
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a dot matches any character",
            "letters",
            "regexReplace(s, '.', '!')",
            "!!!!!",
        ),
        (
            "the same dot is literal text to replace",
            "letters",
            "replace(s, '.', '!')",
            "a!b!c",
        ),
        (
            "a quantified class matches every run of digits",
            "digits",
            "regexReplace(s, '[0-9]+', '#')",
            "x#y#z",
        ),
        (
            "the class is literal text to replace",
            "digits",
            "replace(s, '[0-9]+', '#')",
            "x12y345z",
        ),
        (
            "a group reference substitutes what the group captured",
            "pair",
            "regexReplace(s, '([a-z]+) ([a-z]+)', '$2, $1')",
            "lovelace, ada",
        ),
        (
            "a whole-match reference substitutes the match itself",
            "digits",
            "regexReplace(s, '[0-9]+', '<$0>')",
            "x<12>y<345>z",
        ),
        (
            "a named group is substituted by its name",
            "pair",
            "regexReplace(s, '(?P<first>[a-z]+) ', '${first}-')",
            "ada-lovelace",
        ),
        (
            "a dollar group reference is literal text to replace",
            "pair",
            "replace(s, 'ada', '$1')",
            "$1 lovelace",
        ),
        (
            "an alternation matches either side",
            "letters",
            "regexReplace(s, 'a|c', 'z')",
            "z.b.z",
        ),
        (
            "an anchor matches at one end only",
            "letters",
            "regexReplace(s, '^a', 'z')",
            "z.b.c",
        ),
        (
            "a pattern that matches nothing leaves the subject alone",
            "plain",
            "regexReplace(s, '[0-9]+', '#')",
            "no metacharacters here",
        ),
        (
            "an empty replacement removes every match",
            "digits",
            "regexReplace(s, '[0-9]', '')",
            "xyz",
        ),
        (
            "the pattern may be read out of the record",
            "digits",
            "regexReplace(s, tag, '!')",
            "x12y345z",
        ),
    ];
    for (case, tag, expression, expected) in &cases {
        let reported = queried(
            &logs,
            case,
            GROUP,
            window,
            &format!("fields tag, {expression} as computed"),
        )
        .await;
        let computed = tagged(&reported, tag, "computed");
        assert_eq!(
            computed.as_deref(),
            Some(*expected),
            "case {case:?}: expected {expected:?}, got {computed:?} in {reported:?}"
        );
    }

    // A pattern that is no regular expression matches nothing, so the call computes no value
    // and the row carries none under the column it would have defined.
    let refused = queried(
        &logs,
        "a pattern that is no regular expression",
        GROUP,
        window,
        "fields tag, regexReplace(s, '(unclosed', 'x') as computed",
    )
    .await;
    assert_eq!(
        tagged(&refused, "letters", "computed"),
        None,
        "case \"a pattern that is no regular expression\": the call computes nothing, got \
         {refused:?}"
    );

    // ONE command writing many such calls over the same subject — the literal `replace` and the
    // pattern `regexReplace` side by side, over the metacharacters, the `$`-group references and
    // the quoted operands a caller writes — runs to completion and computes every column it
    // names, so a query is not refused or abandoned for the company a call keeps.
    let together = queried(
        &logs,
        "the literal and the pattern replacement side by side",
        GROUP,
        window,
        "fields tag, s, replace(s, '.', '!') as dot, replace(s, '*', '+') as star, \
         replace(s, '$', 'D') as dollar, replace(s, '$1', 'one') as group_ref, \
         replace(s, '(', '[') as paren, replace(s, 'a', '<$0>') as whole_ref, \
         replace(s, '\\'', 'q') as quote_sq, regexReplace(s, '.', '!') as rdot, \
         regexReplace(s, '*', '+') as rstar, regexReplace(s, '$1', 'one') as rgroup, \
         regexReplace(s, '(', '[') as rparen, regexReplace(s, 'a', '<$0>') as rwhole",
    )
    .await;
    // (the column, what it answers for the `letters` subject `a.b.c` — `None` where the pattern
    // is no regular expression, which matches nothing)
    let columns: Vec<(&str, Option<&str>)> = vec![
        ("dot", Some("a!b!c")),
        ("star", Some("a.b.c")),
        ("dollar", Some("a.b.c")),
        ("group_ref", Some("a.b.c")),
        ("paren", Some("a.b.c")),
        ("whole_ref", Some("<$0>.b.c")),
        ("quote_sq", Some("a.b.c")),
        ("rdot", Some("!!!!!")),
        ("rstar", None),
        ("rgroup", Some("a.b.c")),
        ("rparen", None),
        ("rwhole", Some("<a>.b.c")),
    ];
    for (name, expected) in columns {
        let computed = tagged(&together, "letters", name);
        assert_eq!(
            computed.as_deref(),
            expected,
            "case \"the literal and the pattern replacement side by side\": column {name:?} \
             expected {expected:?}, got {computed:?} in {together:?}"
        );
    }
}

/// RULE: `variance` is the mean of the squared distances of a group's numbers from their mean —
/// the spread of the values the group HOLDS — and `stddev` is the square root of that same
/// spread; a value a record does not carry is in neither, nor in the count of that field.
#[tokio::test]
async fn variance_is_the_population_spread_stddev_is_its_square_root() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-functions/variance";
    const STREAM: &str = "measurements";

    // Three groups, so one query spans how many numbers a group holds and whether its records
    // carry the field at all: `spread` holds four numbers, `flat` holds three equal ones, and
    // `missing` holds two records with the field and one without.
    //
    // (the group, the value under `ms` — `None` for a record that carries none)
    let events: Vec<(&str, Option<i64>)> = vec![
        ("spread", Some(2)),
        ("spread", Some(4)),
        ("spread", Some(4)),
        ("spread", Some(6)),
        ("flat", Some(5)),
        ("flat", Some(5)),
        ("flat", Some(5)),
        ("missing", Some(1)),
        ("missing", Some(3)),
        ("missing", None),
    ];
    let messages: Vec<String> = events
        .iter()
        .map(|(group, ms)| match ms {
            Some(ms) => json!({"svc": group, "ms": ms}).to_string(),
            None => json!({"svc": group}).to_string(),
        })
        .collect();
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    let reported = queried(
        &logs,
        "variance beside stddev and the counts",
        GROUP,
        window,
        "stats variance(ms) as v, stddev(ms) as sd, count(ms) as n, count(*) as held by svc",
    )
    .await;

    // (the group, its variance, its standard deviation, how many records carry `ms`, how many
    // records the group holds)
    //
    // `spread`: the numbers 2, 4, 4 and 6 have mean 4 and squared distances 4, 0, 0 and 4, so
    // the POPULATION variance is 2 and the deviation its square root; a SAMPLE variance over
    // the same numbers would be 8/3, which is what this rule rules out. `flat`: every number is
    // the mean, so the spread is nothing. `missing`: the record carrying no `ms` is in neither
    // the spread nor the count of that field, and is still a record of the group.
    let expected: Vec<(&str, &str, &str, &str, &str)> = vec![
        ("spread", "2", "1.4142135623730951", "4", "4"),
        ("flat", "0", "0", "3", "3"),
        ("missing", "1", "1", "2", "3"),
    ];
    for (tag, variance, deviation, counted, held) in expected {
        let read = |column: &str| under(&reported, "svc", tag, column);
        assert_eq!(
            (
                read("v").as_deref(),
                read("sd").as_deref(),
                read("n").as_deref(),
                read("held").as_deref(),
            ),
            (
                Some(variance),
                Some(deviation),
                Some(counted),
                Some(held)
            ),
            "case {tag:?}: expected variance {variance:?}, deviation {deviation:?}, {counted:?} \
             values and {held:?} records, got {reported:?}"
        );
    }

    // A group holding no number at all has no mean to spread around, so neither the variance
    // nor the deviation answers a value for it — and a column nothing computed a value for is
    // no field of the row, the way every other field a record does not carry is reported.
    let over_text = queried(
        &logs,
        "a group whose values are no numbers",
        GROUP,
        window,
        "stats variance(svc) as v, stddev(svc) as sd, count(svc) as n by svc",
    )
    .await;
    assert_eq!(
        (
            under(&over_text, "svc", "flat", "v"),
            under(&over_text, "svc", "flat", "sd"),
            under(&over_text, "svc", "flat", "n"),
        ),
        (None, None, Some("3".to_string())),
        "case \"a group whose values are no numbers\": no spread and the values still counted, \
         got {over_text:?}"
    );
}
