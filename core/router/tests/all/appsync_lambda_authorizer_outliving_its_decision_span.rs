// SPDX-License-Identifier: CC0-1.0

//! A Lambda AUTHORIZER that is still RUNNING when the span AppSync gives a decision closes —
//! end to end over the real `MultiServiceRouter`, with AppSync publishing the endpoint and
//! Lambda running the function.
//!
//! RULE — the span a service states for WAITING on an in-process invocation bounds the WAIT and
//! nothing else. The invocation is synchronous, so Lambda runs the function to its own
//! completion under the FUNCTION's own `Timeout` whatever the waiter does with the answer: a
//! caller that stops waiting stops reading the answer, it does not take the run away. So a
//! request whose authorizer had not answered when the decision span closed is refused — HTTP
//! 401, no `data` member, and one `UnauthorizedException` naming the lapse rather than a
//! denial — AND the run that was given up on still finishes, leaving everything it performs
//! after that instant: the lines it logs, and every call and record its handler makes. An
//! invocation that answers INSIDE the span is read as it always was.
//!
//! Two services have to agree for that to hold — AppSync publishes the endpoint, hands the
//! token to the function and stops waiting at its span, and Lambda runs the function and holds
//! the log group the run writes to — so this is the suite that can pin it.
//!
//! The rows span what the rule generalises over: whether the function answers inside the span
//! (so the hop reads the answer) or outlives it (so the hop gives up on it), and the token each
//! request presents, which is what each run records about itself — one outliving run is not a
//! special case of the other.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_lambda_data_source_and_authorizer::{
    appsync_ok, build_router, create_function, post_published_uri,
};
use crate::appsync_multi_provider_field_directive_authorization::{
    BUDGET, LOOK_AGAIN, REGION, SCHEMA_CREATED, UNAUTHORIZED_ERROR_TYPE, UNAUTHORIZED_STATUS,
};

/// The authorizer every request below is decided by. It reads the KIND off the token presented —
/// everything up to the first `-` — and a `slow` token is one it answers only after thirteen
/// seconds, longer than the ten AppSync gives a Lambda authorizer to decide, so the hop that
/// invoked it has stopped waiting by the time it answers. Either way it RECORDS that it finished,
/// by printing the token it was invoked for, and admits the call.
const AUTHORIZER_HANDLER: &str = r#"
import time

def handler(event, context):
    token = event.get("authorizationToken", "")
    kind, _, marker = token.partition("-")
    if kind == "slow":
        time.sleep(13)
    print("AUTHORIZER-FINISHED " + token)
    return {
        "isAuthorized": True,
        "resolverContext": {"holder": marker},
        "ttlOverride": 0,
    }
"#;

/// The function that authorizer is.
const AUTHORIZER_FUNCTION: &str = "authorizer-outliving-its-span";

/// The group a run of that function writes its lines to: "the default log group for a Lambda
/// function is `/aws/lambda/<function name>`" (`LoggingConfig$LogGroup`).
fn log_group() -> String {
    format!("/aws/lambda/{AUTHORIZER_FUNCTION}")
}

/// What the handler prints once it has finished, whether or not anybody was still waiting for
/// its answer: the line a completed run leaves in its own log group.
fn finished_line(token: &str) -> String {
    format!("AUTHORIZER-FINISHED {token}")
}

/// The schema the API serves: one field, answering what the authorizer published about the
/// caller.
const SCHEMA: &str = "\
schema {\n  query: Query\n}\n\
\n\
type Query {\n  holder: String\n}\n";

/// The type that field is declared on, and the data source its resolver is attached to.
const QUERY_TYPE: &str = "Query";
const DATA_SOURCE: &str = "local";

/// The sentence a call whose authorizer was still RUNNING when its span closed is refused with
/// (`service::graphql_api::authorizer::TIMED_OUT_MESSAGE`): it names the lapse, which is what
/// tells a hung authorizer from a deliberate denial.
const TIMED_OUT_MESSAGE: &str =
    "You are not authorized to make this call because the lambda invocation timed out.";

/// How long a case looks for the line a run leaves once it has finished. Generous on purpose —
/// a run outliving the decision span finishes a few seconds after the refusal, and what the case
/// asserts is that it finishes at all, never how fast the host ran it.
const FINISH_BUDGET: Duration = Duration::from_secs(60);

/// The key a call below signs with, which is what a service reads the caller's identity from.
/// The signature itself is never checked in this target.
const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// AWS's own managed execution-role policy, which is what admits a run's three log writes
/// (`logs:CreateLogGroup`, `logs:CreateLogStream`, `logs:PutLogEvents`): a function whose role
/// carries it is one whose lines reach its log group.
const BASIC_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// One request: the token it presents, whether the authorizer answers inside the decision span,
/// and what the endpoint therefore answers — the field's value for a decision that arrived, and
/// the refusal naming the lapse for one that did not.
struct Row {
    case: &'static str,
    token: &'static str,
    status: u16,
    holder: Option<&'static str>,
    message: Option<&'static str>,
}

/// RULE: a decision span bounds the WAIT alone — the request whose authorizer outlived it is
/// refused with the lapse, and that run still finishes and leaves its record, while a run that
/// answers inside the span decides the call as it always did.
#[tokio::test]
async fn an_authorizer_outliving_its_decision_span_is_given_up_on_but_still_finishes() {
    let router = build_router();
    let authorizer = create_function(&router, AUTHORIZER_FUNCTION, AUTHORIZER_HANDLER).await;
    // What the run RECORDS is read out of the function's own log group, and a run writes there
    // only where its execution role admits those writes, so the role that function was created
    // to run as (`<function name>-exec`) is given AWS's own managed execution-role policy.
    attach_basic_execution(&router, &format!("{AUTHORIZER_FUNCTION}-exec")).await;
    let graphql_uri = create_api(&router, "authorizer-outliving-its-span", &authorizer).await;

    let rows = [
        Row {
            case: "an authorizer that answers inside the decision span",
            token: "fast-n1",
            status: 200,
            holder: Some("n1"),
            message: None,
        },
        Row {
            case: "an authorizer still running when the decision span closed",
            token: "slow-n2",
            status: UNAUTHORIZED_STATUS,
            holder: None,
            message: Some(TIMED_OUT_MESSAGE),
        },
        Row {
            case: "another request whose authorizer outlives the same span",
            token: "slow-n3",
            status: UNAUTHORIZED_STATUS,
            holder: None,
            message: Some(TIMED_OUT_MESSAGE),
        },
    ];

    for row in &rows {
        let case = row.case;
        let (status, answered) = post_published_uri(
            case,
            &graphql_uri,
            &json!({"query": "query { holder }"}),
            &[("authorization", row.token.to_string())],
        )
        .await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected {}, got {status} and {answered}",
            row.status
        );
        match row.holder {
            Some(expected) => assert_eq!(
                answered["data"]["holder"].as_str(),
                Some(expected),
                "case {case:?}: expected data.holder to be {expected:?}, got {answered}"
            ),
            None => assert!(
                answered.get("data").is_none(),
                "case {case:?}: expected no data member in the refusal, got {answered}"
            ),
        }
        let reported: Vec<(String, String)> = answered["errors"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| {
                        (
                            entry["errorType"].as_str().unwrap_or_default().to_string(),
                            entry["message"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<(String, String)> = row
            .message
            .map(|message| {
                vec![(
                    UNAUTHORIZED_ERROR_TYPE.to_string(),
                    message.to_string(),
                )]
            })
            .unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected exactly the errors this answer earns ({expected:?}), got \
             {answered}"
        );

        // And the run itself: whether or not this hop was still waiting for it, the invocation
        // finished and left the line it prints once it has. Looked for until it is there rather
        // than waited out, so the case asserts the CONDITION and not a span.
        let finished = finished_line(row.token);
        let held = messages_once_holding(&router, &finished).await;
        assert!(
            held.iter().any(|message| message.contains(&finished)),
            "case {case:?}: expected the run to finish and leave {finished:?} in {:?}, it holds \
             {held:?}",
            log_group()
        );
    }
}

/// Look at the function's own log group until it holds a message containing `needle`, and answer
/// every message it held then — the CONDITION is what is waited for rather than a span.
///
/// Bounded by [`FINISH_BUDGET`], and it answers what the group held either way, so the case
/// itself states what it expected of a run that never left its line.
async fn messages_once_holding(router: &MultiServiceRouter, needle: &str) -> Vec<String> {
    let deadline = Instant::now() + FINISH_BUDGET;
    loop {
        let held = messages_in(router, &log_group()).await;
        if held.iter().any(|message| message.contains(needle)) || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every message Amazon CloudWatch Logs holds in `group` right now.
async fn messages_in(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (status, answered) = logs(
        router,
        "FilterLogEvents",
        &json!({ "logGroupName": group }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    answered["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Attach [`BASIC_EXECUTION_POLICY`] to `role_name`, so a run of the function that assumes it
/// may write the lines it prints to its own log group.
async fn attach_basic_execution(router: &MultiServiceRouter, role_name: &str) {
    let body = format!(
        "Action=AttachRolePolicy&Version=2010-05-08&RoleName={role_name}\
         &PolicyArn={BASIC_EXECUTION_POLICY}"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("iam.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", signed_for("iam"))
        .body(Bytes::from(body.clone()))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: AttachRolePolicy({role_name:?}) must answer 200, got {status} with {text}"
    );
}

/// A SigV4 `Authorization` header whose credential is the ambient key, for `signing_name`.
fn signed_for(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={AMBIENT_KEY}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One Amazon CloudWatch Logs call over its `awsJson1_1` wire, as its status and parsed body.
async fn logs(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let payload = serde_json::to_vec(body).expect("the test body serializes");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://logs.{REGION}.amazonaws.com/"))
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Logs_20140328.{operation}"))
        .header("authorization", signed_for("logs"))
        .body(Bytes::from(payload))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create the API — `AWS_LAMBDA` as its own authentication type, so every request is decided by
/// the authorizer — install [`SCHEMA`] on it and attach the one resolver its field is answered
/// by. Answers the URL the API published for its GraphQL endpoint, which is the address every
/// request above is made to.
async fn create_api(router: &MultiServiceRouter, name: &str, authorizer_arn: &str) -> String {
    let created = appsync_ok(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": name,
            "authenticationType": "AWS_LAMBDA",
            "lambdaAuthorizerConfig": {
                "authorizerUri": authorizer_arn,
                // No window at all, so every request is decided by its own invocation.
                "authorizerResultTtlInSeconds": 0,
            },
        })),
    )
    .await;
    let api = &created["graphqlApi"];
    let api_id = api["apiId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateGraphqlApi reports no apiId, got {created}"))
        .to_string();
    let graphql_uri = api["uris"]["GRAPHQL"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the API must publish a GRAPHQL endpoint, got {created}"))
        .to_string();
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/schemacreation"),
        Some(json!({"definition": ::aws_smithy_types::base64::encode(SCHEMA)})),
    )
    .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let settled = appsync_ok(
            router,
            "GET",
            &format!("/v1/apis/{api_id}/schemacreation"),
            None,
        )
        .await;
        if settled["status"].as_str() == Some(SCHEMA_CREATED) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the schema creation must be performed, last read {settled}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/{QUERY_TYPE}/resolvers"),
        Some(json!({
            "fieldName": "holder",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "requestMappingTemplate":
                "{\"version\": \"2018-05-29\", \"payload\": \
                 $util.toJson($ctx.identity.resolverContext.holder)}",
            "responseMappingTemplate": "$util.toJson($ctx.result)",
        })),
    )
    .await;
    graphql_uri
}
