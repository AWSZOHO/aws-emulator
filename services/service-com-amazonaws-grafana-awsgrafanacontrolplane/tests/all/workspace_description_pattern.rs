// SPDX-License-Identifier: CC0-1.0

//! WHICH `workspaceDescription` values `CreateWorkspace` will hold on a workspace, end to
//! end over HTTP.
//!
//! RULE: a form this model states only in a member's DOCUMENTATION is enforced by the
//! handler that reads it, because the request boundary has no trait to check — so the
//! description `CreateWorkspace` stores must satisfy the form
//! `CreateWorkspaceRequest$workspaceDescription` documents (letters, separators, numbers and
//! punctuation, up to the member's modelled length), and a create carrying a value inside
//! that length but outside the form is refused with the modelled `ValidationException`
//! (HTTP 400, `reason` `FIELD_VALIDATION_FAILED`, a `fieldList` naming the member the value
//! arrived in) with NO workspace minted, while every value of the form is stored and
//! reported back by `DescribeWorkspace` and `ListWorkspaces`.
//!
//! The rows differ along what the rule generalises over: WHICH of the four admitted Unicode
//! categories a character comes from and which script it is written in; which category a
//! refused character comes from (currency, maths, modifier and other symbols, and controls);
//! WHERE in the value the refused character sits; and the size of the value — the empty
//! description, both published `Description` length bounds and one character past the
//! maximum, which is the request validator's to refuse rather than this form's.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    service_state, WORKSPACE_DESCRIPTION_PATTERN,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host every request here names; its first label is the route key this
/// service claims.
const HOST: &str = "grafana.us-east-1.amazonaws.com";

/// The member a `CreateWorkspace` request carries the description in.
const MEMBER: &str = "workspaceDescription";

/// The form `CreateWorkspaceRequest$workspaceDescription` documents, written out here
/// independently of the crate so a form the handler widens or narrows fails this suite.
/// Source: `smithy_query(query="doc", shape="CreateWorkspaceRequest",
/// member="workspaceDescription")` — "Pattern: `^[\p{L}\p{Z}\p{N}\p{P}]{0,2048}$`".
const DOCUMENTED_FORM: &str = r"^[\p{L}\p{Z}\p{N}\p{P}]{0,2048}$";

/// `Description`'s published length bounds, which the request boundary enforces by itself.
/// Source: `smithy_query(query="shape", shape="Description")` — `length: {min: 0, max:
/// 2048}`.
const DESCRIPTION_MIN_LEN: usize = 0;
const DESCRIPTION_MAX_LEN: usize = 2048;

/// The modelled code and `reason` this service refuses a member value with, and the code its
/// request validator refuses a BODY outside the model's own constraints with.
const VALIDATION: &str = "ValidationException";
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";
const BAD_REQUEST: &str = "BadRequestException";

/// The emulator under test: the router a client talks to, beside the one shared engine its
/// handlers write through, so a case can read the stored records back as persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise the service, not SigV4: the requests carry no signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    fn reason(&self) -> &str {
        self.body["reason"].as_str().unwrap_or_default()
    }

    /// The `(name, message)` pairs of the refusal's `fieldList`.
    fn field_list(&self) -> Vec<(String, String)> {
        self.body["fieldList"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| {
                        (
                            field["name"].as_str().unwrap_or_default().to_string(),
                            field["message"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

async fn call(emulator: &Emulator, method: &str, path: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|document| serde_json::to_vec(&document).expect("serialize the request body"))
        .unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {path} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A `CreateWorkspace` carrying `description`, with every member the model makes required.
async fn create(emulator: &Emulator, description: &str) -> Answer {
    call(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
            MEMBER: description,
        })),
    )
    .await
}

async fn describe(emulator: &Emulator, workspace_id: &str) -> Answer {
    call(
        emulator,
        "GET",
        &format!("/workspaces/{workspace_id}"),
        None,
    )
    .await
}

/// The descriptions the shared store holds, keyed by workspace id, as persisted.
fn stored(emulator: &Emulator) -> Vec<(String, Option<String>)> {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .iter()
        .map(|(id, workspace)| (id.clone(), workspace.description.clone()))
        .collect()
}

/// (case, the description) — values OF the documented form, one per admitted Unicode
/// category and script. Source for the categories: the member's documented pattern
/// `^[\p{L}\p{Z}\p{N}\p{P}]{0,2048}$` — letter (`L`), separator (`Z`), number (`N`) and
/// punctuation (`P`).
fn descriptions_of_the_documented_form() -> Vec<(&'static str, String)> {
    vec![
        ("the empty description", String::new()),
        ("ASCII letters", "Observability".to_string()),
        ("letters and a separator", "production dashboards".to_string()),
        ("letters with diacritics", "métriques de production".to_string()),
        ("a non-Latin script", "Παραγωγή".to_string()),
        ("an ideographic script", "本番環境のダッシュボード".to_string()),
        ("decimal numbers", "fleet 42 of 1000".to_string()),
        ("a number outside the ASCII digits", "team ٤٢".to_string()),
        ("a numeric letterform", "tier Ⅷ".to_string()),
        // Every one of these is punctuation rather than a symbol: `-` is a dash, `_` a
        // connector, `(` and `)` brackets, and `.,:;!?'"/\&#@%*` are all "other
        // punctuation".
        (
            "ASCII punctuation",
            r#"cost-centre: finance; "shared", (east/west) \ 100% #1 @all &more!?'*"#.to_string(),
        ),
        ("quotation punctuation", "«производство» — «staging»".to_string()),
        (
            "an ideographic separator and punctuation",
            "本番\u{3000}環境。".to_string(),
        ),
        (
            "the published minimum length",
            "a".repeat(DESCRIPTION_MIN_LEN),
        ),
        (
            "the published maximum length",
            "d".repeat(DESCRIPTION_MAX_LEN),
        ),
        (
            "the published maximum length of separators",
            " ".repeat(DESCRIPTION_MAX_LEN),
        ),
    ]
}

/// (case, the description) — values INSIDE `Description`'s published length and OUTSIDE the
/// documented form: one per Unicode category the four admitted ones leave out, and one per
/// position the offending character can sit in. Source for the categories each row names:
/// the pattern admits only `L`, `Z`, `N` and `P`, so currency (`Sc`), maths (`Sm`), modifier
/// (`Sk`) and other (`So`) symbols and control characters (`Cc`) are all outside it.
fn descriptions_outside_the_documented_form() -> Vec<(&'static str, String)> {
    vec![
        ("a currency symbol", "cost: $5".to_string()),
        ("a non-ASCII currency symbol", "cost: €5".to_string()),
        ("a maths symbol", "a + b".to_string()),
        ("an equals sign", "tier = gold".to_string()),
        ("angle brackets, both maths symbols", "<staging>".to_string()),
        ("a vertical bar", "east|west".to_string()),
        ("a modifier symbol", "caret ^ roof".to_string()),
        ("a tilde", "about ~ ten".to_string()),
        ("a grave accent", "the `main` fleet".to_string()),
        ("an other symbol", "healthy ☑ fleet".to_string()),
        ("a pictograph", "production 🚀".to_string()),
        ("a tab, a control character", "east\twest".to_string()),
        ("a newline, a control character", "east\nwest".to_string()),
        ("a NUL, a control character", "east\u{0}west".to_string()),
        ("a unit separator control character", "east\u{1f}".to_string()),
        ("only an excluded character", "$".to_string()),
        ("the excluded character first", "+ one".to_string()),
        ("the excluded character last", "one +".to_string()),
        (
            "the excluded character on the published maximum length",
            format!("{}$", "d".repeat(DESCRIPTION_MAX_LEN - 1)),
        ),
        (
            "an excluded character in an otherwise admitted value",
            "cost: $5 + tax = 100%".to_string(),
        ),
    ]
}

/// RULE, from the accepting side: every description OF the documented form is stored and
/// reported back by the reads of the record.
#[tokio::test]
async fn a_description_of_the_documented_form_is_stored_and_reported() {
    let emulator = emulator();

    for (case, description) in descriptions_of_the_documented_form() {
        assert!(
            (DESCRIPTION_MIN_LEN..=DESCRIPTION_MAX_LEN).contains(&description.chars().count()),
            "case {case:?}: the row must sit inside the published length, got {} characters",
            description.chars().count()
        );

        let created = create(&emulator, &description).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["workspace"]["description"],
            json!(description),
            "case {case:?}: the create reports the description it was given, got {:?}",
            created.body["workspace"]["description"]
        );

        let workspace_id = created.body["workspace"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateWorkspace answers an id"))
            .to_string();
        let described = describe(&emulator, &workspace_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: the workspace must be readable back, got {} with {:?}",
            described.status, described.body
        );
        assert_eq!(
            described.body["workspace"]["description"],
            json!(description),
            "case {case:?}: DescribeWorkspace reports the stored description, got {:?}",
            described.body["workspace"]["description"]
        );

        let listed = call(&emulator, "GET", "/workspaces", None).await;
        assert!(
            listed.body["workspaces"]
                .as_array()
                .map(|summaries| summaries.iter().any(|summary| {
                    summary["id"] == json!(workspace_id)
                        && summary["description"] == json!(description)
                }))
                .unwrap_or_default(),
            "case {case:?}: ListWorkspaces reports the stored description, got {:?}",
            listed.body
        );
    }
}

/// RULE, from the refusing side: a description INSIDE the published length and outside the
/// documented form is refused with the modelled `ValidationException` — naming the member it
/// arrived in and quoting the form — and NO workspace is minted.
#[tokio::test]
async fn a_description_outside_the_documented_form_is_refused_and_mints_nothing() {
    let emulator = emulator();

    // A workspace to be left alone, so a refusal is told apart from an empty store.
    let kept = create(&emulator, "bootstrap demo").await;
    assert_eq!(
        kept.status, 202,
        "the workspace this suite keeps must be created, got {} with {:?}",
        kept.status, kept.body
    );
    let held = stored(&emulator);

    let expected_message = format!("The {MEMBER} should satisfy the pattern {DOCUMENTED_FORM}.");
    for (case, description) in descriptions_outside_the_documented_form() {
        assert!(
            (DESCRIPTION_MIN_LEN..=DESCRIPTION_MAX_LEN).contains(&description.chars().count()),
            "case {case:?}: the row must sit inside the published length, got {} characters",
            description.chars().count()
        );

        let refused = create(&emulator, &description).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION} for description {description:?}, got \
             {} with {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.reason(),
            FIELD_VALIDATION_FAILED,
            "case {case:?}: expected reason {FIELD_VALIDATION_FAILED}, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(),
            expected_message,
            "case {case:?}: expected the service's pattern sentence, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.field_list(),
            vec![(
                MEMBER.to_string(),
                format!("must satisfy the pattern {DOCUMENTED_FORM}"),
            )],
            "case {case:?}: the field list must name {MEMBER}, got {:?}",
            refused.body
        );
        assert_eq!(
            stored(&emulator),
            held,
            "case {case:?}: a refused create mints no workspace"
        );
    }

    // The refusal is a judgement about the description, not about the operation: the same
    // call with a description of the form is served.
    let served = create(&emulator, "cost centre: finance").await;
    assert_eq!(
        served.status, 202,
        "a description of the documented form is still served, got {} with {:?}",
        served.status, served.body
    );
}

/// RULE: the LENGTH `Description` publishes is the request validator's to enforce — a value
/// past it is refused as a body outside the model's own constraints, with that layer's code,
/// rather than by the handler's judgement about the form.
#[tokio::test]
async fn a_description_past_the_published_length_is_refused_by_the_request_validator() {
    let emulator = emulator();

    for (case, description) in [
        (
            "one character past the maximum",
            "d".repeat(DESCRIPTION_MAX_LEN + 1),
        ),
        (
            "far past the maximum",
            "d".repeat(4 * DESCRIPTION_MAX_LEN),
        ),
        (
            "past the maximum and outside the form as well",
            format!("{}$", "d".repeat(DESCRIPTION_MAX_LEN)),
        ),
    ] {
        let refused = create(&emulator, &description).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, BAD_REQUEST),
            "case {case:?}: expected HTTP 400 {BAD_REQUEST}, got {} with {:?}",
            refused.status,
            refused.body
        );
        assert!(
            stored(&emulator).is_empty(),
            "case {case:?}: a refused create mints no workspace, got {:?}",
            stored(&emulator)
        );
    }
}

/// RULE: the form the crate enforces is the form the model DOCUMENTS — one statement, which
/// is also the one every refusal quotes.
#[test]
fn the_enforced_form_is_the_documented_one() {
    assert_eq!(
        WORKSPACE_DESCRIPTION_PATTERN, DOCUMENTED_FORM,
        "the enforced form must be the one CreateWorkspaceRequest$workspaceDescription \
         documents, got {WORKSPACE_DESCRIPTION_PATTERN:?}"
    );
}
