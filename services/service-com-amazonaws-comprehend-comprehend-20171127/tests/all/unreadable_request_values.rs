// SPDX-License-Identifier: CC0-1.0

//! How Comprehend refuses a request body value the modelled member it is bound to cannot be READ
//! from, over the wire.
//!
//! RULE: a value whose JSON class the modelled type of its member admits no reading of — a quoted
//! literal where the model declares an integer, a number where it declares a string, a list where
//! it declares a structure — never becomes a value at all, so no rule the model declares is even
//! reached. That is the PROTOCOL's deserialization failure: HTTP 400 with the wire error type
//! `SerializationException` and the sentence naming the CLASS of value sent and the modelled type
//! it could not be read as, carried in the capitalised `Message` member. A value that WAS read
//! and then broke a rule the model declares (a `@range`, `@length` or `@pattern` break, an absent
//! `@required` member) is a different class of failure and keeps this service's own constraint
//! refusal.
//!
//! [`an_unreadable_value_is_refused_as_a_serialization_failure`] is a TABLE whose rows differ
//! along the CLASS of value sent and the modelled TYPE of the member it is bound to, over several
//! operations of this service; [`a_value_that_was_read_is_the_constraint_layers_to_refuse`] then
//! shows the other side of the split on the same member, inside and outside its modelled range.

use serde_json::Value;

use crate::comprehend_client::{error_code, error_message, Comprehend};

/// The wire error type the protocol's deserialization failure carries. Not a shape this
/// service's model declares: the request never became an input, so no operation ran to answer
/// with a modelled error of its own.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// One body this service cannot read, and the sentence it is refused with.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: &'static str,
    sentence: &'static str,
}

/// The classes a caller can send against the modelled kinds this service declares.
const ROWS: &[Row] = &[
    Row {
        case: "a quoted literal bound to an integer member",
        operation: "ListDocumentClassifierSummaries",
        body: r#"{"MaxResults":"STRING_VALUE"}"#,
        sentence: "STRING_VALUE can not be converted to an Integer",
    },
    Row {
        case: "a flag bound to an integer member",
        operation: "ListDocumentClassifierSummaries",
        body: r#"{"MaxResults":true}"#,
        sentence: "BOOLEAN_VALUE can not be converted to an Integer",
    },
    Row {
        case: "a list bound to an integer member",
        operation: "ListDocumentClassifierSummaries",
        body: r#"{"MaxResults":[10]}"#,
        sentence: "ARRAY_VALUE can not be converted to an Integer",
    },
    Row {
        case: "a fraction bound to an integer member",
        operation: "ListDocumentClassifierSummaries",
        body: r#"{"MaxResults":10.5}"#,
        sentence: "NUMBER_VALUE can not be converted to an Integer",
    },
    Row {
        case: "a whole number past the member's width",
        operation: "ListDocumentClassifierSummaries",
        body: r#"{"MaxResults":2147483648}"#,
        sentence: "NUMBER_VALUE can not be converted to an Integer",
    },
    Row {
        case: "a quoted literal bound to another operation's integer member",
        operation: "ListDocumentClassifiers",
        body: r#"{"MaxResults":"20"}"#,
        sentence: "STRING_VALUE can not be converted to an Integer",
    },
    Row {
        case: "a number bound to a string member",
        operation: "DescribeEndpoint",
        body: r#"{"EndpointArn":7}"#,
        sentence: "NUMBER_VALUE can not be converted to a String",
    },
    Row {
        case: "an object bound to a string member",
        operation: "DetectSentiment",
        body: r#"{"Text":{"body":"hello"},"LanguageCode":"en"}"#,
        sentence: "OBJECT_VALUE can not be converted to a String",
    },
    Row {
        case: "a string bound to a list member",
        operation: "BatchDetectEntities",
        body: r#"{"TextList":"hello","LanguageCode":"en"}"#,
        sentence: "STRING_VALUE can not be converted to a List",
    },
    Row {
        case: "a list bound to a structure member",
        operation: "StartSentimentDetectionJob",
        body: r#"{"InputDataConfig":[],"OutputDataConfig":{"S3Uri":"s3://b/out/"},"DataAccessRoleArn":"arn:aws:iam::123456789012:role/R","LanguageCode":"en"}"#,
        sentence: "ARRAY_VALUE can not be converted to a Structure",
    },
];

#[tokio::test]
async fn an_unreadable_value_is_refused_as_a_serialization_failure() {
    let comprehend = Comprehend::new();

    for row in ROWS {
        let case = row.case;
        let (status, body) = raw(&comprehend, row.operation, row.body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a body that cannot be read is a client fault, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            SERIALIZATION_EXCEPTION,
            "case {case:?}: expected {SERIALIZATION_EXCEPTION}, got {body}"
        );
        assert_eq!(
            body.get("Message").and_then(Value::as_str),
            Some(row.sentence),
            "case {case:?}: expected the sentence under the capitalised member, got {body}"
        );
        // The refusal names the CLASS of value, never the value: nothing a caller could grow
        // into a long response is echoed back.
        assert!(
            !error_message(&body).contains("hello"),
            "case {case:?}: the refusal must echo nothing of the request, got {body}"
        );
    }
}

#[tokio::test]
async fn a_value_that_was_read_is_the_constraint_layers_to_refuse() {
    let comprehend = Comprehend::new();

    // The same member, with values the codec CAN read: inside its modelled `@range` 1..500 and
    // at each side of it. Whatever this service words such a refusal as, it is not the
    // protocol's deserialization failure — the value became a value and then met a rule.
    for (case, body) in [
        ("one past the modelled maximum", r#"{"MaxResults":501}"#),
        ("one below the modelled minimum", r#"{"MaxResults":0}"#),
        ("a negative count", r#"{"MaxResults":-1}"#),
    ] {
        let (status, answer) = raw(&comprehend, "ListDocumentClassifierSummaries", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside the modelled range is refused, got {status}: {answer}"
        );
        assert_ne!(
            error_code(&answer),
            SERIALIZATION_EXCEPTION,
            "case {case:?}: a value that was READ is no deserialization failure, got {answer}"
        );
        assert!(
            !error_message(&answer).contains("can not be converted"),
            "case {case:?}: expected a constraint refusal, got {answer}"
        );
    }

    // And a value of the modelled class is read: the paging member reaches the operation
    // itself, which answers for it rather than this layer.
    let (status, answer) = raw(
        &comprehend,
        "ListDocumentClassifierSummaries",
        r#"{"MaxResults":10}"#,
    )
    .await;
    assert_ne!(
        error_code(&answer),
        SERIALIZATION_EXCEPTION,
        "case \"a readable value\": expected the request to reach the operation, got {status}: \
         {answer}"
    );
}

/// POST `operation` with `body` EXACTLY as written, so a suite can send a value no typed client
/// would build, returning the HTTP status and the parsed answer.
async fn raw(comprehend: &Comprehend, operation: &str, body: &str) -> (u16, Value) {
    let response = comprehend
        .framed(
            crate::comprehend_client::JSON_URI,
            ::bytes::Bytes::copy_from_slice(body.as_bytes()),
            &[
                ("content-type", crate::comprehend_client::JSON_CONTENT_TYPE),
                (
                    "x-amz-target",
                    &crate::comprehend_client::json_target(operation),
                ),
            ],
        )
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation}: response body is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}
