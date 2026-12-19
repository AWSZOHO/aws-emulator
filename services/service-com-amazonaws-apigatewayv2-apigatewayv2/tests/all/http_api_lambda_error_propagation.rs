// SPDX-License-Identifier: CC0-1.0

//! What a client of a deployed HTTP api stage is told when the `AWS_PROXY` route it reached
//! RAN its function and that run produced no proxy response — and what the twin route over the
//! same function and the same integration is told in the same instant.
//!
//! The rule these tables assert, one level above the recorded cases (one api fronting one
//! `python3.12` function through two `AWS_PROXY` integrations, one per `PayloadFormatVersion`,
//! whose handler raises on one path and answers a well-formed envelope on another):
//!
//! > A Lambda proxy integration whose run ended in an unhandled error, and one whose answer the
//! > integration's `PayloadFormatVersion` cannot be read as a proxy response, both produced no
//! > response, so the client is answered the ONE status an HTTP api maps that class to — `500`
//! > with the body `{"message":"Internal Server Error"}` and `content-type:
//! > application/json` — at either payload format version, with nothing of AWS Lambda's error
//! > document in it: neither the handler's own exception message nor the `errorMessage` and
//! > `errorType` members that document carries. A run the format CAN be read as is the client's
//! > answer whatever the twin leg of the same integration did, and `2.0`'s inference is part of
//! > that reading — "if your function returns valid JSON and doesn't return a statusCode, API
//! > Gateway assumes a 200 status code … and the function's response as the body".
//!
//! `Integration$PayloadFormatVersion` is "specifies the format of the payload sent to an
//! integration … For HTTP APIs, supported values for Lambda proxy integrations are 1.0 and
//! 2.0", and `Invoke`'s `FunctionError` "if present, indicates that an error occurred during
//! function execution. Details about the error are included in the response payload" — the
//! document this plane must therefore NOT relay. The statuses and envelopes the data plane
//! answers are recorded behaviour: the `execute-api` data plane is not modelled in Smithy.
//!
//! Nothing here is a value this emulator fills in: every served row asserts the body the
//! handler itself composed from the event it was given, which the gateway has no way to produce
//! without invoking the function, so AWS Lambda is mounted beside this service on one engine.
//!
//! The rows span what the rule generalises over: the payload format version of the integration
//! the route targets (both values the model admits, over ONE function and ONE api, as the
//! recorded cases arrange it), and the shape of what the handler produced — a raised exception,
//! an envelope naming no `statusCode`, one whose `body` is not a string, one whose `statusCode`
//! is no number, a bare string instead of an object, and the well-formed envelope of the twin
//! leg.
//!
//! What the sibling suites pin and this one does not restate: the fault classes decided BEFORE
//! the integration (`http_api_integration_fault_status.rs`), the grant that admits the
//! invocation at all (`http_api_lambda_invoke_permission.rs`), and the mapping of a response
//! the format CAN read (`http_api_backend_dispatch.rs`). What is added here is the LEAK
//! boundary of a failed run and the twin served beside it on one api.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::http_api_backend_dispatch::{
    control, emulator_with_lambda, gateway_may_invoke, given_ungranted_function,
    lambda_integration, INTEGRATION_FAULT, INTEGRATION_FAULT_MESSAGE,
};
use crate::websocket_handshake_data_plane::{message, send, Answer};

/// The Region `http_api_backend_dispatch` signs its calls for, and so the Region the api and
/// the function below live in.
const REGION: &str = "us-east-1";

/// The reserved stage "that serves an api's root", reached with no stage segment at all.
const ROOT_STAGE: &str = "$default";

/// The media type the gateway's own refusal envelope is sent under.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The status the REST data plane answers for a malformed Lambda proxy response. An HTTP api
/// maps every integration that produced no response to [`INTEGRATION_FAULT`], so this must
/// never be seen here.
const BAD_GATEWAY: u16 = 502;

/// The text the handler composes its served body from, so a served row is told from a refused
/// one by a value the FUNCTION produced.
const MARKER: &str = "ran-the-handler";

/// The message the handler raises with, which AWS Lambda reports in its error document and the
/// gateway must withhold from the client.
const RAISED_MESSAGE: &str = "the-handlers-own-sentence";

/// The members AWS Lambda's error document carries, and the exception class a raising handler
/// ends in: none of them may reach a client of the route.
const WITHHELD: [&str; 4] = ["errorMessage", "errorType", "RuntimeError", RAISED_MESSAGE];

/// The handler every route below fronts: it answers a well-formed envelope for the `ok` leg and
/// one of the five answers a payload format cannot be read as for each of the others, chosen by
/// the LAST segment of the path it was given — the path being read from `rawPath` (`2.0`) or
/// `path` (`1.0`), whichever the event it was handed carries.
fn handler_source() -> String {
    format!(
        "import json\n\
         \n\
         \n\
         def lambda_handler(event, context):\n\
         \x20   path = event.get(\"rawPath\") or event.get(\"path\") or \"\"\n\
         \x20   leg = path.rsplit(\"/\", 1)[-1]\n\
         \x20   if leg == \"boom\":\n\
         \x20       raise RuntimeError({raised:?})\n\
         \x20   if leg == \"nostatus\":\n\
         \x20       return {{\"body\": \"no status at all\"}}\n\
         \x20   if leg == \"dictbody\":\n\
         \x20       return {{\"statusCode\": 200, \"body\": {{\"not\": \"a string\"}}}}\n\
         \x20   if leg == \"badstatus\":\n\
         \x20       return {{\"statusCode\": \"two hundred\", \"body\": \"x\"}}\n\
         \x20   if leg == \"bare\":\n\
         \x20       return \"a bare string\"\n\
         \x20   return {{\"statusCode\": 200, \"body\": \"{marker}:\" + path}}\n",
        raised = RAISED_MESSAGE,
        marker = MARKER,
    )
}

/// What the client is owed for one leg of one payload format version.
enum Owed {
    /// The gateway's own `500` for an integration that produced no response, with none of
    /// Lambda's error document in it.
    Refused,
    /// The function's own answer: this status and this body, verbatim.
    Served(u16, String),
}

/// One row: the leg of the handler the route reaches, and what each payload format version owes
/// the client for it.
struct Row {
    case: &'static str,
    /// The last segment of the route's path, which is what the handler branches on.
    leg: &'static str,
    /// What `PayloadFormatVersion` `1.0` owes, and what `2.0` owes — the two differ exactly
    /// where `2.0`'s inference reads an answer `1.0` cannot.
    owed: fn(&str) -> (Owed, Owed),
}

/// The path within the stage a leg is reached at, under the version prefix the integration of
/// that payload format version is fronted by.
fn route_path(version_prefix: &str, leg: &str) -> String {
    format!("/{version_prefix}/{leg}")
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the twin leg, whose envelope both versions read",
            leg: "ok",
            owed: |path| {
                (
                    Owed::Served(200, format!("{MARKER}:{path}")),
                    Owed::Served(200, format!("{MARKER}:{path}")),
                )
            },
        },
        Row {
            case: "a handler that raised",
            leg: "boom",
            owed: |_path| (Owed::Refused, Owed::Refused),
        },
        Row {
            case: "an envelope naming no statusCode, which 2.0 infers a response from",
            leg: "nostatus",
            owed: |_path| {
                (
                    Owed::Refused,
                    // "API Gateway assumes a 200 status code … and the function's response as
                    // the body."
                    Owed::Served(200, json!({ "body": "no status at all" }).to_string()),
                )
            },
        },
        Row {
            case: "an envelope whose body is not a string",
            leg: "dictbody",
            owed: |_path| (Owed::Refused, Owed::Refused),
        },
        Row {
            case: "an envelope whose statusCode is no number",
            leg: "badstatus",
            owed: |_path| (Owed::Refused, Owed::Refused),
        },
        Row {
            case: "a bare string instead of an object, which 2.0 infers a response from",
            leg: "bare",
            owed: |_path| (Owed::Refused, Owed::Served(200, "a bare string".to_string())),
        },
    ]
}

/// The two payload format versions the model admits, with the path prefix the routes over each
/// one's integration carry.
const VERSIONS: [(&str, &str); 2] = [("v1", "1.0"), ("v2", "2.0")];

/// Create the api, one `AWS_PROXY` integration per payload format version over `function_arn`,
/// one route per version and leg, and the auto-deploying stage that serves the api's root.
/// Answers `(ApiId, the host its ApiEndpoint names)`.
async fn given_api(
    emulator: &MultiServiceRouter,
    case: &str,
    function_arn: &str,
    legs: &[&str],
) -> (String, String) {
    let (status, api) = control(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "lambda-error-propagation", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi must answer 201, got {status} {api}"
    );
    let api_id = api
        .get("apiId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateApi answered no apiId: {api}"))
        .to_string();
    let host = api
        .get("apiEndpoint")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateApi answered no apiEndpoint: {api}"))
        .split_once("://")
        .map(|(_scheme, rest)| rest.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: the published endpoint names no authority"));

    for (prefix, version) in VERSIONS {
        let (status, created) = control(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(lambda_integration(function_arn, version)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateIntegration for {version} must answer 201, got {status} \
             {created}"
        );
        let integration_id = created
            .get("integrationId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: CreateIntegration answered no id"))
            .to_string();
        for leg in legs {
            let route_key = format!("GET {}", route_path(prefix, leg));
            let (status, route) = control(
                emulator,
                "POST",
                &format!("/v2/apis/{api_id}/routes"),
                Some(json!({
                    "routeKey": route_key,
                    "target": format!("integrations/{integration_id}"),
                })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: CreateRoute for {route_key:?} must answer 201, got {status} \
                 {route}"
            );
        }
    }

    let (status, stage) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": ROOT_STAGE, "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateStage must answer 201, got {status} {stage}"
    );
    (api_id, host)
}

/// Assert the answer is the gateway's own refusal for an integration that produced no response,
/// carrying nothing of AWS Lambda's error document.
fn refused(case: &str, answer: &Answer) {
    assert_ne!(
        answer.status, BAD_GATEWAY,
        "case {case:?}: an HTTP api maps an integration fault to {INTEGRATION_FAULT}, not to \
         the REST data plane's {BAD_GATEWAY}, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.status,
        INTEGRATION_FAULT,
        "case {case:?}: expected {INTEGRATION_FAULT}, got {}",
        answer.summary()
    );
    assert_eq!(
        message(answer),
        INTEGRATION_FAULT_MESSAGE,
        "case {case:?}: expected the gateway's own sentence, got {}",
        answer.summary()
    );
    assert!(
        answer.content_type.starts_with(JSON_MEDIA_TYPE),
        "case {case:?}: expected {JSON_MEDIA_TYPE}, got {}",
        answer.summary()
    );
    for withheld in WITHHELD {
        assert!(
            !answer.text.contains(withheld),
            "case {case:?}: {withheld:?} must not reach the client, got {}",
            answer.summary()
        );
    }
}

/// Every leg of one function, through an integration of each payload format version on ONE api:
/// the twin leg is answered by the function itself, and every answer the format cannot be read
/// as is the gateway's own `500` with nothing of the error document in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_is_the_gateways_own_five_hundred_and_the_twin_leg_is_served() {
    let case = "one api fronting one function at both payload format versions";
    let (emulator, engine) = emulator_with_lambda();
    let function = "error-propagation-handler";
    let arn = given_ungranted_function(&emulator, &engine, case, function, &handler_source()).await;
    // The grant a client writes beside the api it fronts a route with: narrowed to every stage,
    // method and path of this api, which is the form the recorded cases use.
    let legs: Vec<&str> = rows().iter().map(|row| row.leg).collect();
    let (api_id, host) = given_api(&emulator, case, &arn, &legs).await;
    gateway_may_invoke(
        &emulator,
        case,
        function,
        Some(&format!(
            "arn:aws:execute-api:{REGION}:{}:{api_id}/*",
            engine::emulator_account_id()
        )),
    )
    .await;

    for row in rows() {
        for (index, (prefix, version)) in VERSIONS.iter().enumerate() {
            let path = route_path(prefix, row.leg);
            let owed = (row.owed)(&path);
            let owed = if index == 0 { owed.0 } else { owed.1 };
            let case = format!("{} at payload format {version}", row.case);
            let answer = send(&emulator, &host, "GET", &path, &[]).await;
            match owed {
                Owed::Refused => refused(&case, &answer),
                Owed::Served(status, body) => {
                    assert_eq!(
                        answer.status, status,
                        "case {case:?}: expected the function's own {status}, got {}",
                        answer.summary()
                    );
                    assert_eq!(
                        answer.text, body,
                        "case {case:?}: expected the body {body:?}, got {}",
                        answer.summary()
                    );
                }
            }
        }
    }
}

/// A direct `Invoke` of the SAME function still reports the run that raised as AWS Lambda
/// reports it — `FunctionError` set, with the error document carrying the handler's own message
/// — so the gateway WITHHOLDS that document rather than the function never producing it.
#[tokio::test(flavor = "multi_thread")]
async fn lambda_still_reports_the_error_document_the_gateway_withholds() {
    let case = "a direct Invoke of the raising leg";
    let (emulator, engine) = emulator_with_lambda();
    let function = "error-propagation-direct";
    given_ungranted_function(&emulator, &engine, case, function, &handler_source()).await;
    let (status, answered) = crate::http_api_backend_dispatch::lambda(
        &emulator,
        "POST",
        &format!("/2015-03-31/functions/{function}/invocations"),
        Some(json!({ "rawPath": "/v2/boom" })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: an unhandled error is still HTTP 200 to Lambda's own caller, got \
         {status} {answered}"
    );
    let document = answered.to_string();
    assert!(
        document.contains(RAISED_MESSAGE),
        "case {case:?}: expected Lambda's error document to carry the handler's message, got \
         {document}"
    );
}
