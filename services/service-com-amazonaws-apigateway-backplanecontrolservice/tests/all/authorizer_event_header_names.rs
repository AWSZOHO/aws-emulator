// SPDX-License-Identifier: CC0-1.0

//! The NAMES the event a `REQUEST` authorizer is handed reports the request's headers under.
//!
//! RULE: API Gateway reports a request header under the name the CLIENT SENT IT wherever this
//! data plane reports one — the event a `REQUEST` authorizer is handed as much as the event a
//! proxy integration is — and a client writes an HTTP field name in its canonical spelling,
//! each `-`-separated token capitalized. The transport this emulator is reached over folds
//! every field name to lower case before a request arrives, so the spelling reported is that
//! canonical reconstruction, the same one a mapping template reads the request's header lines
//! under: a function reading `event["headers"]["Authorization"]` — the identity source such an
//! authorizer is usually declared with — finds the value the client presented, rather than
//! nothing under a spelling no client writes.
//!
//! The rows differ along what the rule generalises over: a field name of one token, of two and
//! of three, one the client wrote in the canonical spelling and one it wrote in lower case
//! (indistinguishable by the time the request arrives, because a field name compares
//! case-insensitively), and a name sent TWICE, which the multi-valued map carries both values
//! of — the authorizer's event reports every header under one spelling in both maps.
//!
//! Only a suite mounting both services can pin this: the event is API Gateway's and the
//! function that reports it back is AWS Lambda's.

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::{
    apigw, dispatch, emulator, lambda, member, package, wait_until_active, Answer,
    FUNCTION_TIMEOUT, HANDLER, REGION, ROLE, STAGE,
};

/// The function the authorizer names.
const FUNCTION: &str = "authorizer-event-header-names";

/// The header the authorizer declares as its identity source, in the spelling the declaration
/// uses: `method.request.header.{name}` is matched case-insensitively, so this is the name the
/// CLIENT sends and the name the function looks the value up by.
const IDENTITY_HEADER: &str = "Authorization";

/// The scheme the client presents its token under, and the token itself.
const PRESENTED: &str = "Bearer let-me-in";

/// The path the gated method sits on.
const ROUTE: &str = "gated";

/// The authorizer's function: it looks the identity source up by the name a client sends it
/// under — no case folding of its own — and publishes what it found beside the NAMES both header
/// maps of the event carry, each as a scalar, which is the only kind of value an authorizer may
/// publish. A run that cannot find the header at all raises instead of returning an authorizer
/// output, so a failure to name the header the client's way is not a decision either.
const HANDLER_SOURCE: &str = r#"
def lambda_handler(event, context):
    headers = event["headers"]
    multi = event["multiValueHeaders"]
    presented = headers["Authorization"]
    return {
        "principalId": "caller",
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": "Allow",
                    "Resource": event["methodArn"],
                }
            ],
        },
        "context": {
            "presented": presented,
            "names": ",".join(sorted(headers)),
            "multiNames": ",".join(sorted(multi)),
            "multiAuthorization": ",".join(multi["Authorization"]),
        },
    }
"#;

/// The integration response template: it reports back what the authorizer published, so what
/// the client reads is the event the function was handed.
const RESPONSE_TEMPLATE: &str = "{\"presented\":\"$context.authorizer.presented\",\
                                 \"names\":\"$context.authorizer.names\",\
                                 \"multiNames\":\"$context.authorizer.multiNames\",\
                                 \"multiAuthorization\":\"$context.authorizer.multiAuthorization\"}";

/// One header the client sends, and the name the event must report it under.
struct Sent {
    case: &'static str,
    /// The name the client writes on the request.
    sent: &'static str,
    /// Every value it carries, in the order sent.
    values: &'static [&'static str],
    /// The name the event reports it under.
    reported: &'static str,
}

/// The headers the row sends beside its credential. The rows differ along how many tokens the
/// field name has, the case the client wrote it in, and how many values it carries.
const SENT: &[Sent] = &[
    Sent {
        case: "a one-token name",
        sent: "Accept",
        values: &["application/json"],
        reported: "Accept",
    },
    Sent {
        case: "a two-token name the client wrote in lower case",
        sent: "x-trace",
        values: &["t-1"],
        reported: "X-Trace",
    },
    Sent {
        case: "a three-token name",
        sent: "X-Client-Tier",
        values: &["gold"],
        reported: "X-Client-Tier",
    },
    Sent {
        case: "a name the client sent twice",
        sent: "x-multi",
        values: &["one", "two"],
        reported: "X-Multi",
    },
];

/// RULE: the event a `REQUEST` authorizer is handed names every header the way the client sent
/// it — the canonical spelling of each field name — in both the single- and the multi-valued
/// map, so the function finds the identity source it was declared with.
#[tokio::test]
async fn a_request_authorizers_event_names_each_header_as_the_client_sent_it() {
    let router = emulator();
    let function_arn = created_function(&router).await;
    let api = gated_api(&router, &function_arn).await;

    let mut headers: Vec<(&str, &str)> = vec![(IDENTITY_HEADER, PRESENTED)];
    for sent in SENT {
        for value in sent.values {
            headers.push((sent.sent, value));
        }
    }
    let answered = dispatch(
        &router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{ROUTE}"),
        &headers,
        Bytes::new(),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"the call the authorizer admitted\": expected the integration's own HTTP 200, \
         got {} with {:?}",
        answered.status,
        answered.text()
    );
    let reported = answered.json();
    let read = |member_name: &str| {
        reported
            .get(member_name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };

    // The value the function found under the name the client presented it with.
    assert_eq!(
        read("presented"),
        PRESENTED,
        "case \"the identity source the authorizer was declared with\": expected the event to \
         carry {PRESENTED:?} under {IDENTITY_HEADER:?}, got {reported}"
    );
    // Every value a repeated name carries, under that same one spelling.
    assert_eq!(
        read("multiAuthorization"),
        PRESENTED,
        "case \"the multi-valued view of the identity source\": expected {PRESENTED:?}, got \
         {reported}"
    );

    let names = read("names");
    let multi_names = read("multiNames");
    for sent in SENT {
        let case = sent.case;
        let present = |carried: &str| {
            carried
                .split(',')
                .any(|reported_name| reported_name == sent.reported)
        };
        assert!(
            present(&names),
            "case {case:?}: expected the event's \"headers\" to name {:?} sent as {:?} as \
             {:?}, got {names:?}",
            sent.sent,
            sent.values,
            sent.reported
        );
        assert!(
            present(&multi_names),
            "case {case:?}: expected the event's \"multiValueHeaders\" to name {:?} as {:?}, \
             got {multi_names:?}",
            sent.sent,
            sent.reported
        );
    }
}

/// Create the authorizer's function from its own package and wait for Lambda to report it
/// `Active`, which is the transition that service owes a created function.
async fn created_function(router: &MultiServiceRouter) -> String {
    let created = lambda(
        router,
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
        "setup CreateFunction: expected HTTP 201 from Lambda, got {} with {:?}",
        created.status,
        created.text()
    );
    let arn = member("CreateFunction", &created.json(), "FunctionArn");
    wait_until_active(router, FUNCTION).await;
    grant(router).await;
    arn
}

/// Grant `apigateway.amazonaws.com` the invocation of the function, which is what lets the
/// stage ask it at all.
async fn grant(router: &MultiServiceRouter) {
    let granted: Answer = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigw-authorizer",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission: expected HTTP 201 from Lambda, got {} with {:?}",
        granted.status,
        granted.text()
    );
}

/// Stand the api up: the `REQUEST` authorizer naming the function, one `CUSTOM` method behind a
/// `MOCK` integration whose response template reports what the authorizer published, and the
/// deployment that mints the stage.
async fn gated_api(router: &MultiServiceRouter, function_arn: &str) -> String {
    let created = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "authorizer-event-header-names" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");
    let authorizer = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "header-name-authorizer",
            "type": "REQUEST",
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
            // Nothing is HELD, so this call's own invocation decides it.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");
    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": ROUTE })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    let method = format!("/restapis/{api}/resources/{resource}/methods/GET");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &method,
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("{method}/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
        })),
        201,
    )
    .await;
    apigw(
        router,
        "PutMethodResponse",
        "PUT",
        &format!("{method}/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegrationResponse",
        "PUT",
        &format!("{method}/integration/responses/200"),
        Some(json!({
            "statusCode": "200",
            "selectionPattern": "",
            "responseTemplates": { "application/json": RESPONSE_TEMPLATE },
        })),
        201,
    )
    .await;
    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api
}
