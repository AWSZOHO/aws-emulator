// SPDX-License-Identifier: CC0-1.0

//! The wire form of the instants this service's POLICY plane reports, on the summary
//! structures its listings carry as much as on the reads beside them.
//!
//! RULE under test: **the wire form of a timestamp member is the member's own, read off the
//! shape its target names: a member targeting `DateTimestamp`, which the model marks
//! `@timestampFormat("date-time")`, is an RFC 3339 / ISO-8601 UTC STRING, while a member
//! targeting the prelude `smithy.api#Timestamp` keeps restJson1's default epoch-seconds
//! NUMBER — in either form at most millisecond resolution, and identical on a list entry and
//! on the read of the same resource, because the form belongs to the member and not to the
//! operation.**
//!
//! Why it matters: a client decoding a date-time member expects a string, so a number there
//! makes a strict SDK deserializer fail or coerce; and a client parsing an epoch-seconds
//! number into a millisecond-resolution instant cannot hold a sub-millisecond remainder, so
//! equality and ordering against a value it round-tripped drift.
//!
//! The restJson1 codec decides the rendering per member from the MEMBER SCHEMA's own format
//! (`vendor/smithy-schema-server/src/json.rs`, `write_timestamp`), falling back to the
//! protocol default when the schema reports none, so the two tests below check the rule at
//! both ends: the member schemas every policy-plane shape reports an instant through, and the
//! bytes two of this service's listings put on the wire.
//!
//! The rows differ along what the rule generalises over: the shape and the operation a
//! timestamp is reported on (a create, a read, a list entry), the wire form the member's
//! target names, how many resources the listing walks and how many pages it takes, and
//! whether the instant is the one a create wrote or the one a later change moved.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::Schema;
use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    GetPolicyEngineSummaryOutput, GetPolicyGenerationOutput, GetPolicyGenerationSummaryOutput,
    GetPolicySummaryOutput, PolicyEngineSummary, PolicyGeneration, PolicyGenerationSummary,
    PolicySummary, StartPolicyGenerationOutput,
};
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// The most fractional digits either wire form carries: millisecond resolution.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// How long a row waits for a transition the clock owes a resource. Generous: the CONDITION
/// is polled, never timed, so a loaded host only takes more turns of the loop.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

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

/// Send one request and require that it succeeded: a row says nothing about a wire form the
/// service never produced.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Value {
    let answer = send(router, method, uri, body).await;
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?}: {method} {uri} must succeed, got {} ({})",
        answer.status,
        answer.body
    );
    answer.body
}

/// The member at `pointer`, or `Value::Null` when the body carries none.
fn at(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer).cloned().unwrap_or(Value::Null)
}

fn text(body: &Value, pointer: &str) -> String {
    at(body, pointer).as_str().unwrap_or_default().to_string()
}

/// Assert one `DateTimestamp` member's wire form: a JSON STRING that parses as an RFC 3339
/// date-time, renders back to the very same text, names a real instant and carries at most
/// millisecond resolution.
///
/// Parsed and re-rendered rather than matched against a literal: the instant comes from this
/// process's clock, so what is under test is the JSON type and the lexical form.
fn assert_date_time(case: &str, member: &str, value: &Value) {
    assert!(
        !value.is_number(),
        "case {case:?}: {member} targets DateTimestamp (@timestampFormat date-time), so it must \
         be an RFC 3339 string and never an epoch-seconds number, got {value:?}"
    );
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an RFC 3339 date-time string, got {value:?}")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}), got {rendered:?}")
    });
    let again = parsed
        .fmt(Format::DateTime)
        .unwrap_or_else(|error| panic!("case {case:?}: {member} does not re-render ({error})"));
    assert_eq!(
        again, rendered,
        "case {case:?}: {member} must already be in the canonical date-time form, got \
         {rendered:?} against {again:?}"
    );
    assert!(
        parsed.secs() > 0,
        "case {case:?}: {member} must name a real instant, got {rendered:?}"
    );
    assert!(
        fractional_digits(rendered) <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: {member} carries at most millisecond resolution, so at most \
         {MAX_FRACTIONAL_DIGITS} fractional digits, got {rendered:?}"
    );
}

/// Assert one plain-`Timestamp` member's wire form: an epoch-seconds JSON NUMBER naming a real
/// instant, with at most millisecond resolution.
///
/// The digits are counted off the number's own shortest round-tripping rendering, which is
/// what a client reads.
fn assert_epoch_seconds(case: &str, member: &str, value: &Value) {
    let seconds = value.as_f64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} targets smithy.api#Timestamp with no @timestampFormat, so it \
             is an epoch-seconds number, got {value:?}"
        )
    });
    assert!(
        seconds > 0.0,
        "case {case:?}: {member} must name a real instant, got {seconds}"
    );
    let rendered = value.to_string();
    assert!(
        fractional_digits(&rendered) <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: {member} carries at most millisecond resolution, so at most \
         {MAX_FRACTIONAL_DIGITS} fractional digits, got {rendered}"
    );
}

/// The fractional-second digits a rendering carries: the digits after the decimal point, in an
/// epoch-seconds number and in the seconds field of an RFC 3339 date-time alike (the latter's
/// zone designator ends them).
fn fractional_digits(rendered: &str) -> usize {
    rendered
        .split_once('.')
        .map_or(0, |(_, tail)| tail.chars().take_while(char::is_ascii_digit).count())
}

/// Look again until the policy reports `ACTIVE`, which is what a caller polling the status
/// member does. The deadline only catches a policy that never settles at all.
async fn poll_until_policy_active(
    router: &MultiServiceRouter,
    case: &str,
    engine_id: &str,
    policy_id: &str,
) {
    let started = Instant::now();
    loop {
        let read = send(
            router,
            "GET",
            &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
            None,
        )
        .await;
        if read.status == 200 && text(&read.body, "/status") == "ACTIVE" {
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the policy never reached ACTIVE, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the memory reports `ACTIVE`.
async fn poll_until_memory_active(router: &MultiServiceRouter, case: &str, memory_id: &str) {
    let started = Instant::now();
    loop {
        let read = send(router, "GET", &format!("/memories/{memory_id}/details"), None).await;
        if read.status == 200 && text(&read.body, "/memory/status") == "ACTIVE" {
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the memory never reached ACTIVE, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A Cedar definition constraining its resource position, which a policy of this plane has to
/// do.
fn cedar_definition(action: &str) -> Value {
    json!({"cedar": {"statement": format!(
        "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
    )}})
}

/// Every member schema this service reports a policy-plane instant through carries the format
/// the model names for that member, so the codec renders the member's own wire form.
///
/// The rows are every structure of the policy plane that carries a `DateTimestamp` member,
/// the summary shapes the metadata-only reads and listings project a resource onto included —
/// shapes the recorded divergence never exercised. Source for each member's target and
/// format: `smithy_query(query="shape",shape="PolicySummary,PolicyEngineSummary,
/// PolicyGenerationSummary,PolicyGeneration")` and `smithy_query(query="operation",
/// operation="GetPolicySummary,GetPolicyEngineSummary,GetPolicyGenerationSummary,
/// GetPolicyGeneration,StartPolicyGeneration")`.
#[test]
fn every_policy_plane_instant_is_reported_through_a_date_time_member_schema() {
    let date_time_members: Vec<(&str, &Schema)> = vec![
        ("PolicySummary$createdAt", &PolicySummary::M_CREATED_AT),
        ("PolicySummary$updatedAt", &PolicySummary::M_UPDATED_AT),
        (
            "GetPolicySummaryResponse$createdAt",
            &GetPolicySummaryOutput::M_CREATED_AT,
        ),
        (
            "GetPolicySummaryResponse$updatedAt",
            &GetPolicySummaryOutput::M_UPDATED_AT,
        ),
        (
            "PolicyEngineSummary$createdAt",
            &PolicyEngineSummary::M_CREATED_AT,
        ),
        (
            "PolicyEngineSummary$updatedAt",
            &PolicyEngineSummary::M_UPDATED_AT,
        ),
        (
            "GetPolicyEngineSummaryResponse$createdAt",
            &GetPolicyEngineSummaryOutput::M_CREATED_AT,
        ),
        (
            "GetPolicyEngineSummaryResponse$updatedAt",
            &GetPolicyEngineSummaryOutput::M_UPDATED_AT,
        ),
        ("PolicyGeneration$createdAt", &PolicyGeneration::M_CREATED_AT),
        ("PolicyGeneration$updatedAt", &PolicyGeneration::M_UPDATED_AT),
        (
            "PolicyGenerationSummary$createdAt",
            &PolicyGenerationSummary::M_CREATED_AT,
        ),
        (
            "PolicyGenerationSummary$updatedAt",
            &PolicyGenerationSummary::M_UPDATED_AT,
        ),
        (
            "GetPolicyGenerationResponse$createdAt",
            &GetPolicyGenerationOutput::M_CREATED_AT,
        ),
        (
            "GetPolicyGenerationResponse$updatedAt",
            &GetPolicyGenerationOutput::M_UPDATED_AT,
        ),
        (
            "GetPolicyGenerationSummaryResponse$createdAt",
            &GetPolicyGenerationSummaryOutput::M_CREATED_AT,
        ),
        (
            "GetPolicyGenerationSummaryResponse$updatedAt",
            &GetPolicyGenerationSummaryOutput::M_UPDATED_AT,
        ),
        (
            "StartPolicyGenerationResponse$createdAt",
            &StartPolicyGenerationOutput::M_CREATED_AT,
        ),
        (
            "StartPolicyGenerationResponse$updatedAt",
            &StartPolicyGenerationOutput::M_UPDATED_AT,
        ),
    ];
    for (case, schema) in date_time_members {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            matches!(format, Some(TimestampFormat::DateTime)),
            "case {case:?}: the member schema must carry @timestampFormat(date-time), got \
             {format:?}"
        );
    }

    // The control: a member the model annotates no format for must carry none, so nothing
    // above put a format where the model names one for no member.
    for (case, schema) in [
        ("PolicySummary$policyArn", &PolicySummary::M_POLICY_ARN),
        ("PolicySummary$status", &PolicySummary::M_STATUS),
        (
            "PolicyEngineSummary$policyEngineId",
            &PolicyEngineSummary::M_POLICY_ENGINE_ID,
        ),
        (
            "PolicyGenerationSummary$findings",
            &PolicyGenerationSummary::M_FINDINGS,
        ),
    ] {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            format.is_none(),
            "case {case:?}: the model annotates no format for this member, got {format:?}"
        );
    }
}

/// End to end: each entry of a PAGED listing renders its instants in the member's own form —
/// the policy plane's `DateTimestamp` members as RFC 3339 strings, a memory summary's plain
/// `Timestamp` members as epoch-seconds numbers — and reports exactly what the read of the
/// same resource reports, before and after a change has moved `updatedAt`.
#[tokio::test]
async fn a_paged_listing_renders_each_entrys_instants_in_the_members_own_form() {
    let router = router();
    let engine_id = text(
        &ok(
            &router,
            "the engine the policies live in",
            "POST",
            "/policy-engines",
            Some(&json!({"name": "Wire_engine"})),
        )
        .await,
        "/policyEngineId",
    );

    // Two policies, so a `maxResults` of one makes the listing take two pages and every row
    // below is an entry of a page rather than of a single-element one.
    let mut policy_ids = Vec::new();
    for name in ["Wire_first", "Wire_second"] {
        let created = ok(
            &router,
            name,
            "POST",
            &format!("/policy-engines/{engine_id}/policies"),
            Some(&json!({"name": name, "definition": cedar_definition("invokeTool")})),
        )
        .await;
        for member in ["createdAt", "updatedAt"] {
            assert_date_time(
                name,
                &format!("CreatePolicy/{member}"),
                &at(&created, &format!("/{member}")),
            );
        }
        policy_ids.push(text(&created, "/policyId"));
    }

    // A change moves `updatedAt`, so the rows cover an instant a create wrote and one a later
    // modification wrote.
    let changed = policy_ids[0].clone();
    poll_until_policy_active(&router, "the changed policy", &engine_id, &changed).await;
    ok(
        &router,
        "the change that moves updatedAt",
        "PATCH",
        &format!("/policy-engines/{engine_id}/policies/{changed}"),
        Some(&json!({"description": {"optionalValue": "changed"}})),
    )
    .await;
    poll_until_policy_active(&router, "the changed policy", &engine_id, &changed).await;

    // (case, page size) — the whole engine in one page, and one entry per page.
    for (case, page_size) in [("a single page", 10), ("one entry per page", 1)] {
        let mut seen = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let query = match next_token.as_deref() {
                None => format!("?maxResults={page_size}"),
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
            };
            let page = ok(
                &router,
                case,
                "GET",
                &format!("/policy-engines/{engine_id}/policies{query}"),
                None,
            )
            .await;
            let entries = at(&page, "/policies");
            let entries = entries
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: ListPolicies reports an array, {page}"));
            for entry in entries {
                let policy_id = text(entry, "/policyId");
                let read = ok(
                    &router,
                    case,
                    "GET",
                    &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
                    None,
                )
                .await;
                for member in ["createdAt", "updatedAt"] {
                    let entry_value = at(entry, &format!("/{member}"));
                    assert_date_time(
                        case,
                        &format!("ListPolicies/Policy/{member}"),
                        &entry_value,
                    );
                    assert_eq!(
                        entry_value,
                        at(&read, &format!("/{member}")),
                        "case {case:?}: the entry's {member} is the read's, got {entry} beside \
                         {read}"
                    );
                }
                seen.push(policy_id);
            }
            next_token = at(&page, "/nextToken").as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        seen.sort();
        let mut expected = policy_ids.clone();
        expected.sort();
        assert_eq!(
            seen, expected,
            "case {case:?}: the walk reports every policy exactly once"
        );
    }

    // The same rule, the other wire form: `MemorySummary`'s instants target the prelude
    // `smithy.api#Timestamp` with no `@timestampFormat`
    // (`smithy_query(query="shape",shape="MemorySummary")`), so they stay epoch-seconds
    // numbers — on the listing's entry as on the read.
    let memory_id = text(
        &ok(
            &router,
            "the listed memory",
            "POST",
            "/memories/create",
            Some(&json!({"name": "WireMemory", "eventExpiryDuration": 30})),
        )
        .await,
        "/memory/id",
    );
    poll_until_memory_active(&router, "the listed memory", &memory_id).await;
    ok(
        &router,
        "the change that moves the memory's updatedAt",
        "PUT",
        &format!("/memories/{memory_id}/update"),
        Some(&json!({"description": "changed"})),
    )
    .await;

    let listed = ok(
        &router,
        "the listed memory",
        "POST",
        "/memories/",
        Some(&json!({"maxResults": 100})),
    )
    .await;
    let entries = at(&listed, "/memories");
    let entry = entries
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| text(entry, "/id") == memory_id)
        .cloned()
        .unwrap_or_else(|| panic!("the listing reports the memory it created, got {listed}"));
    let read = ok(
        &router,
        "the listed memory",
        "GET",
        &format!("/memories/{memory_id}/details"),
        None,
    )
    .await;
    for member in ["createdAt", "updatedAt"] {
        let entry_value = at(&entry, &format!("/{member}"));
        assert_epoch_seconds(
            "the listed memory",
            &format!("ListMemories/MemorySummary/{member}"),
            &entry_value,
        );
        assert_eq!(
            entry_value,
            at(&read, &format!("/memory/{member}")),
            "case \"the listed memory\": the summary's {member} is the read's, got {entry} beside \
             {read}"
        );
    }
}
