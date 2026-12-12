// SPDX-License-Identifier: CC0-1.0

//! What a deployed `AWS_PROXY` method makes of the DOCUMENT its function returned: which
//! documents are a proxy response at all, and what the response they describe carries.
//!
//! THE RULE UNDER TEST: **a proxy integration's function returns the proxy-response envelope —
//! `statusCode`, `headers`, `multiValueHeaders`, `body` and `isBase64Encoded`, and nothing else
//! — so a document carrying a member that envelope does not declare, or a `body` that is not a
//! string, describes no response: the method answers `502` with the fixed
//! `{"message": "Internal server error"}` body AND the exception class the endpoint reports a
//! server-side fault of a call it could not pass on in (`x-amzn-ErrorType:
//! InternalServerErrorException`), which is what lets a client classify the failure at all. A
//! well-formed envelope is answered as it describes: a header value given as a number or a
//! boolean is the text of it, and the TWO header maps are MERGED into one set of values per
//! name — a name declared in both carries the values of both, with a key-value pair given in
//! both listed once — so no value a function declared is dropped.**
//!
//! The rows span what the rule generalises over: the member that makes a document malformed (an
//! unrecognised top-level key, a `body` that is an object), the JSON type a header value is
//! given as (text, number, boolean), whether a name is declared in one map, in both with
//! another value, or in both with the same value, a `body` the document declares base64 while
//! the api declares no media type binary, and a document that declares no body at all.
//!
//! Why it matters: a client or an SDK keys its error handling off `x-amzn-ErrorType`, so a
//! `502` without it is a gateway failure a caller can read only as prose; and an envelope the
//! gateway accepts when AWS refuses it serves a malformed answer as a success, while a header
//! map the gateway drops loses `Set-Cookie`-style repeated values silently.
//!
//! Only a suite that mounts both services can pin this: the function and the run that returns
//! the document are AWS Lambda's, and the api, the stage and the integration that reads it are
//! API Gateway's.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::proxy_event_call_facts::{
    apigw, created_function, emulator, grant, invocation_uri, invoke, member,
    method_with_integration, resource, root_resource, ECHO_HANDLER, STAGE,
};

/// The function every method of the api is integrated with.
const FUNCTION: &str = "proxy-response-envelope";

/// The status and body API Gateway answers when the function's answer is no proxy response,
/// serialized as API Gateway serializes a body it renders ITSELF (a space after the member
/// separator), with the exception class the endpoint reports such a fault in.
const BAD_GATEWAY: (u16, &str) = (502, r#"{"message": "Internal server error"}"#);
const ERROR_TYPE_HEADER: &str = "x-amzn-ErrorType";
const INTERNAL_SERVER_ERROR: &str = "InternalServerErrorException";

/// The handler every row runs: it returns the document its own path names, so one function
/// serves every row and each answer is that run's own.
const HANDLER_SOURCE: &str = r#"
def lambda_handler(event, context):
    case = (event.get("path") or "").rsplit("/", 1)[-1]
    if case == "object-body":
        return {"statusCode": 200, "body": {"a": 1}}
    if case == "extra-key":
        return {"statusCode": 200, "body": "extra", "bogusKey": 1}
    if case == "number-header":
        return {"statusCode": 200, "headers": {"x-count": 5}, "body": "numbered"}
    if case == "boolean-header":
        return {"statusCode": 200, "headers": {"x-flag": True}, "body": "flagged"}
    if case == "merged-maps":
        return {
            "statusCode": 200,
            "headers": {"x-repeat": "same", "x-single": "one"},
            "multiValueHeaders": {"x-repeat": ["same", "extra"], "x-listed": ["a", "b"]},
            "body": "merged",
        }
    if case == "same-pair":
        return {
            "statusCode": 200,
            "headers": {"x-repeat": "same"},
            "multiValueHeaders": {"x-repeat": ["same"]},
            "body": "once",
        }
    if case == "base64":
        return {
            "statusCode": 200,
            "body": "c2hhcGUtYnl0ZXM=",
            "isBase64Encoded": True,
        }
    if case == "no-body":
        return {"statusCode": 204}
    return {"statusCode": 200, "body": "plain"}
"#;

/// One row: the path it calls, the status and body the method must answer, the exception class
/// the answer must report, and the headers it must carry with every value under each name.
struct Row {
    case: &'static str,
    path: &'static str,
    status: u16,
    body: &'static str,
    /// The `x-amzn-ErrorType` the answer reports, or `None` for a row the function's own
    /// response is served for.
    error_type: Option<&'static str>,
    headers: &'static [(&'static str, &'static [&'static str])],
}

const ROWS: &[Row] = &[
    Row {
        case: "a body that is an object rather than a string",
        path: "/object-body",
        status: BAD_GATEWAY.0,
        body: BAD_GATEWAY.1,
        error_type: Some(INTERNAL_SERVER_ERROR),
        headers: &[],
    },
    Row {
        case: "an envelope carrying a top-level key no proxy response declares",
        path: "/extra-key",
        status: BAD_GATEWAY.0,
        body: BAD_GATEWAY.1,
        error_type: Some(INTERNAL_SERVER_ERROR),
        headers: &[],
    },
    Row {
        case: "a header value given as a number, which is its text",
        path: "/number-header",
        status: 200,
        body: "numbered",
        error_type: None,
        headers: &[("x-count", &["5"])],
    },
    Row {
        case: "a header value given as a boolean, which is its text",
        path: "/boolean-header",
        status: 200,
        body: "flagged",
        error_type: None,
        headers: &[("x-flag", &["true"])],
    },
    Row {
        case: "a name declared in both maps, and one declared in each alone",
        path: "/merged-maps",
        status: 200,
        body: "merged",
        error_type: None,
        headers: &[
            ("x-repeat", &["same", "extra"]),
            ("x-single", &["one"]),
            ("x-listed", &["a", "b"]),
        ],
    },
    Row {
        case: "the same key-value pair in both maps, which is listed once",
        path: "/same-pair",
        status: 200,
        body: "once",
        error_type: None,
        headers: &[("x-repeat", &["same"])],
    },
    Row {
        case: "a base64 body on an api that declares no media type binary",
        path: "/base64",
        status: 200,
        body: "c2hhcGUtYnl0ZXM=",
        error_type: None,
        headers: &[],
    },
    Row {
        case: "an envelope that declares no body at all",
        path: "/no-body",
        status: 204,
        body: "",
        error_type: None,
        headers: &[],
    },
];

/// RULE: a returned document that is not the proxy envelope earns the `502` with the gateway's
/// own body and exception class, and one that is is served as it describes — a header value
/// coerced to its text, and the two header maps merged into every value a name carries.
#[tokio::test]
async fn a_returned_document_is_the_proxy_envelope_or_earns_the_gateways_own_fault() {
    let router = emulator();
    let function = created_function(&router, FUNCTION, ECHO_HANDLER, HANDLER_SOURCE).await;
    // The grant names no `SourceArn`, so it admits the invocation from every method: WHICH
    // method may invoke the function is not what these rows vary.
    grant(&router, "every method", FUNCTION, "apigateway-invoke", &[]).await;

    let api = member(
        "CreateRestApi",
        &apigw(
            &router,
            "CreateRestApi",
            "POST",
            "/restapis",
            Some(json!({ "name": "proxy-response-envelope" })),
            201,
        )
        .await,
        "id",
    );
    let root = root_resource(&router, &api).await;
    let case_resource = resource(&router, &api, &root, "{case}").await;
    method_with_integration(
        &router,
        &api,
        &case_resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
        json!({
            "type": "AWS_PROXY",
            "httpMethod": "POST",
            "uri": invocation_uri(&function),
        }),
    )
    .await;
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    for row in ROWS {
        let case = row.case;
        let answered = invoke(&router, &api, "GET", row.path, &[], Bytes::new()).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.text(),
            row.body,
            "case {case:?}: expected the body {:?}, got {:?}",
            row.body,
            answered.text()
        );
        let reported = answered.header(ERROR_TYPE_HEADER);
        assert_eq!(
            reported.as_deref(),
            row.error_type,
            "case {case:?}: expected the {ERROR_TYPE_HEADER} {:?}, got {reported:?}",
            row.error_type
        );
        for (name, expected) in row.headers {
            let carried = answered.header_values(name);
            let expected: Vec<String> =
                expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the header {name} to carry {expected:?}, got \
                 {carried:?}"
            );
        }
        // A refused answer carries nothing of the function's own document.
        if row.error_type.is_some() {
            let stated: Value = serde_json::from_slice(&answered.body).unwrap_or(Value::Null);
            assert_eq!(
                stated.get("message").and_then(Value::as_str),
                Some("Internal server error"),
                "case {case:?}: expected the gateway's own sentence, got {:?}",
                answered.text()
            );
        }
    }
}
