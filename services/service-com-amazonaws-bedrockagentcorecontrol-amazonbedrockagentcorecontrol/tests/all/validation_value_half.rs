// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of this control plane's constraint clauses, end to end over HTTP.
//!
//! `tests/all/validation_message_rendering.rs` is the suite for WHICH clauses a refusal
//! states — the envelope, the member path, the requirement — and this one is for the half
//! that states what the member HELD. Four rules of `src/service/validation.rs`, each
//! asserted over a SET of operations, members and constraint classes rather than over the
//! one request a report happened to cite:
//!
//! 1. A `@SENSITIVE` MEMBER'S VALUE IS NEVER QUOTED. The validating walk withholds it as it
//!    records the violation and nothing puts it back, so the clause states the member and the
//!    requirement alone — in a family that quotes every other member's value, whatever class
//!    of constraint the value broke (rule 5).
//! 2. EVERY OTHER MEMBER OF THOSE SAME OPERATIONS still has its value quoted, so what decides
//!    is the model's `@sensitive`, not the operation or the constraint.
//! 3. THE AGENT INSIGHT STORE FAMILY states no value at all, like the other value-less
//!    families (`VALUE_LESS_FAMILIES`), whatever the member and wherever it travelled.
//! 4. A CLAUSE ABOUT A COLLECTION QUOTES THE COLLECTION the request carried, element for
//!    element — a list of STRUCTURES printed over the members each shape declares, with an
//!    unset one as `null`, a map as its entries and a `double` with its fractional part —
//!    rather than the size the framework counted (rule 11).
//! 5. A VALUE PAST THE SHARED QUOTING CEILING is still quoted WHOLE, with no elision marker
//!    of any kind, up to the ceiling this service states from its model.
//! 6. THE `@PATTERN` EXPRESSION a clause names is the one this endpoint PUBLISHES for the
//!    kind of value the member holds, which for a kind the shipped model spells another way
//!    is an expression of its own (rule 3, `published_patterns`).
//!
//! Sources: `smithy_query(query="operation", operation="CreateBrowser,CreateCodeInterpreter,\
//! CreateGatewayTarget,UpdateGateway,BatchPutGatewayRateLimits,PutResourcePolicy,\
//! ListAgentInsightStores,UpdateAgentInsightStore")` for every route, member, constraint and
//! `@sensitive` marker asserted, and `smithy_query(query="shape", shape="BatchPutLimitEntry,\
//! LimitEntry,RateConfig,Dimensions,DimensionKeys,Period,ResourcePolicyBody,KmsKeyArn,\
//! KmsKeyId")` for the shapes the rendered-collection and published-expression rows expect.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// A `gatewayIdentifier` inside `GatewayIdentifier`'s `@pattern`
/// `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`, for the rows whose offending member is somewhere
/// else. No gateway is created under it: the centralized constraint walk answers ahead of
/// every handler, so what the row reads is the clause and not a lookup.
const VALID_GATEWAY_ID: &str = "probegateway-abcdefghij";

/// An `agentInsightStoreId` inside `AgentInsightStoreId`'s `@pattern` `^[a-z0-9-]+$`.
const VALID_STORE_ID: &str = "probe-store";

/// A `RoleArn` inside its `@pattern`, for the gateway rows that must carry one.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/ProbeGatewayRole";

/// A `clientToken` inside `ClientToken`'s 33..256 `@length` and its `@pattern`.
const VALID_CLIENT_TOKEN: &str = "probe-client-token-0123456789abcdef";

/// One answer: the status, the `x-amzn-errortype` header and the `message` the body carries.
struct Answer {
    status: u16,
    error_type: String,
    message: String,
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::authorized_signing_identity::given_authorized_caller(&engine);
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, signed as the principal the access
/// decision this endpoint takes ahead of validation allows — so every row reads the clause
/// the OPERATION words.
fn authorization() -> String {
    let key = crate::authorized_signing_identity::AUTHORIZED_KEY_ID;
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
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
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    Answer {
        status: response.status().as_u16(),
        error_type,
        message: parsed
            .pointer("/message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    }
}

/// Assert the status and the error code every constraint refusal of this service carries.
fn assert_refused(answer: &Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, "ValidationException"),
        "case {case:?}: a value outside its modelled constraint is refused 400 \
         ValidationException, got {} {:?} with {:?}",
        answer.status,
        answer.error_type,
        answer.message
    );
}

/// One refused request and the clause the service must answer with.
struct Row {
    /// What this row is a case of, named in every assertion it makes.
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The member path the clause names.
    member: &'static str,
    /// The requirement the clause states.
    requirement: String,
    /// What the request put in that member.
    submitted: String,
}

/// `@pattern` as a requirement reads, from the expression WITHOUT its whole-value anchors.
fn pattern_requirement(modelled: &str) -> String {
    let unanchored = modelled
        .strip_prefix('^')
        .and_then(|rest| rest.strip_suffix('$'))
        .expect("every modelled pattern below is anchored at both ends");
    format!("Member must satisfy regular expression pattern: {unanchored}")
}

/// A `CreateGatewayTarget` body with every `@required` member of the operation inside its
/// constraints, so a row observes the one member it is about.
fn gateway_target_body(extra: Value) -> Value {
    let mut body = json!({
        "targetConfiguration": {"mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}}},
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member] = value.clone();
    }
    body
}

/// An `UpdateGateway` body with every `@required` member inside its constraints.
fn gateway_body(extra: Value) -> Value {
    let mut body = json!({
        "name": "probe-gateway",
        "roleArn": ROLE_ARN,
        "authorizerType": "AWS_IAM",
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member] = value.clone();
    }
    body
}

/// RULE 1: a member the model marks `@sensitive` has its value withheld from the clause, in
/// families that quote every other member's — whatever the operation, the member or the
/// class of constraint the value broke.
#[tokio::test]
async fn a_sensitive_members_clause_states_the_member_and_the_requirement_alone() {
    let router = router();
    // One past `Description`'s 4096 and one past `TargetDescription`/`GatewayDescription`'s
    // 200, which is what a caller matching the clause would otherwise read back.
    let over_4096 = "d".repeat(4097);
    let over_200 = "d".repeat(201);
    let rows = vec![
        Row {
            case: "CreateBrowser description, a @sensitive @length maximum",
            method: "PUT",
            uri: "/browsers".to_string(),
            body: Some(json!({
                "name": "probeBrowser",
                "networkConfiguration": {"networkMode": "PUBLIC"},
                "description": over_4096,
            })),
            member: "description",
            requirement: "Member must have length less than or equal to 4096".to_string(),
            submitted: over_4096.clone(),
        },
        Row {
            case: "CreateCodeInterpreter description, the same shape in another family",
            method: "PUT",
            uri: "/code-interpreters".to_string(),
            body: Some(json!({
                "name": "probeInterpreter",
                "networkConfiguration": {"networkMode": "SANDBOX"},
                "description": over_4096,
            })),
            member: "description",
            requirement: "Member must have length less than or equal to 4096".to_string(),
            submitted: over_4096.clone(),
        },
        Row {
            case: "CreateGatewayTarget description, a shorter bound in a third family",
            method: "POST",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/targets/"),
            body: Some(gateway_target_body(json!({"description": over_200}))),
            member: "description",
            requirement: "Member must have length less than or equal to 200".to_string(),
            submitted: over_200.clone(),
        },
        Row {
            case: "UpdateGateway description, the parent resource's own member",
            method: "PUT",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/"),
            body: Some(gateway_body(json!({"description": over_200}))),
            member: "description",
            requirement: "Member must have length less than or equal to 200".to_string(),
            submitted: over_200.clone(),
        },
        Row {
            // Not a @length: what is withheld is decided by the MEMBER's `@sensitive`, not
            // by the class of constraint it broke.
            case: "CreateGatewayTarget name, a @sensitive @pattern",
            method: "POST",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/targets/"),
            body: Some(gateway_target_body(json!({"name": "bad target name!"}))),
            member: "name",
            requirement: pattern_requirement("^([0-9a-zA-Z][-]?){1,100}$"),
            submitted: "bad target name!".to_string(),
        },
        Row {
            // The other bound of the same member: a @length MINIMUM is withheld too.
            case: "CreateBrowser description, a @sensitive @length minimum",
            method: "PUT",
            uri: "/browsers".to_string(),
            body: Some(json!({
                "name": "probeBrowser",
                "networkConfiguration": {"networkMode": "PUBLIC"},
                "description": "",
            })),
            member: "description",
            requirement: "Member must have length greater than or equal to 1".to_string(),
            submitted: String::new(),
        },
    ];

    assert_eq!(
        (over_4096.len(), over_200.len()),
        (4097, 201),
        "case \"the over-long descriptions\": each row sends one character past its modelled \
         bound, got {} and {}",
        over_4096.len(),
        over_200.len()
    );

    for row in rows {
        let case = row.case;
        let answer = send(&router, row.method, &row.uri, row.body.as_ref()).await;
        assert_refused(&answer, case);
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: {}",
            row.member, row.requirement
        );
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
        if !row.submitted.is_empty() {
            assert!(
                !answer.message.contains(&row.submitted),
                "case {case:?}: a @sensitive member's value is never quoted, yet the clause \
                 carries it"
            );
        }
        assert!(
            !answer.message.contains("bytes]"),
            "case {case:?}: no clause carries an elision marker, got {:?}",
            answer.message
        );
    }
}

/// RULE 2: every member of those same operations the model does NOT mark `@sensitive` has
/// its value quoted, so the model's marker decides and not the operation.
#[tokio::test]
async fn every_other_member_of_those_operations_still_quotes_its_value() {
    let router = router();
    let rows = vec![
        Row {
            case: "CreateBrowser name, beside a @sensitive description",
            method: "PUT",
            uri: "/browsers".to_string(),
            body: Some(json!({
                "name": "9browser",
                "networkConfiguration": {"networkMode": "PUBLIC"},
            })),
            member: "name",
            requirement: pattern_requirement("^[a-zA-Z][a-zA-Z0-9_]{0,47}$"),
            submitted: "9browser".to_string(),
        },
        Row {
            case: "CreateCodeInterpreter name, the same member in another family",
            method: "PUT",
            uri: "/code-interpreters".to_string(),
            body: Some(json!({
                "name": "9interpreter",
                "networkConfiguration": {"networkMode": "SANDBOX"},
            })),
            member: "name",
            requirement: pattern_requirement("^[a-zA-Z][a-zA-Z0-9_]{0,47}$"),
            submitted: "9interpreter".to_string(),
        },
        Row {
            case: "CreateGatewayTarget clientToken, a @length minimum on a plain member",
            method: "POST",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/targets/"),
            body: Some(gateway_target_body(json!({"clientToken": "too-short"}))),
            member: "clientToken",
            requirement: "Member must have length greater than or equal to 33".to_string(),
            submitted: "too-short".to_string(),
        },
        Row {
            case: "UpdateGateway name, a plain member of a @sensitive member's own operation",
            method: "PUT",
            uri: format!("/gateways/{VALID_GATEWAY_ID}/"),
            body: Some(gateway_body(json!({"name": "bad gateway name!"}))),
            member: "name",
            requirement: pattern_requirement("^([0-9a-zA-Z][-]?){1,48}$"),
            submitted: "bad gateway name!".to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let answer = send(&router, row.method, &row.uri, row.body.as_ref()).await;
        assert_refused(&answer, case);
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.submitted, row.member, row.requirement
        );
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
    }
}

/// RULE 3: the agent insight store family states the member and the requirement alone,
/// whatever the member, the constraint class or where in the request the value travelled.
#[tokio::test]
async fn the_agent_insight_store_family_states_no_value() {
    let router = router();
    let rows = vec![
        Row {
            case: "ListAgentInsightStores maxResults, a query member's @range maximum",
            method: "POST",
            uri: "/agent-insight-stores?maxResults=101".to_string(),
            body: Some(json!({})),
            member: "maxResults",
            requirement: "Member must have value less than or equal to 100".to_string(),
            submitted: "101".to_string(),
        },
        Row {
            case: "ListAgentInsightStores maxResults, the other bound of the same member",
            method: "POST",
            uri: "/agent-insight-stores?maxResults=0".to_string(),
            body: Some(json!({})),
            member: "maxResults",
            requirement: "Member must have value greater than or equal to 1".to_string(),
            submitted: "0".to_string(),
        },
        Row {
            case: "UpdateAgentInsightStore enablementStatus, a body member's enum set",
            method: "PUT",
            uri: format!("/agent-insight-stores/{VALID_STORE_ID}"),
            body: Some(json!({"enablementStatus": "PAUSED"})),
            member: "enablementStatus",
            requirement: "Member must satisfy enum value set: [ENABLED, DISABLED]".to_string(),
            submitted: "PAUSED".to_string(),
        },
        Row {
            case: "UpdateAgentInsightStore agentInsightStoreId, a URI label's @pattern",
            method: "PUT",
            uri: "/agent-insight-stores/BADSTORE".to_string(),
            body: Some(json!({"enablementStatus": "ENABLED"})),
            member: "agentInsightStoreId",
            requirement: pattern_requirement("^[a-z0-9-]+$"),
            submitted: "BADSTORE".to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let answer = send(&router, row.method, &row.uri, row.body.as_ref()).await;
        assert_refused(&answer, case);
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: {}",
            row.member, row.requirement
        );
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
        assert!(
            !answer.message.contains(&row.submitted),
            "case {case:?}: this family's clause quotes no value, yet {:?} carries the \
             submitted {:?}",
            answer.message,
            row.submitted
        );
    }
}

/// One `BatchPutLimitEntry` of the batch rows, as the request sends it.
fn rate_limit_entry(dimension_value: &str) -> Value {
    json!({
        "dimensionKeys": ["toolName"],
        "entries": [{
            "dimensions": {"toolName": dimension_value},
            "requests": [{"rate": 10.0, "period": "minute"}],
        }],
    })
}

/// The same entry as a clause RENDERS it: every member `BatchPutLimitEntry`, `LimitEntry`
/// and `RateConfig` declare, in declaration order, with an unset one as `null`, the
/// `dimensions` map as its entries and the `double` rate with its fractional part.
fn rendered_rate_limit_entry(dimension_value: &str) -> String {
    format!(
        "BatchPutLimitEntry(rateLimitId=null, description=null, dimensionKeys=[toolName], \
         entries=[LimitEntry(dimensions={{toolName={dimension_value}}}, \
         requests=[RateConfig(rate=10.0, period=minute)], tokens=null, connections=null)])"
    )
}

/// RULE 4: a clause about a COLLECTION quotes the collection the request carried rather than
/// the size the framework counted — a list of structures element for element.
#[tokio::test]
async fn a_collections_clause_quotes_the_collection_the_request_carried() {
    let router = router();
    // One past `BatchPutLimitEntries`' 50, which is the case a caller reading the clause has
    // to be able to find its offending entries in.
    let past_the_maximum: Vec<String> = (0..51).map(|at| format!("tool{at}")).collect();
    let submitted: Vec<Value> = past_the_maximum
        .iter()
        .map(|value| rate_limit_entry(value))
        .collect();
    let rendered: Vec<String> = past_the_maximum
        .iter()
        .map(|value| rendered_rate_limit_entry(value))
        .collect();
    // (case, the list the request sends, the value the clause quotes, the requirement)
    let rows: [(&str, Value, String, &str); 2] = [
        (
            "51 entries, one past the list's @length maximum",
            json!(submitted),
            format!("[{}]", rendered.join(", ")),
            "Member must have length less than or equal to 50",
        ),
        (
            "an empty list, one below its @length minimum",
            json!([]),
            "[]".to_string(),
            "Member must have length greater than or equal to 1",
        ),
    ];

    for (case, list, quoted, requirement) in rows {
        let answer = send(
            &router,
            "PUT",
            &format!("/gateways/{VALID_GATEWAY_ID}/rate-limits/batch"),
            Some(&json!({"clientToken": VALID_CLIENT_TOKEN, "rateLimits": list})),
        )
        .await;
        assert_refused(&answer, case);
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at 'rateLimits' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
        assert!(
            !answer.message.contains(" items"),
            "case {case:?}: a clause quotes the collection, never the size the walk counted, \
             got {:?}",
            answer.message
        );
    }
}

/// RULE 5: a value past the shared quoting ceiling is still quoted WHOLE, with no elision
/// marker — up to the ceiling this service states from its model.
#[tokio::test]
async fn a_value_past_the_shared_ceiling_is_quoted_whole() {
    let router = router();
    // One past `ResourcePolicyBody`'s 20480 — far past the 16 KiB a clause quotes by
    // default — and one past `BedrockAgentcoreResourceArn`'s 1011, which is past the
    // 256-byte prefix the framework's own walk stores.
    let over_the_document_bound = "p".repeat(20_481);
    let resource_arn = "arn:aws:bedrock-agentcore:us-east-1:000000000000:browser/";
    let over_the_arn_bound = format!("{resource_arn}{}", "a".repeat(1012 - resource_arn.len()));
    // (case, the ARN the path addresses, the policy the body carries, the member, the
    //  value the clause quotes, the requirement)
    let rows: [(&str, &str, &str, &str, &str); 2] = [
        (
            "a policy document one character past its @length maximum",
            resource_arn,
            over_the_document_bound.as_str(),
            "policy",
            "Member must have length less than or equal to 20480",
        ),
        (
            "a resource ARN one character past its @length maximum",
            over_the_arn_bound.as_str(),
            "{\"Version\":\"2012-10-17\"}",
            "resourceArn",
            "Member must have length less than or equal to 1011",
        ),
    ];

    for (case, arn, policy, member, requirement) in rows {
        let quoted = if member == "policy" { policy } else { arn };
        let answer = send(
            &router,
            "PUT",
            &format!("/resourcepolicy/{}", arn.replace(':', "%3A").replace('/', "%2F")),
            Some(&json!({"policy": policy})),
        )
        .await;
        assert_refused(&answer, case);
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected a clause quoting the whole {} characters, got {:?}",
            quoted.len(),
            answer.message
        );
        assert!(
            !answer.message.contains("bytes]"),
            "case {case:?}: no clause carries an elision marker, got {:?}",
            answer.message
        );
    }
}

/// RULE 6: the `@pattern` expression a clause names for a KMS key ARN is the one this
/// endpoint publishes, not the one this snapshot of the model spells.
#[tokio::test]
async fn a_pattern_clause_names_the_published_expression() {
    let router = router();
    let case = "UpdateAgentInsightStore encryptionConfiguration.kmsKeyArn";
    let answer = send(
        &router,
        "PUT",
        &format!("/agent-insight-stores/{VALID_STORE_ID}"),
        Some(&json!({
            "encryptionConfiguration": {
                "mode": "CUSTOMER_MANAGED_KMS",
                "kmsKeyArn": "not-a-key-arn",
            }
        })),
    )
    .await;
    assert_refused(&answer, case);
    let expected = format!(
        "1 validation error detected: Value at 'encryptionConfiguration.kmsKeyArn' failed to \
         satisfy constraint: {}",
        pattern_requirement(r"^arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$")
    );
    assert_eq!(
        answer.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message
    );
    assert!(
        !answer.message.contains("(|-cn|-us-gov)"),
        "case {case:?}: the published expression is named, never this snapshot's own \
         spelling, got {:?}",
        answer.message
    );
}
