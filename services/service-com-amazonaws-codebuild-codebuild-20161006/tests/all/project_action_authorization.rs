// SPDX-License-Identifier: CC0-1.0

//! Who may change a project, and what role a project may be left configured with — driven
//! end to end over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>`), with IAM and the token service mounted
//! beside CodeBuild on ONE engine, the way `core/router` assembles them.
//!
//! * [`every_project_action_is_authorized_on_the_project_it_addresses`] — a call that
//!   addresses ONE project is the action `codebuild:<OperationName>` on THAT project's ARN,
//!   so the identity-based policies in force on the calling principal decide it. The rows
//!   vary the statement in force (no grant for this service at all, a grant on the project
//!   the call names, a grant on a SIBLING project only, a wildcard over the account's
//!   projects, a wildcard over the service's actions, an explicit deny beside a full grant)
//!   and the operation (the update, the start and the delete).
//! * [`a_project_action_is_decided_before_the_project_is_resolved`] — IAM decides before the
//!   service resolves what the request names, so a caller holding no grant reads the same
//!   refusal whether or not that project exists.
//! * [`a_service_role_codebuild_cannot_assume_is_refused_and_the_project_keeps_its_role`] —
//!   the role a project RUNS AS has to be one CodeBuild could assume, judged wherever a
//!   request sets one, with the sentence the refusal carries following what IAM answered
//!   about the value.
//!
//! The identity is created and assumed through IAM's and the token service's OWN wire paths
//! (`CreateRole`, `PutRolePolicy`, `AssumeRole`), so the documents the decision reads are the
//! ones a client would have written, and the principal a refusal names is the one
//! `sts:GetCallerIdentity` reports for the session.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{create_project_body, REGION};

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodeBuild_20161006";

/// The access key id the account's own administrative calls present: neither IAM nor the
/// token service holds a record of it, so it resolves to the account's own published
/// credential, which no identity-based policy constrains.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The project every row addresses, and the SIBLING project a scoped statement names
/// instead — the two projects of one account a least-privilege policy tells apart.
const PROJECT: &str = "orders-build";
const SIBLING: &str = "payments-build";

/// A project name no call of this suite creates.
const ABSENT: &str = "never-created";

/// The role a project RUNS AS, which CodeBuild has to be able to assume.
const SERVICE_ROLE: &str = "codebuild-service-role";

/// A role of the same account whose trust policy names ANOTHER service, so CodeBuild could
/// never assume it, and one that names another account's principals only.
const FOREIGN_SERVICE_ROLE: &str = "ec2-only-role";
const ACCOUNT_ONLY_ROLE: &str = "account-only-role";

/// A role name IAM holds nothing under.
const UNHELD_ROLE: &str = "no-such-role";

/// The role the caller's policies are attached to, the session it is assumed under, and the
/// name of its inline policy.
const CALLER_ROLE: &str = "project-writer";
const SESSION_NAME: &str = "probe";
const POLICY_NAME: &str = "scoped";

/// The wire error code of an authorization refusal, as the AWS "Common Errors" table names
/// it, and the status this service answers one at.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// This service, IAM and the token service over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing is signed: the `Authorization` header carries only the credential scope,
    // which is where a service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The ARN of the project `name`, the form this service mints and reports as `Project$arn`.
fn project_arn(name: &str) -> String {
    format!(
        "arn:aws:codebuild:{REGION}:{}:project/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The ARN of the IAM role `name`.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::EMULATOR_ACCOUNT_ID)
}

/// A SigV4 credential scope naming `access_key_id` and `signing_name`, in [`REGION`].
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
    )
}

/// One call of this service, presented as signed by `access_key_id`.
async fn call_signed_by(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("codebuild.{REGION}.amazonaws.com"))
        .header("authorization", authorization(access_key_id, "codebuild"))
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One call the account's own credential makes, which must be served.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, answer) = call_signed_by(router, ACCOUNT_KEY, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} by the account's own credential: expected HTTP 200, got {status} with \
         {answer}"
    );
    answer
}

/// One value, percent-encoded for the form body an awsQuery call carries.
fn form_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// One awsQuery call against the service whose signing name is `signing_name`, as its status
/// and raw body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    parameters: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("authorization", authorization(ACCOUNT_KEY, signing_name))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the harness builds a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The text of the single `<tag>` element an awsQuery response carries.
fn xml_element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("<{tag}> is absent from {body}"));
    let rest = &body[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("<{tag}> is never closed in {body}"));
    rest[..end].to_string()
}

/// A trust policy admitting `principal` — all `CreateRole` asks of one.
fn trust_policy(principal: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": principal,
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Create the IAM role `name`, trusting `principal`.
async fn create_role(router: &MultiServiceRouter, name: &str, principal: Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(principal)),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreateRole {name} answered {status} {body}");
}

/// The role a project runs as, and the role the caller's policies hang on, which the ACCOUNT
/// assumes.
async fn create_roles(router: &MultiServiceRouter) {
    create_role(
        router,
        SERVICE_ROLE,
        json!({ "Service": "codebuild.amazonaws.com" }),
    )
    .await;
    create_role(
        router,
        CALLER_ROLE,
        json!({ "AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID) }),
    )
    .await;
}

/// Assume [`CALLER_ROLE`] through the token service, answering `(access key id, the principal
/// ARN the session speaks for)` — the identity a refusal names.
async fn assume_caller_role(router: &MultiServiceRouter) -> (String, String) {
    let (status, body) = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(CALLER_ROLE)),
            ("RoleSessionName", SESSION_NAME.to_string()),
        ],
    )
    .await;
    assert_eq!(status, 200, "AssumeRole answered {status} {body}");
    (
        xml_element(&body, "AccessKeyId"),
        xml_element(&body, "Arn"),
    )
}

/// Make `policy` the caller role's whole inline policy from now on.
async fn put_caller_policy(router: &MultiServiceRouter, case: &str, policy: &Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status} {body}"
    );
}

/// An identity-based document holding `statements`.
fn document(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One identity-based statement: `effect` on `action` over `resource`.
fn statement(effect: &str, action: &str, resource: &str) -> Value {
    json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// The wire error code of a failure body (`__type` on awsJson), without its namespace.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The sentence a failure body carries — the common-error envelope spells the member
/// `Message`, this service's own modelled errors `message`.
fn message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// What the policies in force make of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The call is served.
    Served,
    /// Nothing readable in force allowed it.
    NoGrant,
    /// An explicit deny in the caller's identity-based policy refused it.
    ExplicitDeny,
}

impl Outcome {
    /// The sentence this outcome carries for `principal` asking for `action` on `resource`,
    /// composed here rather than imported from the implementation.
    fn message(self, principal: &str, action: &str, resource: &str) -> String {
        let reason = match self {
            Self::Served => return String::new(),
            Self::NoGrant => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        };
        format!(
            "User: {principal} is not authorized to perform: {action} on resource: {resource} \
             {reason}"
        )
    }
}

/// Assert `answered` is exactly the refusal `outcome` states for `action` on `resource`.
fn assert_refused(
    case: &str,
    status: u16,
    answered: &Value,
    outcome: Outcome,
    principal: &str,
    action: &str,
    resource: &str,
) {
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected the call to be refused with {ACCESS_DENIED_STATUS}, got \
         {status} with {answered}"
    );
    let code = error_code(answered);
    assert_eq!(
        code, ACCESS_DENIED,
        "case {case:?}: expected the code {ACCESS_DENIED}, got {code:?} in {answered}"
    );
    let expected = outcome.message(principal, action, resource);
    let reported = message(answered);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {expected:?}, got {reported:?}"
    );
}

/// Which statement a row puts in force. The resource each one names is filled in per row, so
/// one description covers every operation the row is run for.
enum Statements {
    /// Grants naming ANOTHER service's actions only — the least-privilege role of a caller
    /// given log permissions and nothing else.
    LogsOnly,
    /// An `Allow` for the call's own action on the named resource.
    AllowOn(fn(&str) -> String),
    /// An `Allow` for every action of this service on the named resource.
    AllowEveryActionOn(fn(&str) -> String),
    /// An `Allow` for the call's own action on every resource, plus an explicit `Deny` for it
    /// on the project the call names.
    AllowAndDeny,
}

/// The ARN of the project that is NOT `addressed`, so a row can grant exactly the sibling of
/// whatever project the call names.
fn sibling_of(addressed: &str) -> String {
    project_arn(if addressed == PROJECT { SIBLING } else { PROJECT })
}

/// Every project of the account, as a policy spells that resource.
fn every_project(_addressed: &str) -> String {
    format!(
        "arn:aws:codebuild:{REGION}:{}:project/*",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The statements a row puts in force, given the project the CALL addresses and the action it
/// performs.
fn statements_of(statements: &Statements, addressed: &str, action: &str) -> Vec<Value> {
    match statements {
        Statements::LogsOnly => vec![statement("Allow", "logs:PutLogEvents", "*")],
        Statements::AllowOn(named) => vec![statement("Allow", action, &named(addressed))],
        Statements::AllowEveryActionOn(named) => {
            vec![statement("Allow", "codebuild:*", &named(addressed))]
        }
        Statements::AllowAndDeny => vec![
            statement("Allow", "codebuild:*", "*"),
            statement("Deny", action, &project_arn(addressed)),
        ],
    }
}

/// The rows every operation below is run for: what the rule generalises over — whether the
/// principal holds a grant for this service at all, whether the grant names the project the
/// call addresses or only its SIBLING, how widely the resource is spelled, whether the action
/// is the call's own or a wildcard, and an explicit deny.
fn rows() -> Vec<(&'static str, Statements, Outcome)> {
    vec![
        (
            "a role granting only another service",
            Statements::LogsOnly,
            Outcome::NoGrant,
        ),
        (
            "a grant for this call on the project it addresses",
            Statements::AllowOn(project_arn),
            Outcome::Served,
        ),
        (
            "a grant for this call on the SIBLING project only",
            Statements::AllowOn(sibling_of),
            Outcome::NoGrant,
        ),
        (
            "a grant for this call on every project of the account",
            Statements::AllowOn(every_project),
            Outcome::Served,
        ),
        (
            "a grant for every action of this service on the project",
            Statements::AllowEveryActionOn(project_arn),
            Outcome::Served,
        ),
        (
            "a grant for every action of this service on the SIBLING only",
            Statements::AllowEveryActionOn(sibling_of),
            Outcome::NoGrant,
        ),
        (
            "an explicit deny beside a full grant",
            Statements::AllowAndDeny,
            Outcome::ExplicitDeny,
        ),
    ]
}

/// Create the project `name`, running as the role this suite holds in IAM.
async fn create_project(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateProject",
        &create_project_body(name, json!({"serviceRole": role_arn(SERVICE_ROLE)})),
    )
    .await;
}

/// What `BatchGetProjects` reports for the project `name`, read by the account's own
/// credential — the project as it really stands after a row ran.
async fn read_project(router: &MultiServiceRouter, name: &str) -> Value {
    let answered = ok(router, "BatchGetProjects", &json!({"names": [name]})).await;
    answered["projects"][0].clone()
}

/// RULE: a call that addresses ONE project is the action `codebuild:<OperationName>` on THAT
/// project's ARN, so the identity-based policies in force on the calling principal decide it;
/// one no readable document allows is refused with `AccessDeniedException` naming the
/// principal, the action and the project, and changes nothing about the project.
#[tokio::test]
async fn every_project_action_is_authorized_on_the_project_it_addresses() {
    let router = emulator();
    create_roles(&router).await;
    for name in [PROJECT, SIBLING] {
        create_project(&router, name).await;
    }
    let (session_key, principal) = assume_caller_role(&router).await;

    // The two operations that CHANGE the project a request addresses: the one that rewrites
    // its settings and the one that starts work under it. The delete has a test of its own
    // below, because a served delete removes the subject of the next row.
    let calls: Vec<(&str, Value)> = vec![
        (
            "UpdateProject",
            json!({"name": PROJECT, "description": "changed by the row"}),
        ),
        ("StartBuild", json!({"projectName": PROJECT})),
    ];

    for (operation, body) in &calls {
        let action = format!("codebuild:{operation}");
        let resource = project_arn(PROJECT);
        for (row, statements, outcome) in rows() {
            let case = format!("{operation}: {row}");
            put_caller_policy(
                &router,
                &case,
                &document(statements_of(&statements, PROJECT, &action)),
            )
            .await;
            let (status, answered) = call_signed_by(&router, &session_key, operation, body).await;
            if outcome == Outcome::Served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the call to be served, got {status} with {answered}"
                );
                continue;
            }
            assert_refused(
                &case,
                status,
                &answered,
                outcome,
                &principal,
                &action,
                &resource,
            );
            // Nothing of the project travels with a refusal, and nothing was started for it.
            for member in ["project", "build"] {
                assert!(
                    answered.get(member).is_none(),
                    "case {case:?}: a refusal reports no {member}, got {answered}"
                );
            }
        }
    }

    // The SIBLING was never addressed by any row, so a grant scoped to the project above
    // changed nothing about it: it still carries no description and has no build.
    let sibling = read_project(&router, SIBLING).await;
    assert!(
        sibling.get("description").is_none(),
        "the sibling project was never updated, got {sibling}"
    );
    let builds = ok(
        &router,
        "ListBuildsForProject",
        &json!({"projectName": SIBLING}),
    )
    .await;
    assert_eq!(
        builds["ids"],
        json!([]),
        "no build was started for the sibling project, got {builds}"
    );
}

/// RULE: a build a granted caller started is a build of this account like any other: it
/// leaves the queue the span the clock owes it later and settles on a terminal `buildStatus`,
/// whatever principal asked for it.
#[tokio::test]
async fn a_build_started_under_a_scoped_grant_reaches_a_terminal_status() {
    let router = emulator();
    create_roles(&router).await;
    create_project(&router, PROJECT).await;
    let (session_key, _) = assume_caller_role(&router).await;
    put_caller_policy(
        &router,
        "a start granted on the project",
        &document(vec![statement(
            "Allow",
            "codebuild:StartBuild",
            &project_arn(PROJECT),
        )]),
    )
    .await;

    let started = call_signed_by(
        &router,
        &session_key,
        "StartBuild",
        &json!({"projectName": PROJECT}),
    )
    .await;
    assert_eq!(
        started.0, 200,
        "the granted start is served, got {} with {}",
        started.0, started.1
    );
    let id = started.1["build"]["id"]
        .as_str()
        .expect("the start reports a build id")
        .to_string();

    // The wait ends on the CONDITION; the deadline is generous and only there so a build that
    // never settles fails this test instead of hanging it.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    let settled = loop {
        let read = ok(&router, "BatchGetBuilds", &json!({"ids": [id.clone()]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            break build;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the build {id} must settle, last read {build}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    };
    let status = settled["buildStatus"].as_str().unwrap_or_default();
    assert!(
        ["SUCCEEDED", "FAILED", "FAULT", "TIMED_OUT", "STOPPED"].contains(&status),
        "the build settles on a terminal status, got {status:?} in {settled}"
    );
}

/// RULE: the same decision gates the DELETE of a project, on that project's own ARN — so a/// grant scoped to one project removes no other one, and a refused delete leaves the project
/// exactly where it was.
#[tokio::test]
async fn a_delete_is_authorized_on_the_project_it_addresses() {
    let router = emulator();
    create_roles(&router).await;
    for name in [PROJECT, SIBLING] {
        create_project(&router, name).await;
    }
    let (session_key, principal) = assume_caller_role(&router).await;
    let action = "codebuild:DeleteProject";

    // A grant for the delete on the SIBLING only: the call against this project is refused,
    // and the project stays.
    put_caller_policy(
        &router,
        "a delete granted on the sibling only",
        &document(vec![statement("Allow", action, &project_arn(SIBLING))]),
    )
    .await;
    let (status, answered) =
        call_signed_by(&router, &session_key, "DeleteProject", &json!({"name": PROJECT})).await;
    assert_refused(
        "a delete granted on the sibling only",
        status,
        &answered,
        Outcome::NoGrant,
        &principal,
        action,
        &project_arn(PROJECT),
    );
    let held = read_project(&router, PROJECT).await;
    assert_eq!(
        held["arn"].as_str(),
        Some(project_arn(PROJECT).as_str()),
        "a refused delete leaves the project where it was, got {held}"
    );

    // The same call once the grant names this project: served, and the project is gone.
    put_caller_policy(
        &router,
        "a delete granted on the project it addresses",
        &document(vec![statement("Allow", action, &project_arn(PROJECT))]),
    )
    .await;
    let (status, answered) =
        call_signed_by(&router, &session_key, "DeleteProject", &json!({"name": PROJECT})).await;
    assert_eq!(
        status, 200,
        "a delete the caller is granted is served, got {status} with {answered}"
    );
    let read = ok(&router, "BatchGetProjects", &json!({"names": [PROJECT]})).await;
    assert_eq!(
        read["projectsNotFound"],
        json!([PROJECT]),
        "the granted delete removed the project, got {read}"
    );
}

/// RULE: the decision is taken before the service resolves what the request names, so a
/// caller holding no grant is refused identically whether or not the project exists — while
/// the account's own credential, which no policy constrains, is told it does not.
#[tokio::test]
async fn a_project_action_is_decided_before_the_project_is_resolved() {
    let router = emulator();
    create_roles(&router).await;
    create_project(&router, PROJECT).await;
    let (session_key, principal) = assume_caller_role(&router).await;
    put_caller_policy(
        &router,
        "no grant",
        &document(vec![statement("Allow", "logs:PutLogEvents", "*")]),
    )
    .await;

    // The rows differ along whether the project the call names exists at all.
    for project in [PROJECT, ABSENT] {
        let case = format!("a caller holding no grant updates {project}");
        let (status, answered) = call_signed_by(
            &router,
            &session_key,
            "UpdateProject",
            &json!({"name": project, "description": "changed"}),
        )
        .await;
        assert_refused(
            &case,
            status,
            &answered,
            Outcome::NoGrant,
            &principal,
            "codebuild:UpdateProject",
            &project_arn(project),
        );
    }

    // The control: the account's own credential IS told which of the two the store holds.
    ok(
        &router,
        "UpdateProject",
        &json!({"name": PROJECT, "description": "changed"}),
    )
    .await;
    let (status, answered) = call_signed_by(
        &router,
        ACCOUNT_KEY,
        "UpdateProject",
        &json!({"name": ABSENT, "description": "changed"}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered)),
        (400, "ResourceNotFoundException"),
        "an unconstrained caller updating an absent project is told so, got {status} with \
         {answered}"
    );
}

/// RULE: a project RUNS AS its service role, so a request that SETS one is refused with 400
/// `InvalidInputException` unless IAM answers that CodeBuild could assume it — with the wholly
/// fixed sentence this service states for a role it cannot assume, naming nothing of the
/// request — and the project keeps the role it already had.
#[tokio::test]
async fn a_service_role_codebuild_cannot_assume_is_refused_and_the_project_keeps_its_role() {
    let router = emulator();
    create_roles(&router).await;
    create_role(
        &router,
        FOREIGN_SERVICE_ROLE,
        json!({ "Service": "ec2.amazonaws.com" }),
    )
    .await;
    create_role(
        &router,
        ACCOUNT_ONLY_ROLE,
        json!({ "AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID) }),
    )
    .await;
    create_project(&router, PROJECT).await;

    // (case, the value the request hands over, whether the service accepts it). The rows span
    // what the rule generalises over: a trust document that admits this service, one that
    // admits another service, one that admits principals rather than services, a value naming
    // a role IAM holds nothing under, and a value that is no role ARN at all. Every refusal
    // carries the same sentence, because that sentence names nothing of the request.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a role whose trust policy admits this service",
            role_arn(SERVICE_ROLE),
            true,
        ),
        (
            "a role whose trust policy admits another service",
            role_arn(FOREIGN_SERVICE_ROLE),
            false,
        ),
        (
            "a role whose trust policy admits the account's principals only",
            role_arn(ACCOUNT_ONLY_ROLE),
            false,
        ),
        (
            "a role IAM holds nothing under",
            role_arn(UNHELD_ROLE),
            false,
        ),
        (
            "a value that is no role ARN at all",
            "codebuild-service-role".to_string(),
            false,
        ),
    ];

    for (case, role, accepted) in &rows {
        let (status, answered) = call_signed_by(
            &router,
            ACCOUNT_KEY,
            "UpdateProject",
            &json!({"name": PROJECT, "serviceRole": role}),
        )
        .await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} with {answered}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered)),
                (400, "InvalidInputException"),
                "case {case:?}: expected 400 InvalidInputException, got {status} with \
                 {answered}"
            );
            assert_eq!(
                message(&answered),
                state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
                "case {case:?}: expected {:?}, got {:?}",
                state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
                message(&answered)
            );
        }
        // Whatever the row did, the project runs as a role CodeBuild could assume: the one
        // it was created with, which the only accepted row sets again.
        let held = read_project(&router, PROJECT).await;
        assert_eq!(
            held["serviceRole"].as_str(),
            Some(role_arn(SERVICE_ROLE).as_str()),
            "case {case:?}: the project keeps a role CodeBuild can assume, got {held}"
        );
    }

    // The same rule where a project is CREATED: a role this service could never assume is
    // refused the same way, and no project is stored for it.
    let (status, answered) = call_signed_by(
        &router,
        ACCOUNT_KEY,
        "CreateProject",
        &create_project_body(
            "created-with-a-foreign-role",
            json!({"serviceRole": role_arn(FOREIGN_SERVICE_ROLE)}),
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered)),
        (400, "InvalidInputException"),
        "a create naming a role this service cannot assume is refused, got {status} with \
         {answered}"
    );
    assert_eq!(
        message(&answered),
        state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
        "the create's refusal states the same sentence, got {:?}",
        message(&answered)
    );
    let read = ok(
        &router,
        "BatchGetProjects",
        &json!({"names": ["created-with-a-foreign-role"]}),
    )
    .await;
    assert_eq!(
        read["projectsNotFound"],
        json!(["created-with-a-foreign-role"]),
        "a refused create stores no project, got {read}"
    );
}
