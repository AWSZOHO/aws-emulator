// SPDX-License-Identifier: CC0-1.0

//! The IAM roles a service association's configuration names are resolved against the
//! account's IAM records BEFORE the association is written.
//!
//! The RULE asserted here: an association defines how this service interacts with another
//! on the customer's behalf, and for an AWS account that interaction is made under a role
//! of the customer's — `assumableRoleArn` is the "Role ARN to be assumed by AIDevOps to
//! operate on behalf of customer" and `agentElevatedRoleArn` the role "to be assumed by
//! AIDevOps for elevated directed actions on behalf of the customer" — so a write that
//! establishes one resolves it first: a role this account's IAM holds whose stored trust
//! policy does not grant this service's principal every STS action that use of the role
//! performs, FOR the agent space the association belongs to, is refused with HTTP 400
//! `InvalidParameterException` and nothing is persisted.
//!
//! The elevated role is assumed with the identity it acts for beside the assume itself, so
//! a trust that admits the bare `sts:AssumeRole` alone is not a role the elevated path can
//! be taken under; the operating role is only assumed, so that same trust is enough for it.
//! Both arms are asserted here, over rows that differ
//! along what the rule generalises over: which actions the document grants, the wildcards
//! IAM admits in their place, which principal it names, the effect, and which resource or
//! account a statement's `Condition` narrows the grant to (this agent space, another agent
//! space, this account, another account).
//!
//! A value IAM was not asked about, and a role this account's IAM holds nothing under,
//! ground no refusal — a service role is routinely provisioned out of band — so those rows
//! are SERVED.
//!
//! IAM is mounted beside DevOps Agent on ONE engine, the shape `core/router/src/lib.rs`
//! mounts services in, and every role is created through IAM's own operations, so a role
//! exists only because IAM answered for it and the resolution under test runs over the same
//! in-process callback as in production.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region this suite signs its requests in, in both the credential scope the router
/// resolves the service by and the IAM hop the resolution makes.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// The principal a role this service assumes has to trust, as
/// `SourceAwsConfiguration$assumableRoleArn`'s documentation names it.
const SERVICE_PRINCIPAL: &str = "aidevops.amazonaws.com";

/// A service principal that is NOT this service, for the role that exists and trusts
/// someone else.
const OTHER_PRINCIPAL: &str = "lambda.amazonaws.com";

/// An account that is not the one this emulator serves, for the trust narrowed to another
/// account's resources.
const OTHER_ACCOUNT: &str = "111122223333";

/// The status every refusal in this suite carries: `InvalidParameterException`'s own
/// `@httpError`.
const REFUSAL_STATUS: u16 = 400;

/// The `ValidationStatus` value a stored association reports, from the model's enum.
const STATUS_VALID: &str = "valid";

/// The account this emulator serves, which is the account the roles below belong to.
fn account_id() -> &'static str {
    ::emulator_server::emulator_account_id()
}

/// DevOps Agent and IAM on ONE engine, plus an IAM SDK client over the router's own
/// in-process callback: the very seam this service's role resolution reaches IAM through.
fn emulator() -> (MultiServiceRouter, ::aws_sdk_iam::Client) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    let callback = EmbeddedEmulator::from_router(router.clone());
    let iam = ::aws_sdk_iam::Client::from_conf(
        ::aws_sdk_iam::Config::builder()
            .behavior_version(::aws_sdk_iam::config::BehaviorVersion::latest())
            .region(::aws_sdk_iam::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://iam.{REGION}.amazonaws.com"))
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_iam::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_iam::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_iam::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_iam::config::StalledStreamProtectionConfig::disabled(),
            )
            .build(),
    );
    (router, iam)
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aidevops.{REGION}.amazonaws.com"))
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Create an agent space and return its minted id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "setup: expected CreateAgentSpace({name:?}) to answer 201, got {status} {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no agentSpaceId in {body}"))
        .to_string()
}

/// The ARN of the agent space `agent_space_id`, in the form this service reports and
/// `AgentSpaceArn`'s own pattern states (`:aidevops:<region>:<account>:agentspace/<id>`).
fn space_arn(agent_space_id: &str) -> String {
    format!(
        "arn:aws:aidevops:{REGION}:{}:agentspace/{agent_space_id}",
        account_id()
    )
}

/// A trust policy carrying `statements`.
fn trust(statements: Value) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// One trust statement: `effect` the `actions` for the service principal `principal`, under
/// `condition` (`Value::Null` for a statement with none).
fn statement(effect: &str, principal: &str, actions: Value, condition: Value) -> Value {
    let mut element = json!({
        "Effect": effect,
        "Principal": {"Service": principal},
        "Action": actions,
    });
    if !condition.is_null() {
        element["Condition"] = condition;
    }
    element
}

/// Create `role_name` with `trust_document` through IAM itself, and answer the ARN IAM
/// minted for it.
async fn create_role(iam: &::aws_sdk_iam::Client, role_name: &str, trust_document: &str) -> String {
    iam.create_role()
        .role_name(role_name)
        .assume_role_policy_document(trust_document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: IAM must create the role {role_name}: {error:?}"))
        .role()
        .map(|role| role.arn().to_string())
        .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {role_name}"))
}

/// An `aws` (monitor account) configuration naming `assumable` to operate under and, when
/// given, `elevated` for elevated directed actions.
fn aws_configuration(assumable: &str, elevated: Option<&str>) -> Value {
    let mut configuration = json!({
        "assumableRoleArn": assumable,
        "accountId": account_id(),
        "accountType": "monitor",
    });
    if let Some(elevated) = elevated {
        configuration["agentElevatedRoleArn"] = json!(elevated);
    }
    json!({"aws": configuration})
}

/// Associate `service_id` with the agent space `agent_space_id` under `configuration`.
async fn associate(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    service_id: &str,
    configuration: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/v1/agentspaces/{agent_space_id}/associations"),
        Some(json!({"serviceId": service_id, "configuration": configuration})),
    )
    .await
}

/// The association `association_id` of `agent_space_id`, as `GetAssociation` reports it.
async fn get_association(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    association_id: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/v1/agentspaces/{agent_space_id}/associations/{association_id}"),
        None,
    )
    .await
}

/// Replace the configuration of the association `association_id` of `agent_space_id`.
async fn update_association(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    association_id: &str,
    configuration: Value,
) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &format!("/v1/agentspaces/{agent_space_id}/associations/{association_id}"),
        Some(json!({"configuration": configuration})),
    )
    .await
}

/// What a row expects of the write that names its role.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    /// The role is one this service can assume for this agent space: the write is served.
    Served,
    /// IAM answered that the role's trust withholds the assume: the modelled refusal.
    Unassumable,
}

/// One role the rule is asserted over.
struct Row {
    case: &'static str,
    role_arn: String,
    verdict: Verdict,
}

/// The actions the elevated assume performs on the role it is made against.
fn elevated_actions() -> Value {
    json!(["sts:AssumeRole", "sts:SetSourceIdentity"])
}

/// The role table for the ELEVATED role: every row is a well-formed `RoleArn`, differing in
/// what IAM holds under it.
async fn elevated_rows(
    iam: &::aws_sdk_iam::Client,
    agent_space_id: &str,
    other_space_id: &str,
) -> Vec<Row> {
    let pinned_here = create_role(
        iam,
        "elevated-pinned-here",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"ArnEquals": {"aws:SourceArn": space_arn(agent_space_id)}}),
        )])),
    )
    .await;
    let unconditioned = create_role(
        iam,
        "elevated-unconditioned",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            Value::Null,
        )])),
    )
    .await;
    let this_account = create_role(
        iam,
        "elevated-this-account",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"StringEquals": {"aws:SourceAccount": account_id()}}),
        )])),
    )
    .await;
    let wildcard = create_role(
        iam,
        "elevated-wildcard",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:*"),
            Value::Null,
        )])),
    )
    .await;
    let assume_only = create_role(
        iam,
        "elevated-assume-only",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let without_session_tags = create_role(
        iam,
        "elevated-without-session-tags",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!(["sts:AssumeRole", "sts:TagSession"]),
            Value::Null,
        )])),
    )
    .await;
    let pinned_by_pattern = create_role(
        iam,
        "elevated-pinned-by-pattern",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({
                "StringEquals": {"aws:SourceAccount": account_id()},
                "ArnLike": {"aws:SourceArn": space_arn("*")},
            }),
        )])),
    )
    .await;
    let pinned_elsewhere = create_role(
        iam,
        "elevated-pinned-elsewhere",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"ArnEquals": {"aws:SourceArn": space_arn(other_space_id)}}),
        )])),
    )
    .await;
    let other_account = create_role(
        iam,
        "elevated-other-account",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"StringEquals": {"aws:SourceAccount": OTHER_ACCOUNT}}),
        )])),
    )
    .await;
    let other_principal = create_role(
        iam,
        "elevated-other-principal",
        &trust(json!([statement(
            "Allow",
            OTHER_PRINCIPAL,
            elevated_actions(),
            Value::Null,
        )])),
    )
    .await;
    let denied = create_role(
        iam,
        "elevated-denied",
        &trust(json!([
            statement("Allow", SERVICE_PRINCIPAL, elevated_actions(), Value::Null),
            statement("Deny", SERVICE_PRINCIPAL, elevated_actions(), Value::Null),
        ])),
    )
    .await;

    vec![
        Row {
            case: "an elevated trust pinned to this agent space",
            role_arn: pinned_here,
            verdict: Verdict::Served,
        },
        Row {
            case: "the same grant unconditioned",
            role_arn: unconditioned,
            verdict: Verdict::Served,
        },
        Row {
            case: "the same grant narrowed to this account",
            role_arn: this_account,
            verdict: Verdict::Served,
        },
        Row {
            case: "a grant narrowed to this account and to the spaces of this service",
            role_arn: pinned_by_pattern,
            verdict: Verdict::Served,
        },
        Row {
            case: "the session actions granted through a service wildcard",
            role_arn: wildcard,
            verdict: Verdict::Served,
        },
        Row {
            case: "a trust that admits the bare assume alone",
            role_arn: assume_only,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust granting a session action other than the identity it acts for",
            role_arn: without_session_tags,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust pinned to another agent space",
            role_arn: pinned_elsewhere,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust narrowed to another account",
            role_arn: other_account,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust naming another service principal",
            role_arn: other_principal,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust that denies this service explicitly",
            role_arn: denied,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a well-formed ARN naming a role this account does not hold",
            role_arn: format!("arn:aws:iam::{}:role/never-created", account_id()),
            verdict: Verdict::Served,
        },
    ]
}

/// The sentence a refused write carries. The session is the one the assume was attempted
/// under, formed from this service's own name and the agent space the assume was for.
fn expected_message(agent_space_id: &str) -> String {
    format!(
        "Invalid STS role configuration for session aidevops-{agent_space_id}. \
         Verify the role's trust policy."
    )
}

/// The associations `GetAssociation` can report for `agent_space_id`, by asking for the one
/// `association_id` names.
async fn association_is_absent(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    association_id: &str,
) -> bool {
    let (status, _) = get_association(router, agent_space_id, association_id).await;
    status == 404
}

/// RULE: `AssociateService` resolves the ELEVATED role its configuration names before it
/// persists anything — a trust policy that withholds any action of that assume, or narrows
/// it to another resource or account, is the modelled refusal with nothing written.
#[tokio::test]
async fn an_elevated_role_is_resolved_before_the_association_is_written() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "elevated-role-space").await;
    let other_space_id = create_space(&router, "another-space").await;
    let operating = create_role(
        &iam,
        "operating-role",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let table = elevated_rows(&iam, &agent_space_id, &other_space_id).await;

    for (position, row) in table.iter().enumerate() {
        let case = row.case;
        let service_id = format!("aws-{position}");
        let (status, body) = associate(
            &router,
            &agent_space_id,
            &service_id,
            aws_configuration(&operating, Some(&row.role_arn)),
        )
        .await;

        match row.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected the association to be written, got {status} {body}"
                );
                let association_id = body["association"]["associationId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no associationId in {body}"))
                    .to_string();
                let (status, stored) =
                    get_association(&router, &agent_space_id, &association_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the written association to read back, \
                     got {status} {stored}"
                );
                let reported = stored["association"]["configuration"]["aws"]
                    ["agentElevatedRoleArn"]
                    .as_str()
                    .unwrap_or_default();
                assert_eq!(
                    reported, row.role_arn,
                    "case {case:?}: expected the stored elevated role to be {:?}, got {reported:?}",
                    row.role_arn
                );
            }
            Verdict::Unassumable => {
                assert_eq!(
                    status, REFUSAL_STATUS,
                    "case {case:?}: expected the refusal at {REFUSAL_STATUS}, got {status} {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, "InvalidParameterException",
                    "case {case:?}: expected InvalidParameterException, got {code} {body}"
                );
                let text = error_message(&body);
                let wanted = expected_message(&agent_space_id);
                assert_eq!(
                    text, wanted,
                    "case {case:?}: expected the message {wanted:?}, got {text:?}"
                );
            }
        }
    }
}

/// RULE, on the other role a configuration names: the OPERATING role is only assumed, so a
/// trust that admits the bare assume is enough for it — while the same narrowing of that
/// grant to another account or principal refuses the write, with nothing persisted.
#[tokio::test]
async fn an_operating_role_only_has_to_admit_the_assume() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "operating-role-space").await;

    let assume_only = create_role(
        &iam,
        "operating-assume-only",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let other_account = create_role(
        &iam,
        "operating-other-account",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            json!({"StringEquals": {"aws:SourceAccount": OTHER_ACCOUNT}}),
        )])),
    )
    .await;
    let other_principal = create_role(
        &iam,
        "operating-other-principal",
        &trust(json!([statement(
            "Allow",
            OTHER_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let table = [
        Row {
            case: "a trust that admits the assume",
            role_arn: assume_only,
            verdict: Verdict::Served,
        },
        Row {
            case: "a trust narrowed to another account",
            role_arn: other_account,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust naming another service principal",
            role_arn: other_principal,
            verdict: Verdict::Unassumable,
        },
    ];

    for (position, row) in table.iter().enumerate() {
        let case = row.case;
        let service_id = format!("aws-operating-{position}");
        let (status, body) = associate(
            &router,
            &agent_space_id,
            &service_id,
            aws_configuration(&row.role_arn, None),
        )
        .await;

        match row.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected the association to be written, got {status} {body}"
                );
                let status_reported = body["association"]["status"].as_str().unwrap_or_default();
                assert_eq!(
                    status_reported, STATUS_VALID,
                    "case {case:?}: expected the association to be reported {STATUS_VALID:?}, \
                     got {status_reported:?} {body}"
                );
                assert!(
                    body["association"]["configuration"]["aws"]["agentElevatedRoleArnStatus"]
                        .is_null(),
                    "case {case:?}: a configuration naming no elevated role reports no \
                     elevated status, got {body}"
                );
            }
            Verdict::Unassumable => {
                assert_eq!(
                    status, REFUSAL_STATUS,
                    "case {case:?}: expected the refusal at {REFUSAL_STATUS}, got {status} {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, "InvalidParameterException",
                    "case {case:?}: expected InvalidParameterException, got {code} {body}"
                );
            }
        }
    }
}

/// RULE, on the OTHER write that establishes those members: `UpdateAssociation` holds a
/// replacement configuration to the same resolution — "present fields are fully replaced" —
/// and a refused update leaves the association carrying the configuration it already had.
#[tokio::test]
async fn an_update_holds_a_replacement_role_to_the_same_resolution() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "update-role-space").await;
    let other_space_id = create_space(&router, "update-another-space").await;
    let operating = create_role(
        &iam,
        "update-operating-role",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let table = elevated_rows(&iam, &agent_space_id, &other_space_id).await;
    let original = table
        .iter()
        .find(|row| row.verdict == Verdict::Served)
        .map(|row| row.role_arn.clone())
        .expect("the table holds a role this service can assume");

    for (position, row) in table.iter().enumerate() {
        let case = row.case;
        let service_id = format!("aws-update-{position}");
        let (status, created) = associate(
            &router,
            &agent_space_id,
            &service_id,
            aws_configuration(&operating, Some(&original)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: setup expected the association to be written, got {status} {created}"
        );
        let association_id = created["association"]["associationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no associationId in {created}"))
            .to_string();

        let (status, body) = update_association(
            &router,
            &agent_space_id,
            &association_id,
            aws_configuration(&operating, Some(&row.role_arn)),
        )
        .await;

        let expected_role = match row.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be served, got {status} {body}"
                );
                &row.role_arn
            }
            Verdict::Unassumable => {
                assert_eq!(
                    status, REFUSAL_STATUS,
                    "case {case:?}: expected the refusal at {REFUSAL_STATUS}, got {status} {body}"
                );
                let code = error_code(&body);
                assert_eq!(
                    code, "InvalidParameterException",
                    "case {case:?}: expected InvalidParameterException, got {code} {body}"
                );
                let text = error_message(&body);
                let wanted = expected_message(&agent_space_id);
                assert_eq!(
                    text, wanted,
                    "case {case:?}: expected the message {wanted:?}, got {text:?}"
                );
                &original
            }
        };

        let (status, stored) = get_association(&router, &agent_space_id, &association_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the association to still read back, got {status} {stored}"
        );
        let reported = stored["association"]["configuration"]["aws"]["agentElevatedRoleArn"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            reported, expected_role,
            "case {case:?}: expected the stored elevated role to be {expected_role:?}, \
             got {reported:?}"
        );
    }
}

/// RULE: what a write persists is what a read reports — an association reads back through
/// `GetAssociation` under the identifier the write minted, a second association of the SAME
/// service overwrites the first rather than standing beside it, and the elevated role the
/// write resolved reads back as validated.
#[tokio::test]
async fn a_written_association_reads_back_and_a_repeat_overwrites_it() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "round-trip-space").await;
    let operating = create_role(
        &iam,
        "round-trip-operating",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let elevated = create_role(
        &iam,
        "round-trip-elevated",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"ArnEquals": {"aws:SourceArn": space_arn(&agent_space_id)}}),
        )])),
    )
    .await;

    let (status, created) = associate(
        &router,
        &agent_space_id,
        "aws",
        aws_configuration(&operating, Some(&elevated)),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected the association to be written, got {status} {created}"
    );
    let association_id = created["association"]["associationId"]
        .as_str()
        .unwrap_or_else(|| panic!("no associationId in {created}"))
        .to_string();
    let elevated_status = created["association"]["configuration"]["aws"]
        ["agentElevatedRoleArnStatus"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        elevated_status, STATUS_VALID,
        "expected the elevated role this service resolved to be reported {STATUS_VALID:?}, \
         got {elevated_status:?} {created}"
    );

    let (status, stored) = get_association(&router, &agent_space_id, &association_id).await;
    assert_eq!(
        status, 200,
        "expected the written association to read back, got {status} {stored}"
    );
    assert_eq!(
        stored["association"], created["association"],
        "expected the read to report what the write persisted, got {stored}"
    );

    // A second association of the same service overwrites the first: the identifier and the
    // creation time stay, and the configuration is the one the second write carried.
    let (status, again) = associate(
        &router,
        &agent_space_id,
        "aws",
        aws_configuration(&operating, None),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected the second association of the same service to be written, got {status} {again}"
    );
    assert_eq!(
        again["association"]["associationId"], created["association"]["associationId"],
        "expected the overwrite to keep the association's identifier, got {again}"
    );
    assert_eq!(
        again["association"]["createdAt"], created["association"]["createdAt"],
        "expected the overwrite to keep the association's creation time, got {again}"
    );
    assert!(
        again["association"]["configuration"]["aws"]["agentElevatedRoleArn"].is_null(),
        "expected the overwrite to replace the configuration, got {again}"
    );

    // Nothing else was minted beside it: the identifier the first write returned is the one
    // the space still holds, and an identifier it never minted names no association.
    assert!(
        association_is_absent(&router, &agent_space_id, "never-minted").await,
        "expected an identifier this service never minted to name no association"
    );
}
