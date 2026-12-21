// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the IAM authorization of the actions this service publishes with NO
//! RESOURCE TYPE — the ones that take no resource-level permission.
//!
//! RULE: an action CloudWatch Logs publishes with no resource type is decided against EVERY
//! resource, so only a statement covering every resource grants it and no statement scoped to
//! a log group — in any of the ARN forms a log-group grant is written in — reaches it; and
//! because the decision is about no resource, a refusal is the account-level sentence naming
//! the calling identity's ACCOUNT and the operation, with no resource ARN in it at all. The
//! code is the AWS-common `AccessDeniedException`, the handler is never reached and nothing of
//! the account changes.
//!
//! The rows span what the rule generalises over: which of those actions is called, which form
//! the caller's grant is written in (the log group's own ARN, the `:*` form that covers the
//! names under it, a prefix wildcard over the path, every resource of this service, every
//! resource), whether the grant names the action or this service's actions as a whole, and a
//! principal carrying no document at all. Beside the table, the control the rule is bounded
//! by: an action published WITH a resource type keeps IAM's per-resource refusal and is
//! granted by a statement scoped to the log group it addresses.
//!
//! The principals are made with IAM's and STS's OWN operations over the same engine, so the
//! documents this service reads are the ones those services wrote, and every case drives the
//! service the way a client does — `POST /` with `X-Amz-Target: Logs_20140328.<Operation>`.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::{assumed_role, statement, Emulator, Principal};
use crate::harness::{base_ms, now_ms, REGION};

/// The wire error code of an authorization refusal, as the AWS "Common Errors" table names it.
/// Stated here rather than read off the crate under test.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The log group every case below queries.
const GROUP: &str = "/no-resource-level/queried";

/// The stream the queried events are written to.
const STREAM: &str = "stream-one";

/// The actions under test: the CloudWatch Logs Insights query-execution reads, addressed by the
/// `queryId` a start handed out. AWS publishes both with no resource type, so each has to be
/// granted on every resource; the start of a query, beside them, IS published with the
/// log-group resource type and is the control this suite bounds the rule with.
const NO_RESOURCE_TYPE: [&str; 2] = ["GetQueryResults", "StopQuery"];

/// An action published WITH a resource type, which a grant scoped to the log group it addresses
/// therefore allows.
const WITH_RESOURCE_TYPE: &str = "StartQuery";

/// The sentence CloudWatch Logs refuses an action that takes no resource-level permission
/// with, stated here independently of the crate under test: the account the calling identity
/// belongs to, the operation, and the empty list of resources the decision was about.
fn account_level_refusal(account_id: &str, operation: &str) -> String {
    format!(
        "User with accountId: {account_id} is not authorized to perform {operation} on \
         resources ."
    )
}

/// The sentence IAM refuses a call ABOUT A RESOURCE with, stated here independently of the
/// crate under test: who was refused, which action, on which resource, and which of IAM's rules
/// withheld the grant.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}"
    )
}

/// The reason clause of a call no readable document allows — IAM's default deny.
fn nothing_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// The IAM action one operation of this service is performed under.
fn action_of(operation: &str) -> String {
    format!("logs:{operation}")
}

/// The log GROUP's own ARN — one of the forms a log-group grant is written in.
fn group_resource(group: &str) -> String {
    format!(
        "arn:aws:logs:{REGION}:{}:log-group:{group}",
        engine::emulator_account_id()
    )
}

/// The wire error code an answer reports, or `None` for an answer that is no error body.
fn reported_code(body: &Value) -> Option<String> {
    let raw = body.get("__type").and_then(Value::as_str)?;
    Some(raw.rsplit(['#', '/']).next().unwrap_or(raw).to_string())
}

/// The message an answer carries.
fn message_of(case: &str, body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: an error carries a message, got {body}"))
        .to_string()
}

/// A log group holding one event, a stream under it, and one query started over it with the
/// account's own credential — the `queryId` the reads under test are addressed by, and the
/// window it was started with.
async fn started_query(aws: &Emulator) -> String {
    aws.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    aws.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    let stamp = base_ms();
    aws.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": [{"timestamp": stamp, "message": "one"}],
        }),
    )
    .await;
    let answer = aws
        .ok(
            WITH_RESOURCE_TYPE,
            &json!({
                "logGroupName": GROUP,
                "startTime": stamp / 1_000 - 60,
                "endTime": now_ms() / 1_000 + 60,
                "queryString": "fields @timestamp, @message",
            }),
        )
        .await;
    answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartQuery answers a queryId, got {answer}"))
        .to_string()
}

/// Assert `operation` called as `principal` was refused with the account-level sentence, and
/// that the sentence names no resource at all.
async fn refused_at_account_level(
    aws: &Emulator,
    principal: &Principal,
    case: &str,
    operation: &str,
    body: &Value,
) {
    let (status, parsed) = aws.call_as(&principal.access_key_id, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to be refused with HTTP 400, got {status} {parsed}"
    );
    assert_eq!(
        reported_code(&parsed).as_deref(),
        Some(ACCESS_DENIED),
        "case {case:?}: expected the error code {ACCESS_DENIED}, got {parsed}"
    );
    let stated = message_of(case, &parsed);
    let expected = account_level_refusal(engine::emulator_account_id(), operation);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected the account-level wording {expected:?}, got {stated:?}"
    );
    assert!(
        !stated.contains("arn:"),
        "case {case:?}: expected a refusal naming no resource ARN, got {stated:?}"
    );
}

/// Assert `operation` called as `principal` reached its handler: the answer is the operation's
/// own, whatever it is — a call the policies admit is past this gate, and what the handler then
/// answers (a success, or a refusal of its own about the query the id names) is not this rule's
/// business.
async fn served(
    aws: &Emulator,
    principal: &Principal,
    case: &str,
    operation: &str,
    body: &Value,
) {
    let (status, parsed) = aws.call_as(&principal.access_key_id, operation, body).await;
    assert_ne!(
        reported_code(&parsed).as_deref(),
        Some(ACCESS_DENIED),
        "case {case:?}: expected the grant to admit {operation}, got {status} {parsed}"
    );
}

/// RULE: an action published with no resource type is granted only by a statement covering
/// every resource — a grant scoped to the log group the query reads, in any form such a grant
/// is written in, allows none of them — and a refusal names the calling account and the
/// operation with no resource ARN.
#[tokio::test]
async fn an_action_with_no_resource_type_needs_a_grant_on_every_resource() {
    let aws = Emulator::new();
    let query_id = started_query(&aws).await;
    let addressed = json!({"queryId": query_id});
    // (case, the resource the grant is scoped to, whether it admits the call)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a grant on the queried log group's own ARN",
            group_resource(GROUP),
            false,
        ),
        (
            "a grant on the names under the queried log group",
            format!("{}:*", group_resource(GROUP)),
            false,
        ),
        (
            "a grant on a prefix wildcard over the group's path",
            format!("{}*", group_resource("/no-resource-level/")),
            false,
        ),
        (
            "a grant on every log group of the account",
            group_resource("*"),
            false,
        ),
        (
            "a grant on every resource of this service",
            format!("arn:aws:logs:{REGION}:{}:*", engine::emulator_account_id()),
            false,
        ),
        ("a grant on every resource", "*".to_string(), true),
    ];
    for (index, (case, resource, admitted)) in rows.into_iter().enumerate() {
        // The grant names this service's actions as a whole, so it covers every operation the
        // rows are run over and the outcome turns on the RESOURCE alone.
        let principal = assumed_role(
            &aws,
            &format!("logs-no-resource-type-{index}"),
            &[statement("Allow", "logs:*", &resource)],
        )
        .await;
        for operation in NO_RESOURCE_TYPE {
            let case = format!("{case} on {operation}");
            if admitted {
                served(&aws, &principal, &case, operation, &addressed).await;
            } else {
                refused_at_account_level(&aws, &principal, &case, operation, &addressed).await;
            }
        }
    }
}

/// RULE: the grant has to name the ACTION as well, so a principal carrying no document, one
/// carrying another service's grant, and one granted another action of this service on every
/// resource are each refused with the same account-level sentence — while the action's own
/// grant on every resource admits it.
#[tokio::test]
async fn the_grant_has_to_name_the_action_on_every_resource() {
    let aws = Emulator::new();
    let query_id = started_query(&aws).await;
    let addressed = json!({"queryId": query_id});
    for operation in NO_RESOURCE_TYPE {
        // (case, the documents the role carries, whether they admit the call)
        let rows: Vec<(&str, Vec<String>, bool)> = vec![
            ("a principal carrying no document at all", vec![], false),
            (
                "a grant for another service's action",
                vec![statement("Allow", "sts:GetCallerIdentity", "*")],
                false,
            ),
            (
                "a grant for another action of this service on every resource",
                vec![statement("Allow", &action_of("DescribeQueryDefinitions"), "*")],
                false,
            ),
            (
                "a grant for the action itself on every resource",
                vec![statement("Allow", &action_of(operation), "*")],
                true,
            ),
        ];
        for (index, (case, documents, admitted)) in rows.into_iter().enumerate() {
            let principal = assumed_role(
                &aws,
                &format!("logs-no-resource-action-{operation}-{index}"),
                &documents,
            )
            .await;
            let case = format!("{case} on {operation}");
            if admitted {
                served(&aws, &principal, &case, operation, &addressed).await;
            } else {
                refused_at_account_level(&aws, &principal, &case, operation, &addressed).await;
            }
        }
    }
}

/// RULE (the bound of the one above): an action published WITH a resource type is still decided
/// against the resource the request addresses — a statement scoped to the log group it names
/// admits it, one scoped to another group refuses it, and that refusal is IAM's per-resource
/// sentence naming the principal, the action and the group's own ARN.
#[tokio::test]
async fn an_action_with_a_resource_type_keeps_the_per_resource_decision() {
    let aws = Emulator::new();
    started_query(&aws).await;
    let start = json!({
        "logGroupName": GROUP,
        "startTime": base_ms() / 1_000 - 60,
        "endTime": now_ms() / 1_000 + 60,
        "queryString": "fields @timestamp, @message",
    });
    let action = action_of(WITH_RESOURCE_TYPE);
    let granted = assumed_role(
        &aws,
        "logs-resource-type-granted",
        &[statement("Allow", &action, &group_resource(GROUP))],
    )
    .await;
    served(
        &aws,
        &granted,
        "a grant scoped to the queried log group",
        WITH_RESOURCE_TYPE,
        &start,
    )
    .await;

    let elsewhere = assumed_role(
        &aws,
        "logs-resource-type-elsewhere",
        &[statement(
            "Allow",
            &action,
            &group_resource("/no-resource-level/other"),
        )],
    )
    .await;
    let case = "a grant scoped to another log group";
    let (status, parsed) = aws
        .call_as(&elsewhere.access_key_id, WITH_RESOURCE_TYPE, &start)
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {WITH_RESOURCE_TYPE} to be refused with HTTP 400, got {status} \
         {parsed}"
    );
    assert_eq!(
        reported_code(&parsed).as_deref(),
        Some(ACCESS_DENIED),
        "case {case:?}: expected the error code {ACCESS_DENIED}, got {parsed}"
    );
    let stated = message_of(case, &parsed);
    let expected = not_authorized(
        &elsewhere.arn,
        &action,
        &group_resource(GROUP),
        &nothing_allows(&action),
    );
    assert_eq!(
        stated, expected,
        "case {case:?}: expected IAM's per-resource wording {expected:?}, got {stated:?}"
    );
}

/// RULE: the decision is taken in front of the handler, so a refused stop stops nothing: the
/// query the refused call named is left in whatever status the clock has given it, and never
/// in the status a stop would have moved it to.
#[tokio::test]
async fn a_refused_stop_leaves_the_query_alone() {
    let aws = Emulator::new();
    let query_id = started_query(&aws).await;
    let principal = assumed_role(
        &aws,
        "logs-refused-stop",
        &[statement("Allow", "logs:*", &group_resource(GROUP))],
    )
    .await;
    refused_at_account_level(
        &aws,
        &principal,
        "a stop under a grant scoped to the queried log group",
        "StopQuery",
        &json!({"queryId": query_id}),
    )
    .await;
    // Read back with the account's own credential, which holds no IAM policies and is served.
    let listed = aws.ok("DescribeQueries", &json!({})).await;
    let queries = listed["queries"]
        .as_array()
        .unwrap_or_else(|| panic!("DescribeQueries reports a queries list, got {listed}"))
        .clone();
    let found = queries
        .iter()
        .find(|query| query["queryId"].as_str() == Some(query_id.as_str()))
        .unwrap_or_else(|| {
            panic!("case \"a refused stop\": expected the query to still be listed, got {queries:?}")
        });
    let status = found["status"].as_str().unwrap_or_default();
    assert_ne!(
        status, "Cancelled",
        "case \"a refused stop\": expected the refused stop to have stopped nothing, got \
         {found:?}"
    );
}
