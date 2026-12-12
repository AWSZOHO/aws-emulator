// SPDX-License-Identifier: CC0-1.0

//! The JSON form every instant a GATEWAY RULE response reports takes on the wire.
//!
//! THE RULE UNDER TEST. On this service's `restJson1` wire the form of a timestamp is the
//! MEMBER's own: a member whose target carries `@timestampFormat("date-time")` is an RFC 3339
//! / ISO-8601 UTC STRING in every response that reports it, never `restJson1`'s default
//! epoch-seconds NUMBER — a number is not a value a client accepts where the model declares a
//! date-time, so the whole call fails to deserialize. This API reports an instant to at most
//! millisecond precision either way (see `src/state/wire_timestamps.rs`).
//!
//! WHY THE GATEWAY RULE PINS IT. Every instant the rule family reports targets
//! `DateTimestamp`, which the model marks `@timestampFormat("date-time")`:
//! `CreateGatewayRuleResponse.createdAt`, `GetGatewayRuleResponse.createdAt`/`updatedAt` and
//! `UpdateGatewayRuleResponse.createdAt`/`updatedAt`
//! (`smithy_query(query="operation",
//! operation="CreateGatewayRule,GetGatewayRule,UpdateGatewayRule")`) and the
//! `GatewayRuleDetail.createdAt`/`updatedAt` the listing pages over
//! (`smithy_query(query="shape",shape="GatewayRuleDetail,DateTimestamp")`). One resource is
//! reported by four operations and two shapes here, so a rendering applied per operation
//! rather than per member cannot pass every row. `createdAt` is `@required` and `updatedAt`
//! optional, and `CreateGatewayRuleResponse` declares no `updatedAt` at all.
//!
//! WHAT IS PINNED ELSEWHERE. The member SCHEMAS the codec reads the form off, and the
//! contrast with a member targeting the prelude `smithy.api#Timestamp` (which keeps the
//! epoch-seconds default), are pinned in `list_projection_wire_form.rs`; this suite checks
//! the rule family end to end over HTTP, which no other suite does.
//!
//! The rows differ along what the rule generalises over: the operation reporting the member
//! (a create's answer, a read, an update's answer, a list element), the member and whether it
//! is `@required`, the condition/description form the rule was written with, how many rules
//! the gateway holds, and how the listing is paged.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The most fractional digits of a second this API reports.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// How long a poll loop keeps looking for a clock-owed transition, and how long it pauses
/// between looks. Generous: the loop waits for the CONDITION, never for a span, so a loaded
/// host only takes more turns.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(20);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The fractional-second digits a rendered instant carries: the digits after the decimal
/// point in the seconds field of an RFC 3339 date-time, which its zone designator ends.
fn fractional_digits(rendered: &str) -> usize {
    rendered
        .split_once('.')
        .map(|(_, tail)| {
            tail.chars()
                .take_while(|digit| digit.is_ascii_digit())
                .count()
        })
        .unwrap_or_default()
}

/// Assert `value` is the date-time wire form: a JSON STRING that parses as an RFC 3339 UTC
/// instant, with no more precision than this API reports.
///
/// The instant itself comes from this process's clock, so what is under test is the JSON TYPE
/// and the lexical form — never a particular instant.
fn assert_date_time(case: &str, member: &str, value: &Value) -> DateTime {
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} as an RFC 3339 string, got {value} ({value:?})")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} {rendered:?} does not parse as RFC 3339 ({error})")
    });
    assert!(
        rendered.ends_with('Z'),
        "case {case:?}: expected {member} in UTC with a Z designator, got {rendered:?}"
    );
    assert!(
        parsed.secs() > 0,
        "case {case:?}: expected {member} to name an instant after the epoch, got {rendered:?}"
    );
    assert!(
        fractional_digits(rendered) <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: expected {member} with at most {MAX_FRACTIONAL_DIGITS} fractional \
         digits, got {rendered:?}"
    );
    parsed
}

/// Create a gateway and hand back its `gatewayId` once it reports `READY` — a rule write is
/// refused until the gateway is routable.
async fn gateway(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({"name": name, "roleArn": ROLE_ARN, "authorizerType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup {name:?}: expected HTTP 202 from CreateGateway, got {} ({})",
        created.status, created.body
    );
    let gateway_id = text(&created.body, "gatewayId");
    let started = Instant::now();
    loop {
        let answer = send(router, "GET", &format!("/gateways/{gateway_id}/"), None).await;
        if text(&answer.body, "status") == "READY" {
            return gateway_id;
        }
        assert!(
            started.elapsed() <= POLL_DEADLINE,
            "setup {name:?}: the gateway never reached READY, last read {}",
            answer.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Read the rule again until it reports `wanted`, or the deadline passes — the transition is
/// the clock's, so the loop looks for the CONDITION rather than waiting a fixed time.
async fn rule_reporting(
    router: &MultiServiceRouter,
    gateway_id: &str,
    rule_id: &str,
    wanted: &str,
) -> Answer {
    let started = Instant::now();
    loop {
        let answer = send(
            router,
            "GET",
            &format!("/gateways/{gateway_id}/rules/{rule_id}"),
            None,
        )
        .await;
        if text(&answer.body, "status") == wanted {
            return answer;
        }
        assert!(
            started.elapsed() <= POLL_DEADLINE,
            "the rule {rule_id} never reported {wanted}, last read {}",
            answer.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One page of the listing, at an optional page size and resume token.
async fn list_page(
    router: &MultiServiceRouter,
    gateway_id: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Answer {
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!("nextToken={next_token}"));
    }
    let uri = if query.is_empty() {
        format!("/gateways/{gateway_id}/rules")
    } else {
        format!("/gateways/{gateway_id}/rules?{}", query.join("&"))
    };
    let answer = send(router, "GET", &uri, None).await;
    assert_eq!(
        answer.status, 200,
        "expected HTTP 200 from ListGatewayRules at size {max_results:?}, got {} ({})",
        answer.status, answer.body
    );
    answer
}

/// Every rule entry the listing reports, walked page by page at `page_size`.
async fn listed_rules(
    router: &MultiServiceRouter,
    gateway_id: &str,
    page_size: Option<i32>,
) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let page = list_page(router, gateway_id, page_size, token.as_deref()).await;
        entries.extend(
            page.body
                .get("gatewayRules")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => return entries,
        }
        assert!(
            entries.len() < 100,
            "the listing at size {page_size:?} never ran out of pages"
        );
    }
}

/// The rules each row writes: the request form varies (a path condition, a principal
/// condition, no condition at all; a description and none), and so does the priority, which
/// one gateway holds at most one rule per.
///
/// Every condition and action below is built from the union members the model declares —
/// `Condition` is `matchPrincipals | matchPaths` and `Action` is
/// `routeToTarget | configurationBundle` (`smithy_query(query="closure",
/// operation="CreateGatewayRule")`).
fn written_rules() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a rule with a path condition and a description",
            json!({
                "priority": 1,
                "conditions": [{"matchPaths": {"anyOf": ["/orders/*"]}}],
                "actions": [{"routeToTarget": {"staticRoute": {"targetName": "orders"}}}],
                "description": "route the orders prefix",
            }),
        ),
        (
            "a rule with a principal condition and no description",
            json!({
                "priority": 500,
                "conditions": [{"matchPrincipals": {"anyOf": [
                    {"iamPrincipal": {"arn": "arn:aws:iam::000000000000:role/Caller"}}
                ]}}],
                "actions": [{"routeToTarget": {"staticRoute": {"targetName": "reports"}}}],
            }),
        ),
        (
            "a rule with no conditions, at the highest published priority",
            json!({
                "priority": 1_000_000,
                "actions": [{"routeToTarget": {"staticRoute": {"targetName": "fallback"}}}],
                "description": "the catch-all route",
            }),
        ),
    ]
}

/// Every instant the gateway-rule family reports is an RFC 3339 UTC string: on the create's
/// answer, on the read, on the update's answer and on each element of the listing, however
/// the listing is paged.
#[tokio::test]
async fn each_gateway_rule_instant_takes_the_date_time_wire_form() {
    let router = router();
    let gateway_id = gateway(&router, "rulewireform").await;

    // (case, the body reporting the member, the member) — collected as the rows are driven.
    let mut rows: Vec<(String, Value, &'static str)> = Vec::new();
    let mut rule_ids: Vec<String> = Vec::new();

    for (case, body) in written_rules() {
        let created = send(
            &router,
            "POST",
            &format!("/gateways/{gateway_id}/rules"),
            Some(&body),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateGatewayRule, got {} ({})",
            created.status, created.body
        );
        // `CreateGatewayRuleResponse` declares no `updatedAt`, so the answer carries none.
        assert_eq!(
            created.body.get("updatedAt"),
            None,
            "case {case:?}: the create's answer reports no updatedAt, got {}",
            created.body
        );
        let rule_id = text(&created.body, "ruleId");
        rows.push((format!("CreateGatewayRule, {case}"), created.body, "createdAt"));

        // The read, once the clock has settled the rule, reports both instants.
        let settled = rule_reporting(&router, &gateway_id, &rule_id, "ACTIVE").await;
        for member in ["createdAt", "updatedAt"] {
            rows.push((
                format!("GetGatewayRule, {case}"),
                settled.body.clone(),
                member,
            ));
        }
        rule_ids.push(rule_id);
    }

    // One rule is changed, so the update's own answer is a row too.
    let changed = rule_ids.first().expect("the rows wrote rules").clone();
    let updated = send(
        &router,
        "PATCH",
        &format!("/gateways/{gateway_id}/rules/{changed}"),
        Some(&json!({"description": "the description after the patch"})),
    )
    .await;
    assert_eq!(
        updated.status, 202,
        "case \"UpdateGatewayRule\": expected HTTP 202, got {} ({})",
        updated.status, updated.body
    );
    for member in ["createdAt", "updatedAt"] {
        rows.push((
            "UpdateGatewayRule, the changed rule".to_string(),
            updated.body.clone(),
            member,
        ));
    }

    // The listing, whole and one entry per page: the element shape carries the same members.
    for page_size in [None, Some(1), Some(2)] {
        let entries = listed_rules(&router, &gateway_id, page_size).await;
        assert_eq!(
            entries.len(),
            rule_ids.len(),
            "case \"ListGatewayRules at size {page_size:?}\": the listing reports every rule \
             the gateway holds, got {entries:?}"
        );
        for entry in entries {
            let rule_id = text(&entry, "ruleId");
            for member in ["createdAt", "updatedAt"] {
                rows.push((
                    format!("ListGatewayRules at size {page_size:?}, rule {rule_id}"),
                    entry.clone(),
                    member,
                ));
            }
        }
    }

    for (case, body, member) in rows {
        let value = body
            .get(member)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the answer reports {member}, got {body}"));
        assert_date_time(&case, member, &value);
    }
}

/// The form belongs to the member, not to the operation: a listing entry reports the very
/// rendering the read of the same rule reports, an untouched rule reports the instant it was
/// created at as its `updatedAt`, and a changed rule's `updatedAt` is not before its
/// `createdAt`.
#[tokio::test]
async fn a_listing_entry_reports_the_rendering_the_read_reports() {
    let router = router();
    let gateway_id = gateway(&router, "rulewireformentry").await;

    let created = send(
        &router,
        "POST",
        &format!("/gateways/{gateway_id}/rules"),
        Some(&json!({
            "priority": 42,
            "conditions": [{"matchPaths": {"anyOf": ["/billing/*"]}}],
            "actions": [{"routeToTarget": {"staticRoute": {"targetName": "billing"}}}],
            "description": "the rule this suite reads back",
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup: expected HTTP 202 from CreateGatewayRule, got {} ({})",
        created.status, created.body
    );
    let rule_id = text(&created.body, "ruleId");
    let read = rule_reporting(&router, &gateway_id, &rule_id, "ACTIVE").await;

    let entry = listed_rules(&router, &gateway_id, None)
        .await
        .into_iter()
        .find(|entry| text(entry, "ruleId") == rule_id)
        .unwrap_or_else(|| panic!("case \"the entry\": the listing carries {rule_id}"));
    for member in ["createdAt", "updatedAt"] {
        assert_eq!(
            entry.get(member),
            read.body.get(member),
            "case \"the entry beside its read\": the entry's {member} is the read's, got {entry} \
             beside {}",
            read.body
        );
    }

    // Nothing has changed the rule, so the create's instant is what both report.
    assert_eq!(
        read.body.get("createdAt"),
        created.body.get("createdAt"),
        "case \"the read beside its create\": the stored instant does not change, got {} beside \
         {}",
        read.body,
        created.body
    );
    let created_at = assert_date_time(
        "the untouched rule",
        "createdAt",
        &read.body["createdAt"],
    );
    let updated_at = assert_date_time(
        "the untouched rule",
        "updatedAt",
        &read.body["updatedAt"],
    );
    assert_eq!(
        (updated_at.secs(), updated_at.subsec_nanos()),
        (created_at.secs(), created_at.subsec_nanos()),
        "case \"the untouched rule\": nothing has updated it, so updatedAt is createdAt, got {}",
        read.body
    );

    let updated = send(
        &router,
        "PATCH",
        &format!("/gateways/{gateway_id}/rules/{rule_id}"),
        Some(&json!({"priority": 43})),
    )
    .await;
    assert_eq!(
        updated.status, 202,
        "case \"the changed rule\": expected HTTP 202 from UpdateGatewayRule, got {} ({})",
        updated.status, updated.body
    );
    let changed_created = assert_date_time(
        "the changed rule",
        "createdAt",
        &updated.body["createdAt"],
    );
    let changed_updated = assert_date_time(
        "the changed rule",
        "updatedAt",
        &updated.body["updatedAt"],
    );
    assert!(
        (changed_updated.secs(), changed_updated.subsec_nanos())
            >= (changed_created.secs(), changed_created.subsec_nanos()),
        "case \"the changed rule\": updatedAt is not before createdAt, got {}",
        updated.body
    );
}
