// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Logs Insights QL text `StartQuery` cannot PARSE, and what it answers
//! for it.
//!
//! RULE: a query string is read as text before it is read as commands, so one whose text does not
//! parse is not a query at all: a delimiter it opens and never closes (a bracket, a quoted string,
//! the regular-expression literal a match operator compares against), a closing bracket nothing
//! opened, a keyword or a separator the grammar admits nothing for where it stands (an `as` clause
//! between a call's arguments, a clause keyword or a list separator with nothing after it), and an
//! operand no form of the grammar writes (a period where no span of time is taken, a computed
//! value where a field is required). `StartQuery` compiles the query string before it starts
//! anything, so such a string is refused synchronously with HTTP 400 `MalformedQueryException`,
//! the message states the compiler's own diagnostic, NO `queryId` is minted and `DescribeQueries`
//! lists no query for it.
//!
//! The counterpart table pins the other half of the rule: the same strings with their delimiters
//! paired, their clauses written out and their operands of the form the grammar writes compile, so
//! the rule refuses what it must and nothing more.
//!
//! Every place a diagnostic states is a place in the query the service COMPILED — the `SOURCE`
//! command the request's log-group and range parameters stand for and then the submitted text — so
//! each row reads its expected place off that query rather than restating it.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response a
//! handler does not compute cannot pass. The sibling suites: the refusals for a command left
//! without its operand are in [`crate::dangling_query_commands`], the rule-shaped compile refusals
//! in [`crate::query_compile_rule_refusals`], and the accepted strings in
//! [`crate::query_language_admission`].

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const DESCRIBE: &str = "DescribeQueries";

/// The status, and the error code, a query string that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED: &str = "MalformedQueryException";

/// What a diagnostic names as the symbol it stopped on when the query string ran out.
const END_OF_INPUT: &str = "<EOF>";

/// A log group and the window a query of it is started with, in the epoch SECONDS
/// `StartQuery`'s range is specified in ("epoch time, the number of seconds since January 1,
/// 1970").
async fn group_with_window(logs: &Logs, group: &str) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    (now_secs - 60 * 60, now_secs)
}

/// Start `query_string` over `group`, answering the status and the body.
async fn start(logs: &Logs, group: &str, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        START,
        &json!({
            "logGroupName": group,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// The SENTENCE of the refusal's message — the envelope this service closes every refusal with
/// stripped off — having asserted the refusal's status, its code, that no `queryId` was minted and
/// that the modelled `QueryCompileError` says what is wrong and where.
async fn refused(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> String {
    let (status, body) = start(logs, group, window, query_string).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case}: expected {query_string:?} to be refused, got {status} with {body}"
    );
    let code = crate::harness::error_code(&body);
    assert_eq!(
        code, MALFORMED,
        "case {case}: expected {MALFORMED}, got {code} with {body}"
    );
    assert!(
        body.get("queryId").is_none(),
        "case {case}: a refused query mints no queryId, got {body}"
    );
    // "Details about this error are displayed in a QueryCompileError object": the detail says what
    // is wrong and locates the text at fault inside the query the service compiled.
    let detail = &body["queryCompileError"];
    assert!(
        detail["message"].as_str().is_some_and(|said| !said.is_empty()),
        "case {case}: the compile error says what is wrong, got {body}"
    );
    let compiled = crate::harness::compiled_query(&[group], window.0, window.1, query_string)
        .chars()
        .count();
    let span = (
        detail["location"]["startCharOffset"].as_i64(),
        detail["location"]["endCharOffset"].as_i64(),
    );
    match span {
        (Some(first), Some(last)) => {
            assert!(
                first <= last && last <= i64::try_from(compiled).unwrap_or(i64::MAX),
                "case {case}: the located range lies inside the compiled query, got {body}"
            );
        }
        _ => panic!("case {case}: the compile error locates the text at fault, got {body}"),
    }
    let message = body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a refusal carries a message, got {body}"))
        .to_string();
    crate::harness::without_sdk_envelope(case, &message, REFUSAL_STATUS, MALFORMED)
}

/// The place a diagnostic states for the character at `offset` of the compiled query: the line,
/// counted from one, and the character position within that line, counted from zero.
fn place(group: &str, window: (i64, i64), query_string: &str, offset: usize) -> (usize, usize) {
    let compiled = crate::harness::compiled_query(&[group], window.0, window.1, query_string);
    crate::harness::compiled_place(&compiled, offset)
}

/// Where `text` stands in the query the service COMPILED for `query_string`.
fn compiled_at(group: &str, window: (i64, i64), query_string: &str, text: &str) -> usize {
    let at = query_string
        .find(text)
        .unwrap_or_else(|| panic!("the row's query {query_string:?} carries {text:?}"));
    crate::harness::compiled_offset(&[group], window.0, window.1, query_string)
        + query_string[..at].chars().count()
}

/// Text the parser cannot read is refused, and the diagnostic names the symbol it stopped on and
/// where that symbol sits.
///
/// The rows span what the rule generalises over: WHICH delimiter or keyword the text goes wrong at
/// (a call's brackets, a list's brackets, a quoted string, a pattern literal, the alias keyword, a
/// separator), how far into the pipeline the stage stands, whether the parse runs out of input or
/// meets a symbol the grammar admits nothing for, and which function the call names.
#[tokio::test]
async fn text_the_parser_cannot_read_is_refused_at_the_symbol_it_stopped_on() {
    let logs = Logs::new();
    const GROUP: &str = "/unparseable/symbols";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string, the text the diagnostic names as the symbol it stopped on) — the
    // place is read off each row's own query, so a message built from a fixed string cannot pass.
    // A row whose symbol is the END OF INPUT names it as the marker a parser states there.
    let cases: Vec<(&str, &str, &str)> = vec![
        (
            // The `as` clause names what the command's item computed, so inside a call's brackets
            // — where a call the query never closed runs into it — the parse stops on it.
            "an unclosed call running into an alias clause",
            "fields r, coalesce(primary, backup as pick",
            "as",
        ),
        (
            "the same fault in a one-argument call",
            "fields k, isempty(note as blank",
            "as",
        ),
        (
            "the same fault in a later stage of the pipeline",
            "fields @message | fields fromMillis(epoch as stamp",
            "as",
        ),
        (
            "an alias inside a call the query did close",
            "fields coalesce(a as x, b) as pick",
            "as",
        ),
        (
            "a closing bracket nothing opened",
            "fields ms) as n",
            ")",
        ),
        (
            "a call whose argument list opens an argument the query never wrote",
            "filter ispresent(a,)",
            ")",
        ),
        (
            // Nothing follows the unclosed bracket, so the parse ran out of input.
            "a call the query never closed at the end of the string",
            "fields k, isempty(note",
            END_OF_INPUT,
        ),
        (
            "a nested call the query never closed",
            "fields abs(floor(ms) as rounded",
            "as",
        ),
        (
            "a list the query never closed",
            "fields @message | filterIndex level in [1, 2",
            END_OF_INPUT,
        ),
        (
            "a grouping clause left open",
            "stats count(*) by",
            END_OF_INPUT,
        ),
        (
            "an aggregation list closing on its separator",
            "stats count(*) as n,",
            END_OF_INPUT,
        ),
    ];

    for (case, query_string, symbol) in &cases {
        let said = refused(&logs, case, GROUP, window, query_string).await;
        let (line, position) = if *symbol == END_OF_INPUT {
            let compiled = crate::harness::compiled_query(&[GROUP], window.0, window.1, query_string);
            place(GROUP, window, query_string, compiled.chars().count())
        } else {
            place(
                GROUP,
                window,
                query_string,
                compiled_at(GROUP, window, query_string, symbol),
            )
        };
        assert_eq!(
            said,
            format!("unexpected symbol found {symbol} at line {line} and position {position}"),
            "case {case}: expected the diagnostic to name {symbol:?} where it stands, got {said:?}"
        );
    }

    // Nothing of a refused query is left behind for a reader to find.
    let page = logs.ok(DESCRIBE, &json!({"logGroupName": GROUP})).await;
    let reported: Vec<String> = page["queries"]
        .as_array()
        .unwrap_or_else(|| panic!("DescribeQueries reports a queries list, got {page}"))
        .iter()
        .map(|query| query["queryString"].as_str().unwrap_or_default().to_string())
        .collect();
    for (case, query_string, _) in &cases {
        assert!(
            !reported.iter().any(|said| said.contains(query_string)),
            "case {case}: a refused query is not reported, got {reported:?}"
        );
    }
}

/// A LITERAL the query never closed is text the lexer could not read as a token at all, so the
/// diagnostic is the lexer's: it names that text and where it opens.
///
/// The rows span which literal is left open (each quoting character, and the pattern literal of
/// each match operator the language writes) and where in the pipeline it stands.
#[tokio::test]
async fn a_literal_the_query_never_closed_is_refused_as_text_no_token_could_be_read_from() {
    let logs = Logs::new();
    const GROUP: &str = "/unparseable/literals";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string, the text the literal opens with) — the text the diagnostic quotes
    // runs from that opening delimiter to the end of the input, which is how far the lexer read
    // looking for the delimiter that closes it.
    let cases: Vec<(&str, &str, &str)> = vec![
        (
            "a single-quoted string a call never closed",
            "fields pos, concat(svc, '.v2) as tagged | sort pos asc",
            "'",
        ),
        (
            "a double-quoted glob a parse command never closed",
            "fields @message | parse @message \"svc=* lat=*",
            "\"",
        ),
        (
            "a pattern the match operator's word form never closed",
            "fields msg | filter msg like /disk",
            "/",
        ),
        (
            "a pattern the match operator's sigil form never closed",
            "fields @message | filter @message =~ /ERROR",
            "/",
        ),
    ];

    for (case, query_string, opening) in cases {
        let said = refused(&logs, case, GROUP, window, query_string).await;
        let at = compiled_at(GROUP, window, query_string, opening);
        let compiled = crate::harness::compiled_query(&[GROUP], window.0, window.1, query_string);
        let text: String = compiled.chars().skip(at).collect();
        let (line, position) = place(GROUP, window, query_string, at);
        assert_eq!(
            said,
            format!("token recognition error at: '{text}' at line {line} and position {position}"),
            "case {case}: expected the lexer's diagnostic for {text:?}, got {said:?}"
        );
    }
}

/// An operand no form of the grammar writes is refused as the compiler reads it: a PERIOD where no
/// span of time is taken is the number and the unit written against it, which is one operand too
/// many for a call written over one, and a COMPUTED VALUE where a field is required is a query the
/// compiler cannot build at all.
#[tokio::test]
async fn an_operand_no_form_of_the_grammar_writes_is_refused() {
    let logs = Logs::new();
    const GROUP: &str = "/unparseable/operands";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string) — a period handed to each kind of call that takes none.
    let periods: Vec<(&str, &str)> = vec![
        ("a period where a timestamp is converted", "fields toMillis(5m) as t"),
        ("a period in a one-argument string call", "fields strlen(1h) as n"),
        (
            "a period in a later stage of the pipeline",
            "fields @message | fields fromMillis(30s) as t",
        ),
    ];
    for (case, query_string) in periods {
        let said = refused(&logs, case, GROUP, window, query_string).await;
        // The clause the compiler counted the operands in is the whole command, and the pair the
        // sentence states is its FIRST and LAST character.
        let command = query_string
            .rsplit('|')
            .next()
            .unwrap_or(query_string)
            .trim();
        let first = compiled_at(GROUP, window, query_string, command);
        let last = first + command.chars().count() - 1;
        assert_eq!(
            said,
            format!("Too Many Arguments ([{first},{last}])"),
            "case {case}: expected the count of the operands the compiler read, got {said:?}"
        );
    }

    // (case, the query string) — a value computed per record where the call is written over a
    // field: an arithmetic expression, a comparison, and a call to another function.
    let computed: Vec<(&str, &str)> = vec![
        ("an arithmetic expression", "filter ispresent(a * 2)"),
        ("a comparison", "filter ispresent(a > 2)"),
        ("a call to another function", "filter ispresent(abs(a))"),
        (
            "the same fault in a projection",
            "fields @message | fields unmask(concat(a, b)) as raw",
        ),
    ];
    for (case, query_string) in computed {
        let said = refused(&logs, case, GROUP, window, query_string).await;
        assert_eq!(
            said, "Query cannot be compiled",
            "case {case}: expected the sentence a compile failure the service does not diagnose \
             carries, got {said:?}"
        );
    }
}

/// What the rule does NOT refuse: the same strings with every delimiter paired, every clause
/// written out and every operand of the form the grammar writes.
///
/// The rows are the counterparts of the refused ones, plus the places the grammar DOES write the
/// operands above — a period where a span of time is taken, and a computed value where the call is
/// written over a value.
#[tokio::test]
async fn text_the_parser_can_read_still_compiles() {
    let logs = Logs::new();
    const GROUP: &str = "/unparseable/accepted";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string)
    let cases: Vec<(&str, &str)> = vec![
        ("a call the query closed", "fields r, coalesce(primary, backup) as pick"),
        ("a one-argument call", "fields k, isempty(note) as blank"),
        ("nested calls", "fields abs(floor(ms)) as rounded"),
        (
            "a quoted string carrying a bracket the text never opens",
            "fields pos, concat(svc, '.v2)') as tagged | sort pos asc",
        ),
        (
            "a glob the parse command closed",
            "fields @message | parse @message \"svc=* lat=*\" as svc, lat",
        ),
        ("a pattern the filter closed", "fields msg | filter msg like /disk/"),
        (
            "a pattern carrying the stage separator and quotes",
            r#"fields @message | filter @message like /"(WARN|ERROR)"/"#,
        ),
        ("a list the query closed", "fields @message | filterIndex level in [1, 2]"),
        ("a grouping clause with its key", "stats count(*) by level"),
        ("an aggregation list with every item written", "stats count(*) as n, sum(ms) as total"),
        ("a division, which opens no pattern", "fields (ms / 1000) as seconds"),
        ("a period where a bucketing takes one", "stats count(*) as n by bin(5m)"),
        ("a period where a truncation takes one", "fields datefloor(@timestamp, 1h) as floored"),
        ("a field where a field is required", "filter ispresent(a)"),
        (
            "a computed value where the call is written over a value",
            "fields strlen(concat(a, b)) as n",
        ),
        (
            "a presence test read by an expression of its own",
            "fields @message | fields ispresent(a) * 10 as weighted",
        ),
    ];

    for (case, query_string) in cases {
        let (status, body) = start(&logs, GROUP, window, query_string).await;
        assert_eq!(
            status, 200,
            "case {case}: expected {query_string:?} to compile, got {status} with {body}"
        );
        assert!(
            body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case}: an accepted query is minted an id, got {body}"
        );
    }
}
