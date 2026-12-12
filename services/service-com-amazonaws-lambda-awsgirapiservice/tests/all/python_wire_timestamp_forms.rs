// SPDX-License-Identifier: CC0-1.0

//! What the TIMESTAMP READER a managed `python3.x` runtime preinstalls makes of each form a
//! timestamp is written in, and what the DIFFERENCE between two of them comes to, end to end
//! over the wire: `CreateFunction` then `Invoke`, with handlers that read every row through the
//! runtime's own `dateutil`.
//!
//! RULE: a managed Python runtime reads a timestamp out of the text that states it with the
//! standard library's own reader, asked only about the forms whose separators that text carries
//! — so every form the reader accepts answers the datetime its text states, a text of no such
//! form is refused by the library's own error, and neither a read nor a refusal is charged the
//! forms the text could not have been written in. The difference between two such datetimes is
//! the whole months between them and the remainder beside, stepped in the one direction their
//! ordering states, so adding it back to the later of the two reaches the other exactly — in
//! either order, and one month more always passes it.
//!
//! The rows differ along what the rule generalises over: WHICH form the text is written in
//! (the ISO forms, the HTTP date of RFC 9110 and the two older forms it names, the date-only
//! and the time-only forms), the CASE its month and day names are written in, how its OFFSET
//! is spelled (`Z`, with and without the colon, behind and ahead of UTC) or whether it names a
//! ZONE instead, how many DIGITS a field carries (a two-digit year, fewer than six digits of
//! microseconds), and whether the text is read at all or refused — and, for the difference,
//! which of the two instants is the earlier, whether they fall in one month or across one,
//! whether the day is one the other month does not have, and whether a time of day is stated
//! beside the date.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern. Nothing here
/// calls another service, so the role is never assumed.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The date the rows that state no date of their own are read against, which is what the
/// library fills the fields a text leaves unstated from. Stated by the event rather than taken
/// from the clock, so a row's answer is the same whenever it runs.
const DEFAULT_DATE: &str = "2019-11-20";

/// The handler every row is read through: it reads each text with the runtime's own reader and
/// reports the datetime it came to, or the error that refused it, beside how many of the forms
/// the reader was asked about for that text.
const HANDLER_SOURCE: &str = r#"
import datetime

from dateutil.parser import _parser, parse


def lambda_handler(event, context):
    year, month, day = [int(part) for part in event["default"].split("-")]
    fallback = datetime.datetime(year, month, day)
    read = {}
    for case in event["cases"]:
        # How many of the forms the module holds the reader is asked about for this text:
        # a form whose own separators the text does not carry is never asked.
        asked = {"forms": len(_parser._candidate_forms(case["text"]))}
        try:
            answered = parse(case["text"], default=fallback)
            offset = answered.utcoffset()
            asked["read"] = answered.isoformat()
            asked["offset"] = None if offset is None else offset.total_seconds()
        except BaseException as error:
            asked["refused"] = type(error).__name__
        read[case["case"]] = asked
    read["forms_held"] = len(_parser._FORMATS)
    return read
"#;

/// One row: the case, the text, and the datetime and the offset in seconds it states —
/// `None` for a text that states no offset at all.
type Row = (&'static str, &'static str, &'static str, Option<f64>);

/// One row per FORM a timestamp is written in, and what the text states.
///
/// Source: the forms this runtime's reader accepts — the ISO 8601 forms AWS's protocols carry
/// a timestamp in, the HTTP date of RFC 9110 ("Tue, 02 Jan 2024 03:04:05 GMT") and the two
/// older forms it names (the RFC 850 date and the ASCII `asctime` one), and the date-only and
/// time-only forms a caller writes — each read against [`DEFAULT_DATE`].
fn rows() -> Vec<Row> {
    vec![
        (
            "the ISO form with the universal zone written as Z",
            "2024-01-02T03:04:05Z",
            "2024-01-02T03:04:05+00:00",
            Some(0.0),
        ),
        (
            "the ISO form with microseconds and an offset ahead of UTC",
            "2024-01-02T03:04:05.123456+02:00",
            "2024-01-02T03:04:05.123456+02:00",
            Some(7200.0),
        ),
        (
            "an offset behind UTC",
            "2024-01-02T03:04:05-05:00",
            "2024-01-02T03:04:05-05:00",
            Some(-18000.0),
        ),
        (
            "an offset written without the colon",
            "2024-01-02T03:04:05+0200",
            "2024-01-02T03:04:05+02:00",
            Some(7200.0),
        ),
        (
            "fewer than six digits of microseconds",
            "2024-01-02T03:04:05.12",
            "2024-01-02T03:04:05.120000",
            None,
        ),
        (
            "the ISO form with a space between the date and the time",
            "2024-01-02 03:04:05",
            "2024-01-02T03:04:05",
            None,
        ),
        (
            "the ISO form with no separators at all",
            "20240102T030405Z",
            "2024-01-02T03:04:05+00:00",
            Some(0.0),
        ),
        (
            "a separator-less date whose month is written unpadded",
            "2024110",
            "2024-01-10T00:00:00",
            None,
        ),
        (
            "the HTTP date of RFC 9110",
            "Tue, 02 Jan 2024 03:04:05 GMT",
            "2024-01-02T03:04:05+00:00",
            Some(0.0),
        ),
        (
            "an HTTP date whose names are written in another case",
            "tue, 02 jan 2024 03:04:05 gmt",
            "2024-01-02T03:04:05+00:00",
            Some(0.0),
        ),
        (
            "an HTTP date whose zone is named in parentheses",
            "Tue, 02 Jan 2024 03:04:05 (GMT)",
            "2024-01-02T03:04:05+00:00",
            Some(0.0),
        ),
        (
            "the RFC 850 date, whose year is two digits",
            "Tuesday, 02-Jan-24 03:04:05 GMT",
            "2024-01-02T03:04:05+00:00",
            Some(0.0),
        ),
        (
            "the ASCII asctime form",
            "Tue Jan 02 03:04:05 2024",
            "2024-01-02T03:04:05",
            None,
        ),
        (
            "a zone named by an abbreviation of its own",
            "Tue, 02 Jan 2024 03:04:05 EST",
            "2024-01-02T03:04:05-05:00",
            Some(-18000.0),
        ),
        (
            "a zone name this library holds no offset for",
            "02 Jan 2024 03:04:05 XYZ",
            "2024-01-02T03:04:05",
            None,
        ),
        (
            "the day, the month and the year with a time",
            "02 Jan 2024 03:04:05",
            "2024-01-02T03:04:05",
            None,
        ),
        (
            "a date with no time at all",
            "2024-01-02",
            "2024-01-02T00:00:00",
            None,
        ),
        (
            "a date written with the month first and slashes between",
            "01/02/2024",
            "2024-01-02T00:00:00",
            None,
        ),
        (
            "a date written with the day first and dots between",
            "02.01.2024",
            "2024-01-02T00:00:00",
            None,
        ),
        (
            "a month named in full before the day",
            "January 02, 2024",
            "2024-01-02T00:00:00",
            None,
        ),
        (
            "a month abbreviated before the day",
            "Jan 02 2024",
            "2024-01-02T00:00:00",
            None,
        ),
        (
            "a day before a month named in full",
            "02 January 2024",
            "2024-01-02T00:00:00",
            None,
        ),
        (
            "a time of day with no date, filled from the default",
            "03:04:05",
            "2019-11-20T03:04:05",
            None,
        ),
        (
            "a time to the minute with no date",
            "03:04",
            "2019-11-20T03:04:00",
            None,
        ),
    ]
}

/// One row per text the reader REFUSES, named by the error it raises.
///
/// Source: the refusal the library states for a text that is no timestamp (`ParserError`,
/// "Unknown string format") — a text stating nothing at all, one of no form, one whose fields
/// are outside the calendar, one with a field the form it looks like does not state, and one
/// whose digits are of another script, which states no number of a date.
const REFUSED: &[(&str, &str)] = &[
    ("a text that states nothing at all", ""),
    ("a text that is no timestamp", "not a timestamp at all"),
    ("a month the calendar does not have", "2024-13-02"),
    ("a day the month does not have", "Mon, 32 Jan 2024 03:04:05 GMT"),
    ("a date with more digits than the form states", "20240102030405"),
    ("digits of another script", "²²²²-01-02"),
    ("a timestamp with a word after it", "2024-01-02T03:04:05 and more"),
];

/// The whole rule, driven END TO END as one test: one real `CreateFunction` and one real
/// `Invoke` over the router, which reads every row above through the runtime's own reader.
#[tokio::test]
async fn a_python_runtime_reads_every_form_a_wire_timestamp_is_written_in() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "the forms a wire timestamp is written in";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "runtime-wire-timestamp-forms";
    given_function(&router, case, function, HANDLER_SOURCE).await;

    let rows = rows();
    let cases: Vec<Value> = rows
        .iter()
        .map(|(case, text, _, _)| json!({ "case": case, "text": text }))
        .chain(
            REFUSED
                .iter()
                .map(|(case, text)| json!({ "case": case, "text": text })),
        )
        .collect();
    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        &json!({ "default": DEFAULT_DATE, "cases": cases }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    let failure = answered.header("x-amz-function-error");
    assert_eq!(
        failure, None,
        "case {case:?}: the handler reports each outcome itself, so the invocation carries no \
         function error, got {failure:?} with {}",
        answered.text()
    );
    let read = answered.json();
    let held = read["forms_held"]
        .as_u64()
        .unwrap_or_else(|| panic!("case {case:?}: expected the count of forms, got {read}"));

    for (row, text, expected, offset) in &rows {
        let answered = &read[*row];
        assert_eq!(
            answered["read"],
            json!(expected),
            "case {row:?}: expected {text:?} to be read as {expected}, got {answered}"
        );
        let expected_offset = match offset {
            Some(seconds) => json!(seconds),
            None => Value::Null,
        };
        assert_eq!(
            answered["offset"], expected_offset,
            "case {row:?}: expected {text:?} to carry the offset {expected_offset}, got \
             {answered}"
        );
        asked_about_fewer_forms_than_all(row, text, answered, held);
    }
    for (row, text) in REFUSED {
        let answered = &read[*row];
        assert_eq!(
            answered["refused"],
            json!("ParserError"),
            "case {row:?}: expected {text:?} to be refused by the library's own error, got \
             {answered}"
        );
        asked_about_fewer_forms_than_all(row, text, answered, held);
    }
}

/// The other half of the rule, for one row: the reader is asked only about the forms whose own
/// separators the text carries — none of them where the text carries a separator no form has —
/// so a text, read or refused, never costs the whole table.
fn asked_about_fewer_forms_than_all(row: &str, text: &str, answered: &Value, held: u64) {
    let asked = answered["forms"]
        .as_u64()
        .unwrap_or_else(|| panic!("case {row:?}: expected the count of forms asked, got {answered}"));
    assert!(
        asked < held,
        "case {row:?}: expected {text:?} to be read against fewer than the {held} forms the \
         module holds, got {answered}"
    );
}

/// Create the `python3.12` function `name` out of `source`, and wait until it reports itself
/// Active through the crate's own poll-until helper.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str, source: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 60,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::node_invoke_run::package(&[(
                        "lambda_function.py",
                        source,
                    )])),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// The handler the differences are read through: it reads the two instants of each row and
/// reports what adding their difference back to the second comes to, beside the fields that
/// difference states.
const DELTA_HANDLER_SOURCE: &str = r#"
from dateutil.parser import isoparse
from dateutil.relativedelta import relativedelta


def lambda_handler(event, context):
    read = {}
    for case in event["cases"]:
        first = isoparse(case["first"])
        second = isoparse(case["second"])
        difference = relativedelta(first, second)
        months = difference.years * 12 + difference.months
        # The whole months BETWEEN the two: moving the second by them does not pass the
        # first, and moving it by one month more does — read with the library's own
        # arithmetic, in the direction the two instants are ordered in.
        step = 1 if first >= second else -1
        reached = second + relativedelta(months=months)
        once_more = second + relativedelta(months=months + step)
        read[case["case"]] = {
            "round_trip": (second + difference).isoformat(),
            "months": months,
            "within": reached <= first if step == 1 else reached >= first,
            "one_more_passes": once_more > first if step == 1 else once_more < first,
        }
    return read
"#;

/// One PAIR of instants per row: the case, and the two texts that state them.
///
/// Source: the pairs a handler computing the span between two timestamps of the wire hands the
/// library — two instants inside one month, two across a month boundary, a day the neighbouring
/// month does not have, whole months apart, more than a year apart, and a pair with a time of
/// day beside the date. Each row is driven in BOTH orders, which is what the direction of the
/// difference generalises over.
const PAIRS: &[(&str, &str, &str)] = &[
    (
        "two instants inside one month",
        "2024-01-20T00:00:00",
        "2024-01-15T00:00:00",
    ),
    (
        "two instants across a month boundary",
        "2024-03-01T00:00:00",
        "2024-01-31T00:00:00",
    ),
    (
        "the last day of two months",
        "2024-03-31T00:00:00",
        "2024-01-31T00:00:00",
    ),
    (
        "a day the next month does not have",
        "2024-02-29T00:00:00",
        "2024-01-31T00:00:00",
    ),
    (
        "more than a year apart",
        "2025-02-28T00:00:00",
        "2024-01-31T00:00:00",
    ),
    (
        "a time of day beside the date",
        "2024-01-20T10:30:00",
        "2024-01-15T08:00:00",
    ),
    (
        "the same instant twice",
        "2024-01-15T08:00:00",
        "2024-01-15T08:00:00",
    ),
];

/// The difference between two instants of the wire, in BOTH orders: adding it back to the
/// second reaches the first exactly, whichever of the two is the earlier — which is what a
/// difference of whole months and a remainder means, and what a correction that could step
/// either way never settles on.
#[tokio::test]
async fn the_difference_between_two_wire_instants_adds_back_to_the_other_in_either_order() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "the difference between two instants of the wire";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "runtime-wire-timestamp-difference";
    given_function(&router, case, function, DELTA_HANDLER_SOURCE).await;

    // Each pair, in both orders: the row's own name says which way round it is read.
    let mut ordered: Vec<(String, &str, &str)> = Vec::new();
    for (row, later, earlier) in PAIRS {
        ordered.push((format!("{row}, the later one first"), later, earlier));
        ordered.push((format!("{row}, the earlier one first"), earlier, later));
    }
    let cases: Vec<Value> = ordered
        .iter()
        .map(|(row, first, second)| json!({ "case": row, "first": first, "second": second }))
        .collect();
    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        &json!({ "cases": cases }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    let failure = answered.header("x-amz-function-error");
    assert_eq!(
        failure, None,
        "case {case:?}: every row above is answered by the library, so the invocation carries \
         no function error, got {failure:?} with {}",
        answered.text()
    );
    let read = answered.json();
    for (row, first, second) in &ordered {
        let answered = &read[row.as_str()];
        assert_eq!(
            answered["round_trip"],
            json!(first),
            "case {row:?}: expected the difference from {second:?} added back to it to reach \
             {first:?}, got {answered}"
        );
        // The whole months of the difference are the months BETWEEN the two instants: moving
        // the second by them does not pass the first, and moving it by one more month does.
        assert_eq!(
            answered["within"],
            json!(true),
            "case {row:?}: expected the whole months of the difference not to pass {first:?} \
             when added to {second:?}, got {answered}"
        );
        assert_eq!(
            answered["one_more_passes"],
            json!(true),
            "case {row:?}: expected one month more than the difference to pass {first:?}, got \
             {answered}"
        );
    }
}

