// SPDX-License-Identifier: CC0-1.0

//! What a stage's access-log record says about the MEASUREMENT of the request's own
//! integration dispatch.
//!
//! The rule under test, one level above the recorded case:
//!
//! > A `$context` variable that reports the latency of the method's integration carries the
//! > span the stage measured around DISPATCHING to it, as a decimal count of whole
//! > milliseconds, for every request an integration answered — whatever that integration was
//! > and whatever status the answer earned — and carries the one-character placeholder a field
//! > with no value is written as only for a request terminated before any integration ran.
//!
//! That is what tells a reader of the access log a gateway-side refusal from a backend that
//! answered slowly: a line for a request that never reached an integration has to be
//! distinguishable from one that did, and a client that casts the field to a number reads a
//! number on every line of the second kind.
//!
//! The rows differ along what the rule generalises over: the integration that answered (`MOCK`,
//! which reaches no backend at all, and `AWS_PROXY`, which runs a function), the STATUS the
//! stage answered with (a success, a created, the `502` a proxy answer API Gateway cannot read
//! earns), and — on the other side of the rule — WHICH refusal terminated the request before
//! any dispatch (a path the deployment does not hold, and a method its own throttle closed).
//!
//! Only a cross-service suite can pin this: the api, its stage and the logging configuration
//! are API Gateway's, the role the account logs under is AWS IAM's, the function behind a proxy
//! method is AWS Lambda's, and the group each record lands in is CloudWatch Logs' — all of them
//! on ONE engine, as `core/router/src/lib.rs` mounts them. Every record is read back through
//! CloudWatch Logs' own `FilterLogEvents`, so a record that never reached that store cannot
//! pass.

use base64::Engine as _;
use serde_json::{json, Value};

use crate::account_logging_role::install_cloudwatch_role;
use crate::execute_api_data_plane::{deploy, json_template, mock_method, mock_resource};
use crate::proxy_binary_media_types::{
    lambda, member, package, wait_until_active, FUNCTION_TIMEOUT, HANDLER, REGION, ROLE,
};
use crate::rest_api_lifecycle::{
    create_api, gateway_with_iam_and_logs, gateway_with_iam_logs_and_lambda, resource_under,
    Gateway,
};
use crate::stage_access_log_absent_destination::destination_arn;
use crate::stage_access_logging::{create_log_group, delivered, invoke};

/// The stage every api below is deployed to.
const STAGE: &str = "logged";

/// The format every stage below renders its records by: the request's own id, so a record can
/// be found among the records of every other request the stage served, the status the stage
/// answered with, and BOTH members that report the integration's own latency.
///
/// `$context.requestId` is named because `AccessLogSettings$format` requires a format to
/// identify the request at all ("the format must include at least `$context.requestId`").
const FORMAT: &str = concat!(
    r#"{"rid":"$context.requestId","status":"$context.status","#,
    r#""integrationLatency":"$context.integrationLatency","#,
    r#""integrationDotLatency":"$context.integration.latency"}"#
);

/// The members of a rendered record that carry the integration's own latency, in the order the
/// format writes them: the variable AWS publishes the measurement as, and the member path under
/// the integration's own namespace that reports the same measurement to an access log.
const LATENCY_MEMBERS: [&str; 2] = ["integrationLatency", "integrationDotLatency"];

/// The body the `MOCK` methods answer with, which proves an integration — one that reaches no
/// backend at all — did answer the request.
const SERVED: &str = r#"{"served":true}"#;

/// One row of the table: the request made, the status it earns, and whether an integration
/// ANSWERED it, which is what decides whether its record states a measurement or the
/// placeholder.
struct Row {
    case: &'static str,
    /// The verb the request is sent under.
    verb: &'static str,
    /// What the client asks for within the stage.
    asked_for: &'static str,
    /// The status the stage answers with, which `$context.status` reports in decimal.
    status: u16,
    /// Whether an integration was DISPATCHED to for this request.
    dispatched: bool,
}

/// Assert what `record` states for each member of [`LATENCY_MEMBERS`]: one decimal count of
/// milliseconds under both of them for a request an integration answered, and the placeholder
/// under both for one no integration was dispatched for.
///
/// The count itself is a per-run measurement, so what is asserted is the FORM the field takes —
/// a decimal integer rather than the placeholder — and that the two members, which report one
/// span, agree.
fn assert_latency(record: &Value, case: &str, dispatched: bool) {
    let placeholder = ::service_common::api_gateway_access_logs::UNRESOLVED_VALUE;
    let mut stated: Vec<String> = Vec::with_capacity(LATENCY_MEMBERS.len());
    for name in LATENCY_MEMBERS {
        let value = record
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no {name:?} member in the record {record}"))
            .to_string();
        if dispatched {
            let millis = value.parse::<u64>().ok().filter(|_| {
                !value.is_empty() && value.bytes().all(|digit| digit.is_ascii_digit())
            });
            assert!(
                millis.is_some(),
                "case {case:?}: expected {name:?} to state the integration's latency as a \
                 decimal count of milliseconds, got {value:?}"
            );
        } else {
            assert_eq!(
                value, placeholder,
                "case {case:?}: expected {name:?} to state the placeholder {placeholder:?} for a \
                 request no integration answered, got {value:?}"
            );
        }
        stated.push(value);
    }
    assert!(
        stated.windows(2).all(|pair| pair[0] == pair[1]),
        "case {case:?}: expected every member reporting the integration's latency to state one \
         span, got {stated:?}"
    );
}

/// The record `group` holds for the request `request_id`, parsed: exactly one, since one
/// request a stage answers leaves one record.
async fn record_of(
    gateway: &Gateway,
    group: &str,
    request_id: &str,
    case: &str,
) -> Value {
    let records = delivered(&gateway.router, group)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: CloudWatch Logs reports no group {group:?}"));
    let mut mine: Vec<Value> = Vec::new();
    for record in &records {
        let rendered: Value = serde_json::from_str(record).unwrap_or_else(|error| {
            panic!("case {case:?}: the record {record:?} is not the JSON the format is: {error}")
        });
        if rendered.get("rid").and_then(Value::as_str) == Some(request_id) {
            mine.push(rendered);
        }
    }
    assert_eq!(
        mine.len(),
        1,
        "case {case:?}: expected exactly one record for the request {request_id:?} in \
         {group:?}, got {mine:?} among {records:?}"
    );
    mine.remove(0)
}

/// Point `stage`'s access logging at `group`, rendered by [`FORMAT`], as an operator configures
/// it.
async fn configure_access_logging(gateway: &Gateway, api: &str, group: &str) {
    let answer = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{STAGE}"),
            Some(json!({
                "patchOperations": [
                    {
                        "op": "replace",
                        "path": "/accessLogSettings/destinationArn",
                        "value": destination_arn(group, false),
                    },
                    { "op": "replace", "path": "/accessLogSettings/format", "value": FORMAT },
                ],
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "setup UpdateStage accessLogSettings: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
}

/// The destination the `MOCK` table below delivers into.
const MOCK_GROUP: &str = "/apigw/integration-latency/mock";

/// The resource the `MOCK` methods sit on, and the one whose own throttle is closed.
const OPEN: &str = "open";
const LIMITED: &str = "limited";

/// An api carrying the two `MOCK` resources, deployed to [`STAGE`] with the throttle of the
/// closed method written on it. Answers the api id.
async fn deployed_mock_api(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "integration-latency-mock").await;
    let open = mock_resource(
        gateway,
        &api,
        &root,
        OPEN,
        "GET",
        "200",
        json_template(SERVED),
    )
    .await;
    // A second verb on the same resource, answering a different status: what the record states
    // is the measurement of the dispatch and not of the status it produced.
    mock_method(
        gateway,
        &api,
        &open,
        "POST",
        "201",
        json_template(SERVED),
    )
    .await;
    mock_resource(
        gateway,
        &api,
        &root,
        LIMITED,
        "GET",
        "200",
        json_template(SERVED),
    )
    .await;
    deploy(gateway, &api, STAGE).await;
    // The method whose own throttle admits nothing: "both limits at zero" closes the method, so
    // its requests are shed before the integration is performed at all.
    let throttled = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{STAGE}"),
            Some(json!({
                "patchOperations": [
                    {
                        "op": "replace",
                        "path": format!("/~1{LIMITED}/GET/throttling/rateLimit"),
                        "value": "0",
                    },
                    {
                        "op": "replace",
                        "path": format!("/~1{LIMITED}/GET/throttling/burstLimit"),
                        "value": "0",
                    },
                ],
            })),
        )
        .await;
    assert_eq!(
        throttled.status, 200,
        "setup UpdateStage throttling: expected 200, got {} with {:?}",
        throttled.status, throttled.body
    );
    api
}

/// RULE: a record of a request an integration answered states the measured dispatch in
/// milliseconds, and a record of a request refused before any dispatch states the placeholder.
#[tokio::test]
async fn a_record_states_the_measured_dispatch_and_the_placeholder_only_without_one() {
    // Rows differ along the status the stage answered and along whether an integration was
    // dispatched to: two served requests on one integration type that reaches no backend, and
    // the two classes of refusal a stage words before any dispatch.
    let rows = [
        Row {
            case: "a request a MOCK integration answered 200",
            verb: "GET",
            asked_for: "/open",
            status: 200,
            dispatched: true,
        },
        Row {
            case: "a request another method of the same resource answered 201",
            verb: "POST",
            asked_for: "/open",
            status: 201,
            dispatched: true,
        },
        Row {
            case: "the same served request again, which is a record of its own",
            verb: "GET",
            asked_for: "/open",
            status: 200,
            dispatched: true,
        },
        Row {
            case: "a path the deployment does not hold, refused before any dispatch",
            verb: "GET",
            asked_for: "/nope",
            status: 403,
            dispatched: false,
        },
        Row {
            case: "a method its own throttle closed, shed before any dispatch",
            verb: "GET",
            asked_for: "/limited",
            status: 429,
            dispatched: false,
        },
    ];

    let gateway = gateway_with_iam_and_logs();
    install_cloudwatch_role(&gateway, "apigw-integration-latency").await;
    let api = deployed_mock_api(&gateway).await;
    // The destination is a log group of the ACCOUNT's, created before the stage is pointed at
    // it: API Gateway delivers into a group that is there and brings none into existence.
    create_log_group(&gateway.router, MOCK_GROUP).await;
    configure_access_logging(&gateway, &api, MOCK_GROUP).await;

    for row in rows {
        let case = row.case;
        let answered = invoke(&gateway.router, &api, STAGE, row.verb, row.asked_for).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {} from the stage, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let request_id = answered
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));

        let record = record_of(&gateway, MOCK_GROUP, &request_id, case).await;
        assert_eq!(
            record.get("status").and_then(Value::as_str),
            Some(row.status.to_string().as_str()),
            "case {case:?}: expected the record to state the status the stage answered, got \
             {record}"
        );
        assert_latency(&record, case, row.dispatched);
    }
}

/// The destination the proxy-integrated stage below delivers into.
const PROXY_GROUP: &str = "/apigw/integration-latency/proxy";

/// The function the proxy method runs.
const FUNCTION: &str = "integration-latency-handler";

/// The resource that method sits on.
const PROXIED: &str = "run";

/// The handler behind the proxy method: the `shape` query parameter says what it returns, so
/// one package serves both rows — a proxy response API Gateway can read, and one it cannot,
/// which is a `body` that is not a string.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    shape = (event.get("queryStringParameters") or {}).get("shape") or "well-formed"
    if shape == "body-not-a-string":
        return {"statusCode": 200, "body": {"not": "a string"}}
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"answered": True}),
    }
"#;

/// An api whose one `GET` method proxies to the function, granted, deployed to the stage and
/// pointed at [`PROXY_GROUP`]. Answers the api id.
async fn deployed_proxy_api(gateway: &Gateway, function_arn: &str) -> String {
    let (api, root) = create_api(gateway, "integration-latency-proxy").await;
    let resource = resource_under(gateway, &api, &root, PROXIED).await;
    let method = format!("/restapis/{api}/resources/{resource}/methods/GET");
    let put = gateway
        .call("PUT", &method, Some(json!({ "authorizationType": "NONE" })))
        .await;
    assert_eq!(
        put.status, 201,
        "setup PutMethod: expected 201, got {} with {:?}",
        put.status, put.body
    );
    let integration = gateway
        .call(
            "PUT",
            &format!("{method}/integration"),
            Some(json!({
                "type": "AWS_PROXY",
                // `integrationHttpMethod` travels under its `jsonName`, which is what
                // `smithy_query(query="operation",operation="PutIntegration")` reports.
                "httpMethod": "POST",
                "uri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                     {function_arn}/invocations"
                ),
            })),
        )
        .await;
    assert_eq!(
        integration.status, 201,
        "setup PutIntegration: expected 201, got {} with {:?}",
        integration.status, integration.body
    );
    let granted = lambda(
        &gateway.router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/*/*",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission: expected 201, got {} with {:?}",
        granted.status,
        granted.text()
    );
    deploy(gateway, &api, STAGE).await;
    configure_access_logging(gateway, &api, PROXY_GROUP).await;
    api
}

/// RULE, on the integration type that RUNS a backend: a request a function answered states the
/// measured dispatch whatever API Gateway made of that answer — the `502` a proxy response it
/// cannot read earns is a request whose integration ran just as the `200` is.
///
/// Driven on a MULTI-THREADED runtime, as the assembled emulator serves a request: the stage's
/// request awaits an invocation this same process answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_a_function_answered_states_its_latency_whatever_the_answer_earned() {
    // Rows differ along what the function returned, and so along the status the stage answered:
    // a proxy response API Gateway can read, and one it cannot.
    let rows = [
        Row {
            case: "a proxy response the api can read",
            verb: "GET",
            asked_for: "/run?shape=well-formed",
            status: 200,
            dispatched: true,
        },
        Row {
            case: "a proxy response whose body is not a string, which the api answers 502 from",
            verb: "GET",
            asked_for: "/run?shape=body-not-a-string",
            status: 502,
            dispatched: true,
        },
    ];

    let gateway = gateway_with_iam_logs_and_lambda();
    install_cloudwatch_role(&gateway, "apigw-integration-latency-proxy").await;
    let created = lambda(
        &gateway.router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup CreateFunction: expected 201, got {} with {:?}",
        created.status,
        created.text()
    );
    let function_arn = member("CreateFunction", &created.json(), "FunctionArn");
    wait_until_active(&gateway.router, FUNCTION).await;
    create_log_group(&gateway.router, PROXY_GROUP).await;
    let api = deployed_proxy_api(&gateway, &function_arn).await;

    for row in rows {
        let case = row.case;
        let answered = invoke(&gateway.router, &api, STAGE, row.verb, row.asked_for).await;
        assert_eq!(
            answered.status,
            row.status,
            "case {case:?}: expected HTTP {} from the stage, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let request_id = answered
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));

        let record = record_of(&gateway, PROXY_GROUP, &request_id, case).await;
        assert_eq!(
            record.get("status").and_then(Value::as_str),
            Some(row.status.to_string().as_str()),
            "case {case:?}: expected the record to state the status the stage answered, got \
             {record}"
        );
        assert_latency(&record, case, row.dispatched);
    }
}
