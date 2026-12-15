// SPDX-License-Identifier: CC0-1.0

//! How the POLICY backend of this control plane WORDS a request that breaks a modelled input
//! constraint, end to end over HTTP.
//!
//! `bedrock-agentcore-control` is one endpoint in front of several AgentCore services, one
//! per resource family, and they do not word a constraint refusal alike
//! (`tests/all/validation_message_rendering.rs` covers the counted clause most families
//! state, `tests/all/capacity_provider_refusal_wording.rs` the uncounted pointer clause one
//! of them states). The policy families — every operation whose modelled `@http` URI starts
//! `/policy-engines` or `/policy-engine-summaries` — state the third form, and every row
//! below asserts the SAME rule over a set of operations, members, constraint classes and
//! request locations rather than over the one request a report happened to cite:
//!
//! * the envelope keeps the violation COUNT and follows it with a full stop;
//! * the offending member is addressed as the JSON pointer that names it in the request —
//!   `/`-separated, at whatever depth, whether the value travelled in the query, in a path
//!   label or in the body;
//! * no value of the caller's is quoted; a `@length` violation states the LENGTH that check
//!   counted in front of the member — the characters the REQUEST's own value held, whatever
//!   its size and whether or not the model marks the member `@sensitive` — and every other
//!   class states nothing of the value;
//! * a `@range` or `@length` violation states the WINDOW the model declares, naming BOTH
//!   bounds, rather than the single bound the value fell outside;
//! * a `@pattern` violation publishes the expression exactly as the model spells it, the `^`
//!   and `$` included — where every other backend of this endpoint drops them;
//! * the refusal is keyed by the FIELD, not by the broken rule: a member outside both its
//!   length window and its grammar is ONE clause and one entry, stating the first rule the
//!   walk reported at it, while two different members are still two of each;
//! * the body carries `fieldList`, one entry per clause, naming the member under `path` with
//!   the same pointer its clause does and restating that clause as its own `message`.
//!
//! Sources for every member and bound asserted here: `smithy_query(query="operation",
//! operation="ListPolicyEngines,ListPolicyEngineSummaries,ListPolicySummaries,\
//! GetPolicySummary,GetPolicyEngineSummary,UpdatePolicyEngine,CreatePolicyEngine,\
//! CreatePolicy,ListBrowsers")` — `MaxResults` `@range(1, 100)`, `ResourceId`
//! `@length(12, 59)` with `@pattern("^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$")`,
//! `PolicyEngineName` / `PolicyName` `@length(1, 48)` with
//! `@pattern("^[A-Za-z][A-Za-z0-9_]*$")` — and `smithy_query(query="shape",
//! shape="UpdatedDescription")` for `description.optionalValue` (`Description`
//! `@length(1, 4096)`).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// `MaxResults`' modelled `@range`, as the window a clause states.
const PAGE_SIZE_WINDOW: &str = "Member must be between 1 and 100, inclusive";

/// `ResourceId`'s modelled `@length`, as the window a clause states.
const RESOURCE_ID_WINDOW: &str = "Member must have length between 12 and 59, inclusive";

/// `Description`'s modelled `@length`, as the window a clause states.
const DESCRIPTION_WINDOW: &str = "Member must have length between 1 and 4096, inclusive";

/// `PolicyEngineName` / `PolicyName`'s modelled `@length`, as the window a clause states.
const NAME_WINDOW: &str = "Member must have length between 1 and 48, inclusive";

/// `PolicyEngineName` / `PolicyName`'s modelled `@pattern`, quoted exactly as the model spells
/// it — the way this backend publishes an expression, anchors and all.
const NAME_PATTERN: &str =
    "Member must satisfy regular expression pattern: ^[A-Za-z][A-Za-z0-9_]*$";

/// `ResourceId`'s modelled `@pattern`, quoted the same way ([`NAME_PATTERN`]).
const RESOURCE_ID_PATTERN: &str =
    "Member must satisfy regular expression pattern: ^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$";

/// `ResourceId`'s `@length` maximum, so a row can send one character past it.
const RESOURCE_ID_MAX: usize = 59;

/// `PolicyEngineName`'s `@length` maximum, so a row can send one character past it.
const NAME_MAX: usize = 48;

/// `Description`'s `@length` maximum, so a row can send a value past it.
const DESCRIPTION_MAX: usize = 4096;

/// How far past `Description`'s maximum the longest row sends, so one row is far past the
/// ceiling a clause quotes a value up to rather than a character over the model's.
const FAR_PAST_DESCRIPTION_MAX: usize = 10_000;

/// An identifier inside `ResourceId`'s `@length` and `@pattern`, for the resources a row
/// addresses while breaking a constraint somewhere else.
const VALID_ID: &str = "Engine-abcdefghij";

/// A Cedar statement inside `Statement`'s `@length(35, 10000)`, so a row refused for its
/// `name` carries a `definition` the model accepts.
const VALID_STATEMENT: &str = "permit(principal, action, resource);";

/// An identifier inside `ResourceId`'s `@length` window that its `@pattern` does not admit —
/// ten trailing characters of the wrong case — so the refusal states the grammar alone.
const MISGRAMMARED_ID: &str = "Engine-ABCDEFGHIJ";

/// An identifier BELOW `ResourceId`'s `@length` minimum, which its `@pattern` cannot admit
/// either: no value shorter than the window's floor matches an expression whose own shortest
/// match is that floor.
const SHORT_ID: &str = "Engine-abc";

/// An identifier one character past `ResourceId`'s `@length` maximum that still satisfies its
/// `@pattern`, so the refusal states ONE clause: the name, a `-`, and ten trailing characters
/// of the class the expression ends with.
fn over_long_id() -> String {
    let name = "P".repeat(RESOURCE_ID_MAX + 1 - "-abcdefghij".len());
    format!("{name}-abcdefghij")
}

/// A resource name one character past its `@length` maximum that still satisfies its
/// `@pattern`.
fn over_long_name() -> String {
    format!("E{}", "x".repeat(NAME_MAX))
}

/// One router over one engine, whose calls are signed as a principal the access decision
/// allows ([`crate::authorized_signing_identity`]): every row reads the clause the policy
/// backend words, including the rows addressing a resource by an identifier no resource can
/// carry, which the published credential alone is refused for
/// (`unnameable_identifier_authorization.rs`).
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::authorized_signing_identity::given_authorized_caller(&engine);
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service: what the router routes on, and the
/// identity it names.
fn authorization() -> String {
    let key = crate::authorized_signing_identity::AUTHORIZED_KEY_ID;
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the status, the `x-amzn-errortype` header and the parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The `message` the body states.
    fn message(&self) -> String {
        self.body
            .pointer("/message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `fieldList` entries the body carries, as `(path, message)` pairs in order, or
    /// `None` when it carries no list at all.
    fn field_list(&self) -> Option<Vec<(String, String)>> {
        Some(
            self.body
                .get("fieldList")?
                .as_array()?
                .iter()
                .map(|entry| {
                    let text = |member: &str| {
                        entry
                            .get(member)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    (text("path"), text("message"))
                })
                .collect(),
        )
    }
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
        body: parsed,
    }
}

/// One refused request: how it is sent, and the one clause the policy backend answers with.
struct Row {
    /// What this row is a case of, named in every assertion it makes.
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The JSON pointer the clause addresses the offending member by.
    pointer: &'static str,
    /// The length a `@length` check counted, or `None` for every other class.
    length: Option<usize>,
    /// The requirement the clause states.
    requirement: &'static str,
}

impl Row {
    /// The whole clause this row's refusal states, which is both the body of its `message`
    /// and the `message` of its one `fieldList` entry.
    fn clause(&self) -> String {
        let subject = match self.length {
            Some(length) => format!("Value with length {length} "),
            None => "Value ".to_string(),
        };
        format!(
            "{subject}at '{}' failed to satisfy constraint: {}",
            self.pointer, self.requirement
        )
    }
}

/// Assert the status and the error code every constraint refusal of this service carries.
fn assert_refused(answer: &Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (400, "ValidationException"),
        "case {case:?}: a value outside its modelled constraint is refused 400 \
         ValidationException, got {} {:?} with {}",
        answer.status,
        answer.error_type,
        answer.body
    );
}

/// RULE: a constraint violation anywhere in the policy families is stated as the counted
/// pointer clause that backend words — no value of the caller's, the member as a JSON
/// pointer, a `@length`'s counted length, the whole modelled window — and the body carries
/// the matching `fieldList` entry.
#[tokio::test]
async fn a_refused_policy_request_states_the_counted_pointer_clause_and_its_field_list() {
    let over_long_id = over_long_id();
    let over_long_name = over_long_name();
    let rows = vec![
        Row {
            case: "a page size below its minimum, in the query of a top-level listing",
            method: "GET",
            uri: "/policy-engines?maxResults=0".to_string(),
            body: None,
            pointer: "/maxResults",
            length: None,
            requirement: PAGE_SIZE_WINDOW,
        },
        Row {
            case: "a page size past its maximum, in the other family",
            method: "GET",
            uri: "/policy-engine-summaries?maxResults=101".to_string(),
            body: None,
            pointer: "/maxResults",
            length: None,
            requirement: PAGE_SIZE_WINDOW,
        },
        Row {
            case: "a page size past its maximum, in a nested listing of the first family",
            method: "GET",
            uri: format!("/policy-engines/{VALID_ID}/policy-summaries?maxResults=101"),
            body: None,
            pointer: "/maxResults",
            length: None,
            requirement: PAGE_SIZE_WINDOW,
        },
        Row {
            case: "an identifier past its length maximum, in a path label",
            method: "GET",
            uri: format!("/policy-engines/{VALID_ID}/policy-summaries/{over_long_id}"),
            body: None,
            pointer: "/policyId",
            length: Some(RESOURCE_ID_MAX + 1),
            requirement: RESOURCE_ID_WINDOW,
        },
        Row {
            case: "an identifier past its length maximum, in a path label of the other family",
            method: "GET",
            uri: format!("/policy-engine-summaries/{over_long_id}"),
            body: None,
            pointer: "/policyEngineId",
            length: Some(RESOURCE_ID_MAX + 1),
            requirement: RESOURCE_ID_WINDOW,
        },
        Row {
            case: "an empty description, nested in the body of an update",
            method: "PATCH",
            uri: format!("/policy-engines/{VALID_ID}"),
            body: Some(json!({"description": {"optionalValue": ""}})),
            pointer: "/description/optionalValue",
            length: Some(0),
            requirement: DESCRIPTION_WINDOW,
        },
        Row {
            case: "a description one character past its maximum, which no clause quotes",
            method: "PATCH",
            uri: format!("/policy-engines/{VALID_ID}"),
            body: Some(json!({
                "description": {"optionalValue": "d".repeat(DESCRIPTION_MAX + 1)}
            })),
            pointer: "/description/optionalValue",
            length: Some(DESCRIPTION_MAX + 1),
            requirement: DESCRIPTION_WINDOW,
        },
        Row {
            case: "a description far past its maximum: the length is the value's, not a cap",
            method: "PATCH",
            uri: format!("/policy-engines/{VALID_ID}"),
            body: Some(json!({
                "description": {"optionalValue": "d".repeat(FAR_PAST_DESCRIPTION_MAX)}
            })),
            pointer: "/description/optionalValue",
            length: Some(FAR_PAST_DESCRIPTION_MAX),
            requirement: DESCRIPTION_WINDOW,
        },
        Row {
            case: "an over-long description whose characters outnumber neither its bytes",
            method: "PATCH",
            uri: format!("/policy-engines/{VALID_ID}"),
            body: Some(json!({
                "description": {"optionalValue": "\u{e9}".repeat(DESCRIPTION_MAX + 1)}
            })),
            pointer: "/description/optionalValue",
            length: Some(DESCRIPTION_MAX + 1),
            requirement: DESCRIPTION_WINDOW,
        },
        Row {
            case: "a name past its length maximum, in the body of a create",
            method: "POST",
            uri: "/policy-engines".to_string(),
            body: Some(json!({"name": over_long_name.clone()})),
            pointer: "/name",
            length: Some(NAME_MAX + 1),
            requirement: NAME_WINDOW,
        },
        Row {
            case: "a name outside its pattern, which states no length",
            method: "POST",
            uri: format!("/policy-engines/{VALID_ID}/policies"),
            body: Some(json!({
                "name": "9Policy",
                "definition": {"cedar": {"statement": VALID_STATEMENT}}
            })),
            pointer: "/name",
            length: None,
            requirement: NAME_PATTERN,
        },
        Row {
            case: "an identifier outside its pattern, in a path label",
            method: "GET",
            uri: format!("/policy-engine-summaries/{MISGRAMMARED_ID}"),
            body: None,
            pointer: "/policyEngineId",
            length: None,
            requirement: RESOURCE_ID_PATTERN,
        },
        Row {
            case: "an identifier outside its pattern, in a path label of the other family",
            method: "GET",
            uri: format!("/policy-engines/{VALID_ID}/policy-summaries/{MISGRAMMARED_ID}"),
            body: None,
            pointer: "/policyId",
            length: None,
            requirement: RESOURCE_ID_PATTERN,
        },
        Row {
            case: "an identifier outside its pattern, in a path label of a mutation",
            method: "PATCH",
            uri: format!("/policy-engines/{MISGRAMMARED_ID}"),
            body: Some(json!({"description": {"optionalValue": "a description"}})),
            pointer: "/policyEngineId",
            length: None,
            requirement: RESOURCE_ID_PATTERN,
        },
        Row {
            // Below the window's floor, so the GRAMMAR cannot admit it either: the refusal is
            // keyed by the field, and the first rule the walk reported at it is the window.
            case: "an identifier below its length minimum, which its pattern also rejects",
            method: "GET",
            uri: format!("/policy-engine-summaries/{SHORT_ID}"),
            body: None,
            pointer: "/policyEngineId",
            length: Some(SHORT_ID.len()),
            requirement: RESOURCE_ID_WINDOW,
        },
    ];

    let router = router();
    for row in rows {
        let case = row.case;
        let answer = send(&router, row.method, &row.uri, row.body.as_ref()).await;
        assert_refused(&answer, case);
        let clause = row.clause();
        let expected = format!("1 validation error detected. {clause}");
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        assert!(
            !answer.message().contains("Value '")
                && !answer.message().contains("validation error detected:"),
            "case {case:?}: this form quotes no value and ends its count with a full stop, got \
             {:?}",
            answer.message()
        );
        let fields = answer
            .field_list()
            .unwrap_or_else(|| panic!("case {case:?}: fieldList is required, got {}", answer.body));
        assert_eq!(
            fields,
            vec![(row.pointer.to_string(), clause)],
            "case {case:?}: one broken rule is one entry naming the member under its pointer, \
             got {fields:?}"
        );
    }
}

/// RULE: several broken rules are several clauses — counted in the envelope, joined the way
/// the framework joins them, and listed one per entry in the same order.
#[tokio::test]
async fn a_refusal_of_two_members_counts_the_clauses_and_lists_each_one() {
    let router = router();
    let over_long_id = over_long_id();
    let answer = send(
        &router,
        "PATCH",
        &format!("/policy-engines/{over_long_id}"),
        Some(&json!({"description": {"optionalValue": ""}})),
    )
    .await;
    let case = "an over-long identifier and an empty description in one request";
    assert_refused(&answer, case);
    let message = answer.message();
    let counted = message
        .strip_prefix("2 validation errors detected. ")
        .unwrap_or_else(|| {
            panic!("case {case:?}: two broken rules are counted in the envelope, got {message:?}")
        });
    let clauses: Vec<&str> = counted.split("; ").collect();
    let expected = [
        format!(
            "Value with length {} at '/policyEngineId' failed to satisfy constraint: \
             {RESOURCE_ID_WINDOW}",
            RESOURCE_ID_MAX + 1
        ),
        format!(
            "Value with length 0 at '/description/optionalValue' failed to satisfy constraint: \
             {DESCRIPTION_WINDOW}"
        ),
    ];
    for one in &expected {
        assert!(
            clauses.contains(&one.as_str()),
            "case {case:?}: expected a clause {one:?} among {clauses:?}"
        );
    }
    let fields = answer
        .field_list()
        .unwrap_or_else(|| panic!("case {case:?}: fieldList is required, got {}", answer.body));
    let listed: Vec<&str> = fields.iter().map(|(_, message)| message.as_str()).collect();
    assert_eq!(
        listed, clauses,
        "case {case:?}: the entries restate the clauses in the order the message states them, \
         got {fields:?} against {clauses:?}"
    );
    for (path, message) in &fields {
        assert!(
            message.contains(&format!("at '{path}'")),
            "case {case:?}: every entry names the member its own clause is about, got \
             {fields:?}"
        );
    }
}

/// RULE: the form is the serving BACKEND's, read off the operation's own `@http` URI — so the
/// same `maxResults` violation on an operation of another family keeps that family's counted,
/// value-quoting clause and carries no `fieldList` at all.
#[tokio::test]
async fn another_family_keeps_the_clause_its_own_backend_states() {
    let router = router();
    let case = "a page size below its minimum on a browser listing";
    let answer = send(&router, "POST", "/browsers?maxResults=0", Some(&json!({}))).await;
    assert_refused(&answer, case);
    let expected = "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
                    constraint: Member must have value greater than or equal to 1";
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
    assert_eq!(
        answer.field_list(),
        None,
        "case {case:?}: only the policy backend's refusal carries a field list, got {}",
        answer.body
    );
}
