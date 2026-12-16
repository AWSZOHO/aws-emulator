// SPDX-License-Identifier: CC0-1.0

//! What a `GetMetricData` result says when the Lambda DATA SOURCE a `LAMBDA()` call names
//! answers with the documented `Error` object instead of data.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees on the result of the query
//! that called the RUNNING connector.
//!
//! The RULE asserted: a connector error is TRANSLATED into one of the modelled `StatusCode`
//! values — the one the error's `Code` names, else `InternalError` for a fault code of the
//! connector's own — and the result reports that status with no datapoints, TWO messages — the
//! connector's own `(Code, Value)` pair relayed verbatim, and CloudWatch's own note
//! `{Code: 'Lambda', Value: "The Lambda function returned StatusCode '<status>'"}` naming the
//! status it translated the error into — and the `Label` the query resolves, which for such an
//! answer is the calling query's own `Id`: "the human-readable label associated with the data"
//! (`smithy_query(query="shape",shape="MetricDataResult")`) is the one an expression's result
//! carries, and an error answer supplies no label of its own, so the empty, status-coded result is
//! named the way every other result of an expression query is.
//!
//! The rows differ along what the rule generalises over: the FORM of the code the connector
//! reported (a fault code of its own, a code naming each of the modelled statuses, the same name
//! in another case), the text it reported beside it, and the `Id` the request gave the calling
//! query ("The valid characters are letters, numbers, and underscore. The first character must be
//! a lowercase letter.", `smithy_query(query="doc",shape="MetricDataQuery",member="Id")`), so the
//! label asserted is that query's id rather than one fixed name.
//!
//! WHICH results carry a label at all — an answer a source served against a read this service
//! refused before asking any source — is `crate::metric_data_source_label_provenance`.

use serde_json::{json, Value};

use crate::lambda_alarm_actions::{emulator_with_lambda, until_active};
use crate::metric_data_source_queries::{
    base_time, create_connector, grant_data_source, messages_of, read, result_of, timestamps_of,
};

/// The `Code` of the note CloudWatch itself adds beside a relayed connector error.
const NOTE_CODE: &str = "Lambda";

/// The `(Code, Value)` pairs one result's `Messages` carry, sorted — the response may list a
/// result's messages in any order, so the account is compared as a SET.
fn sorted_pairs(messages: &[Value]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = messages
        .iter()
        .map(|message| {
            (
                message
                    .get("Code")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                message
                    .get("Value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    pairs.sort();
    pairs
}

/// RULE: a connector error becomes the status its code names (else `InternalError`), with no
/// datapoints, the connector's own pair relayed and CloudWatch's own note about the translation.
///
/// The status names the rows exercise are the values of the service's own `StatusCode` enum
/// [Complete, InternalError, PartialData, Forbidden] (`MetricDataResult$StatusCode`), each
/// covered below, beside codes that name none of them.
#[tokio::test]
async fn a_connector_error_is_reported_as_the_status_it_translates_to_and_a_note() {
    let case = "a connector answering with an Error object";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "error-translating-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    for (case, id, code, token, expected_status) in [
        (
            "a fault code of the connector's own",
            "broken",
            "UpstreamStoreUnreachable",
            "store-a",
            "InternalError",
        ),
        (
            "a fault code of the connector's own, written in another form",
            "c1",
            "Store.Unreachable",
            "store-b",
            "InternalError",
        ),
        (
            "a code naming the forbidden status",
            "src",
            "Forbidden",
            "store-c",
            "Forbidden",
        ),
        (
            "the forbidden status name spelled in lower case",
            "q",
            "forbidden",
            "store-d",
            "Forbidden",
        ),
        (
            "a code naming the partial-data status",
            "upstream_store_2",
            "PartialData",
            "store-e",
            "PartialData",
        ),
        (
            "a code naming the internal-error status itself",
            "e9",
            "InternalError",
            "store-f",
            "InternalError",
        ),
        (
            // `Complete` is no account of a failure, so an error carrying it is a fault code
            // like any other.
            "a code naming the complete status",
            "readTheStore",
            "Complete",
            "store-g",
            "InternalError",
        ),
    ] {
        let (status, body) = read(
            &emulator,
            base,
            json!([
                {
                    "Id": "healthy",
                    "Expression": format!("LAMBDA('{function}', 'series')"),
                    "Period": 60,
                },
                {
                    "Id": id,
                    "Expression": format!("LAMBDA('{function}', 'error', '{code}', '{token}')"),
                    "Period": 60,
                },
            ]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body}"
        );

        let (label, found_status, values) = result_of(&body, id);
        assert_eq!(
            found_status, expected_status,
            "case {case:?}: expected the status {expected_status:?}, got {found_status:?} in \
             {body}"
        );
        // The error answer carries no label of its own, so the empty result is named the way
        // every other result of an expression query is: with that query's own `Id`.
        assert_eq!(
            label, id,
            "case {case:?}: expected the Label {id:?}, got {label:?} in {body}"
        );
        assert!(
            values.is_empty(),
            "case {case:?}: expected no values for a connector that answered an error, got \
             {values:?} in {body}"
        );
        let timestamps = timestamps_of(&body, id);
        assert!(
            timestamps.is_empty(),
            "case {case:?}: expected no time stamps for a connector that answered an error, got \
             {timestamps:?} in {body}"
        );

        let found = sorted_pairs(&messages_of(&body, id));
        let mut expected = vec![
            (code.to_string(), format!("store {token} did not answer")),
            (
                NOTE_CODE.to_string(),
                format!("The Lambda function returned StatusCode '{expected_status}'"),
            ),
        ];
        expected.sort();
        assert_eq!(
            found, expected,
            "case {case:?}: expected the messages {expected:?}, got {found:?} in {body}"
        );

        // The sibling query on the same connector in the same request is unaffected: one
        // result's translated error is an account of THAT result.
        let (healthy_label, healthy_status, healthy_values) = result_of(&body, "healthy");
        assert_eq!(
            healthy_status, "Complete",
            "case {case:?}: expected the sibling query's status Complete, got \
             {healthy_status:?} in {body}"
        );
        assert_eq!(
            healthy_values,
            vec![1.0, 2.0],
            "case {case:?}: expected the sibling query's series [1.0, 2.0], got \
             {healthy_values:?} in {body}"
        );
        // And it keeps the label its own answer carries — the one the connector gave the series
        // it served — so the label of an error result is not standing in for every result's.
        assert_eq!(
            healthy_label, "connector series",
            "case {case:?}: expected the sibling query's label \"connector series\", got \
             {healthy_label:?} in {body}"
        );
    }
}
