// SPDX-License-Identifier: CC0-1.0

//! The INTEGRATION TIME LIMIT CloudWatch reads a `LAMBDA()` data source under: how long it waits
//! for the connector of one query, and what that query's result says when the wait runs out.
//!
//! THE RULE: the integration with a metrics connector has a time limit of its own, well inside
//! the function timeout the caller configured — a connector that has not answered by then is
//! ABANDONED, and that query's `MetricDataResult` reports `StatusCode` `InternalError`
//! ("InternalError indicates that an error occurred", `MetricDataResult$StatusCode`) with EMPTY
//! `Timestamps` and `Values` and one `Messages` entry whose `Code` is `Lambda` and whose `Value`
//! is `The integration with Lambda timed out`. The queries of the same request that answered in
//! time are unaffected. So data CloudWatch did not obtain in time is never served as a complete
//! series, and the retry signal a dashboard or an alarm reads off such a result is there.
//!
//! What a client gets from it: a caller can tell data CloudWatch really obtained from data that
//! arrived too late, so the `INSUFFICIENT_DATA` and retry paths around a slow connector are
//! taken instead of late values being presented as complete.
//!
//! The rows span what the rule generalises over: where the connector's answer falls relative to
//! the limit (well inside it, and past it), and whether the lagging query stands alone or beside
//! a query the same connector answers promptly in the same request. The connector's own function
//! timeout is longer than either wait, so what decides each row is the INTEGRATION's limit and
//! not the function's.

use serde_json::{json, Value};

use crate::lambda_alarm_actions::{emulator_with_lambda, until_active};
use crate::metric_data_source_queries::{
    base_time, create_connector, grant_data_source, messages_of, read, result_of, timestamps_of,
};

/// How long the lagging connector waits before answering: past CloudWatch's integration limit,
/// and still inside the connector's own function timeout, so the row is about the integration.
const PAST_THE_LIMIT_SECS: i64 = 12;

/// How long the prompt connector waits: well inside the limit, so its series is served.
const INSIDE_THE_LIMIT_SECS: i64 = 1;

/// The account a timed-out result gives of itself, as AWS words it.
const TIMED_OUT_MESSAGE: &str = "The integration with Lambda timed out";

#[tokio::test]
async fn a_connector_answering_past_the_integration_limit_reports_internal_error() {
    let case = "a lagging metrics connector";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "lagging-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    // One request, two queries over the SAME connector: one that answers inside the limit and
    // one that answers past it. The in-time query is what shows the limit is per query rather
    // than per request.
    let (status, body) = read(
        &emulator,
        base,
        json!([
            {
                "Id": "prompt",
                "Expression": format!("LAMBDA('{function}', 'lag', {INSIDE_THE_LIMIT_SECS})"),
                "Period": 60,
            },
            {
                "Id": "lagging",
                "Expression": format!("LAMBDA('{function}', 'lag', {PAST_THE_LIMIT_SECS})"),
                "Period": 60,
            },
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the request itself is answered, got {status} with {body}"
    );

    // The lagging query: the modelled failure status, no series at all, and the one account of
    // the timed-out integration.
    let (_label, lagging_status, lagging_values) = result_of(&body, "lagging");
    assert_eq!(
        lagging_status, "InternalError",
        "case {case:?}: expected the abandoned query to report InternalError, got \
         {lagging_status:?} in {body}"
    );
    assert!(
        lagging_values.is_empty(),
        "case {case:?}: expected no values for a query CloudWatch obtained no data for, got \
         {lagging_values:?}"
    );
    let lagging_stamps = timestamps_of(&body, "lagging");
    assert!(
        lagging_stamps.is_empty(),
        "case {case:?}: expected no time stamps either, got {lagging_stamps:?}"
    );
    let expected: Vec<Value> = vec![json!({"Code": "Lambda", "Value": TIMED_OUT_MESSAGE})];
    let messages = messages_of(&body, "lagging");
    assert_eq!(
        messages, expected,
        "case {case:?}: expected the timed-out integration to be reported as {expected:?}, got \
         {messages:?} in {body}"
    );

    // The query the same connector answered in time is served its series, so the limit abandons
    // the query that ran past it and nothing else.
    let (_label, prompt_status, prompt_values) = result_of(&body, "prompt");
    assert_eq!(
        prompt_status, "Complete",
        "case {case:?}: expected the in-time query to be Complete, got {prompt_status:?} in \
         {body}"
    );
    assert_eq!(
        prompt_values,
        vec![1.0, 2.0],
        "case {case:?}: expected the in-time query's own series, got {prompt_values:?} in {body}"
    );
    assert!(
        messages_of(&body, "prompt").is_empty(),
        "case {case:?}: an in-time query says nothing about a timeout, got {body}"
    );
}

#[tokio::test]
async fn a_lagging_connector_is_abandoned_even_when_it_is_the_only_query() {
    // The same rule for a request whose ONLY query lags: the result is the same shape, so the
    // outcome is not an artefact of another query being answered beside it.
    let case = "a lagging connector alone in the request";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "lagging-only-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    let (status, body) = read(
        &emulator,
        base,
        json!([{
            "Id": "alone",
            "Expression": format!("LAMBDA('{function}', 'lag', {PAST_THE_LIMIT_SECS})"),
            "Period": 60,
        }]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the request itself is answered, got {status} with {body}"
    );
    let (_label, reported, values) = result_of(&body, "alone");
    assert_eq!(
        (reported.as_str(), values.as_slice()),
        ("InternalError", [].as_slice()),
        "case {case:?}: expected InternalError with no values, got {body}"
    );
    assert_eq!(
        messages_of(&body, "alone"),
        vec![json!({"Code": "Lambda", "Value": TIMED_OUT_MESSAGE})],
        "case {case:?}: expected the timed-out integration to be reported, got {body}"
    );
}
