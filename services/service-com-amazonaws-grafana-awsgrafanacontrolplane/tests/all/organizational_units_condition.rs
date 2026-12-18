// SPDX-License-Identifier: CC0-1.0

//! WHICH workspace records `ORGANIZATION` account access can reach the store on, end to end
//! over HTTP, through EVERY writer of such a record.
//!
//! THE RULE UNDER TEST: "If you specify `ORGANIZATION`, you must specify which organizational
//! units the workspace can access in the `workspaceOrganizationalUnits` parameter"
//! (`smithy_query(query="doc",shape="UpdateWorkspaceRequest",member="accountAccessType")`,
//! worded the same on `CreateWorkspaceRequest$accountAccessType`). The condition is on the
//! RECORD rather than on the call that writes it, so every writer judges the pair against the
//! access type and the units its own request leaves behind — the ones it carries, or the ones
//! an earlier call stored — refuses a request whose record the condition rules out with 400
//! `ValidationException` naming the member at fault, and writes nothing. Both writers reach
//! that judgement through ONE construction, so the two answers are the same byte for byte.
//!
//! The tables span what the rule generalises over: WHICH writer is called (the create that
//! mints the record and the update that patches one), WHERE the deciding values come from
//! (this request's members or what an earlier call stored), the WAY the units are missing
//! (member absent, member empty) and the number of units a served record carries (one, and
//! several).
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    organizational_units_required, service_state,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host every request here names; its first label is the route key this
/// service claims.
const HOST: &str = "grafana.us-east-1.amazonaws.com";

/// `AccountAccessType`'s two values, its whole value set
/// (`smithy_query(query="shape",shape="AccountAccessType")`), spelled out here rather than
/// imported so a wrong value in the implementation fails this suite.
const ORGANIZATION: &str = "ORGANIZATION";
const CURRENT_ACCOUNT: &str = "CURRENT_ACCOUNT";

/// The members the pair under test is carried in, as the wire spells them: a REQUEST names
/// the units `workspaceOrganizationalUnits`, while the `WorkspaceDescription` a read answers
/// with reports them as `organizationalUnits`
/// (`smithy_query(query="shape",shape="WorkspaceDescription")`).
const ACCESS_MEMBER: &str = "accountAccessType";
const UNITS_MEMBER: &str = "workspaceOrganizationalUnits";
const REPORTED_UNITS_MEMBER: &str = "organizationalUnits";

/// The modelled refusal of a member value, the status its `@httpError` publishes, and the
/// `ValidationExceptionReason` this service classifies a member failure with.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// `WorkspaceStatus$ACTIVE`: the settled status a change to a workspace is accepted in.
const ACTIVE: &str = "ACTIVE";

/// Organizational unit ids for the records a case writes: `OrganizationalUnitList` holds
/// plain strings (`smithy_query(query="shape",shape="OrganizationalUnitList")`).
const FIRST_UNIT: &str = "ou-1234-abcdefgh";
const SECOND_UNIT: &str = "ou-1234-ijklmnop";
const THIRD_UNIT: &str = "ou-5678-qrstuvwx";

/// How long a case waits for the clock to settle a workspace before giving up. Generous:
/// what it waits for is a CONDITION a later read reports, never a span of time.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a case looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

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

async fn create(emulator: &Emulator, request: Value) -> Answer {
    call(emulator, "POST", "/workspaces", Some(request)).await
}

async fn update(emulator: &Emulator, id: &str, request: Value) -> Answer {
    call(emulator, "PUT", &format!("/workspaces/{id}"), Some(request)).await
}

async fn describe(emulator: &Emulator, id: &str) -> Answer {
    call(emulator, "GET", &format!("/workspaces/{id}"), None).await
}

/// A create carrying every member the model makes required, plus the members `extra` adds.
fn create_request(extra: Value) -> Value {
    let mut request = json!({
        ACCESS_MEMBER: CURRENT_ACCOUNT,
        "permissionType": "SERVICE_MANAGED",
        "authenticationProviders": ["AWS_SSO"],
    });
    let (Some(members), Some(additions)) = (request.as_object_mut(), extra.as_object()) else {
        panic!("a create request and its additions are both JSON objects");
    };
    for (member, value) in additions {
        members.insert(member.clone(), value.clone());
    }
    request
}

/// The organizational units a reported `WorkspaceDescription` carries, as a list: a record
/// holding none reports an empty list or no member at all, which are the same record.
fn reported_units(workspace: &Value) -> Vec<String> {
    workspace[REPORTED_UNITS_MEMBER]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// What the store holds: each workspace's id with the pair under test, as persisted.
fn stored(emulator: &Emulator) -> Vec<(String, String, Vec<String>)> {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .iter()
        .map(|(id, workspace)| {
            (
                id.clone(),
                workspace.account_access_type.clone(),
                workspace.organizational_units.clone(),
            )
        })
        .collect()
}

/// Look again until `id` reports `ACTIVE`.
///
/// A create and an update are both ACCEPTED, not finished, and a change to a workspace whose
/// own previous change is still in flight is a conflict — so a case about something else lets
/// the record settle first. The loop waits for the CONDITION a read reports, never for a span
/// of time.
async fn settled(emulator: &Emulator, id: &str) {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = describe(emulator, id).await;
        if described.body["workspace"]["status"].as_str() == Some(ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "workspace {id} never reached {ACTIVE}, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a workspace, wait until it is settled, and answer its id.
async fn active_workspace(emulator: &Emulator, request: Value) -> String {
    let created = create(emulator, request).await;
    assert_eq!(
        created.status, 202,
        "the fixture create must be accepted, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["workspace"]["id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "the fixture create must answer a workspace id: {:?}",
                created.body
            )
        })
        .to_string();
    settled(emulator, &id).await;
    id
}

/// THE RULE, asserted on one refusal: 400 `ValidationException`, classified as a member
/// failure, stating the condition and naming the member at fault in `fieldList`.
fn assert_refuses_the_units_member(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, VALIDATION_STATUS,
        "case {case:?}: expected HTTP {VALIDATION_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.reason(),
        FIELD_VALIDATION_FAILED,
        "case {case:?}: expected reason {FIELD_VALIDATION_FAILED}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        format!(
            "{UNITS_MEMBER} must name at least one organizational unit when \
             {ACCESS_MEMBER} is {ORGANIZATION}"
        ),
        "case {case:?}: expected the condition's own sentence, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.field_list(),
        vec![(
            UNITS_MEMBER.to_string(),
            format!("required when {ACCESS_MEMBER} is {ORGANIZATION}"),
        )],
        "case {case:?}: the field list must name {UNITS_MEMBER}, got {:?}",
        answer.body
    );
}

/// RULE, from the refusing side: a request that would leave a workspace with `ORGANIZATION`
/// account access and no organizational unit is refused, whichever writer is called and
/// whichever of the pair the request itself carries, and writes nothing.
#[tokio::test]
async fn a_record_with_organization_access_and_no_units_is_refused_by_every_writer() {
    let emulator = emulator();

    // Two settled fixtures the update cases patch: one whose stored access type is
    // CURRENT_ACCOUNT and holds no unit, and one that is already an ORGANIZATION workspace
    // holding units. Both are created once, and every case below is refused, so neither
    // record moves.
    let current_account = active_workspace(&emulator, create_request(json!({}))).await;
    let organization = active_workspace(
        &emulator,
        create_request(json!({
            ACCESS_MEMBER: ORGANIZATION,
            UNITS_MEMBER: [FIRST_UNIT],
        })),
    )
    .await;
    let held = stored(&emulator);

    // (case, the writer's answer)
    let refusals: Vec<(&str, Answer)> = vec![
        (
            "the create names ORGANIZATION and carries no units member",
            create(&emulator, create_request(json!({ACCESS_MEMBER: ORGANIZATION}))).await,
        ),
        (
            "the create names ORGANIZATION and carries an empty units member",
            create(
                &emulator,
                create_request(json!({ACCESS_MEMBER: ORGANIZATION, UNITS_MEMBER: []})),
            )
            .await,
        ),
        (
            "the update switches a workspace holding no units to ORGANIZATION",
            update(
                &emulator,
                &current_account,
                json!({ACCESS_MEMBER: ORGANIZATION}),
            )
            .await,
        ),
        (
            "the update switches to ORGANIZATION and empties the units in one request",
            update(
                &emulator,
                &current_account,
                json!({ACCESS_MEMBER: ORGANIZATION, UNITS_MEMBER: []}),
            )
            .await,
        ),
        (
            "the update empties the units of a stored ORGANIZATION workspace",
            update(&emulator, &organization, json!({UNITS_MEMBER: []})).await,
        ),
        (
            "the update re-states ORGANIZATION while emptying the units",
            update(
                &emulator,
                &organization,
                json!({ACCESS_MEMBER: ORGANIZATION, UNITS_MEMBER: []}),
            )
            .await,
        ),
    ];

    for (case, answer) in &refusals {
        assert_refuses_the_units_member(case, answer);
        assert_eq!(
            stored(&emulator),
            held,
            "case {case:?}: a refused request writes nothing"
        );
    }

    // ONE construction: every writer answers the same refusal, byte for byte.
    let (first_case, first) = &refusals[0];
    for (case, answer) in &refusals[1..] {
        assert_eq!(
            (answer.status, &answer.body),
            (first.status, &first.body),
            "case {case:?}: every writer answers the refusal case {first_case:?} answers, got \
             {} with {:?}",
            answer.status,
            answer.body
        );
    }
}

/// RULE, from the accepting side: a request that leaves the pair satisfied is served by every
/// writer — whether the units arrive with the access type, were stored by an earlier call, or
/// are not needed at all — and the units it leaves behind are reported back.
#[tokio::test]
async fn a_record_whose_units_satisfy_the_condition_is_served_by_every_writer() {
    let emulator = emulator();

    // The create side: the access type that needs no unit, one unit, and several.
    for (case, request, expected) in [
        (
            "the create names CURRENT_ACCOUNT and no units",
            create_request(json!({})),
            Vec::new(),
        ),
        (
            "the create names ORGANIZATION and one unit",
            create_request(json!({ACCESS_MEMBER: ORGANIZATION, UNITS_MEMBER: [FIRST_UNIT]})),
            vec![FIRST_UNIT.to_string()],
        ),
        (
            "the create names ORGANIZATION and several units",
            create_request(json!({
                ACCESS_MEMBER: ORGANIZATION,
                UNITS_MEMBER: [FIRST_UNIT, SECOND_UNIT, THIRD_UNIT],
            })),
            vec![
                FIRST_UNIT.to_string(),
                SECOND_UNIT.to_string(),
                THIRD_UNIT.to_string(),
            ],
        ),
    ] {
        let created = create(&emulator, request).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202, got {} with {:?}",
            created.status, created.body
        );
        let id = created.body["workspace"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create answers a workspace id"))
            .to_string();
        let described = describe(&emulator, &id).await;
        assert_eq!(
            reported_units(&described.body["workspace"]),
            expected,
            "case {case:?}: the stored units must be reported back, got {:?}",
            described.body["workspace"][REPORTED_UNITS_MEMBER]
        );
    }

    // The update side, on one settled CURRENT_ACCOUNT workspace: the units may arrive with
    // the access type, and a later request may rely on the ones this one stored.
    let id = active_workspace(&emulator, create_request(json!({}))).await;
    for (case, request, expected) in [
        (
            "the update switches to ORGANIZATION and carries the units with it",
            json!({ACCESS_MEMBER: ORGANIZATION, UNITS_MEMBER: [FIRST_UNIT, SECOND_UNIT]}),
            vec![FIRST_UNIT.to_string(), SECOND_UNIT.to_string()],
        ),
        (
            "the update re-states ORGANIZATION and relies on the stored units",
            json!({ACCESS_MEMBER: ORGANIZATION}),
            vec![FIRST_UNIT.to_string(), SECOND_UNIT.to_string()],
        ),
        (
            "the update replaces the units of an ORGANIZATION workspace",
            json!({UNITS_MEMBER: [THIRD_UNIT]}),
            vec![THIRD_UNIT.to_string()],
        ),
        (
            "the update moves back to CURRENT_ACCOUNT and empties the units",
            json!({ACCESS_MEMBER: CURRENT_ACCOUNT, UNITS_MEMBER: []}),
            Vec::new(),
        ),
    ] {
        let updated = update(&emulator, &id, request).await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: expected HTTP 202, got {} with {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            reported_units(&updated.body["workspace"]),
            expected,
            "case {case:?}: the update reports the units it leaves behind, got {:?}",
            updated.body["workspace"][REPORTED_UNITS_MEMBER]
        );
        settled(&emulator, &id).await;
        let described = describe(&emulator, &id).await;
        assert_eq!(
            reported_units(&described.body["workspace"]),
            expected,
            "case {case:?}: the stored units must be reported back, got {:?}",
            described.body["workspace"][REPORTED_UNITS_MEMBER]
        );
    }
}

/// RULE: the judgement itself is ONE construction — the condition the two writers call it
/// with holds of the pair the record carries, and nothing else.
#[test]
fn the_shared_judgement_decides_on_the_pair_alone() {
    // (case, the access type the record ends up with, its units, whether it is refused)
    for (case, access, units, refused) in [
        ("ORGANIZATION with no unit", ORGANIZATION, Vec::new(), true),
        (
            "ORGANIZATION with one unit",
            ORGANIZATION,
            vec![FIRST_UNIT.to_string()],
            false,
        ),
        (
            "ORGANIZATION with several units",
            ORGANIZATION,
            vec![FIRST_UNIT.to_string(), SECOND_UNIT.to_string()],
            false,
        ),
        ("CURRENT_ACCOUNT with no unit", CURRENT_ACCOUNT, Vec::new(), false),
        (
            "CURRENT_ACCOUNT with units",
            CURRENT_ACCOUNT,
            vec![FIRST_UNIT.to_string()],
            false,
        ),
    ] {
        let judgement = organizational_units_required(access, &units);
        assert_eq!(
            judgement.is_some(),
            refused,
            "case {case:?}: expected refused={refused}, got {:?}",
            judgement.map(|refusal| refusal.message)
        );
    }
}
