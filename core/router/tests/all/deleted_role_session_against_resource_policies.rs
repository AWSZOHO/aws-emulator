// SPDX-License-Identifier: CC0-1.0

//! Deleting an IAM role takes away the principal its outstanding sessions speak for, and the
//! resource policies that named that principal go with it.
//!
//! RULE: a role is the principal every session assumed from it speaks for, identified by that
//! role's unique id ("the stable and unique string identifying the role", `Role$RoleId`). So
//! once the account no longer holds that role —
//!
//! * every still-unexpired credential minted from it resolves to NO principal at all, and each
//!   service refuses the request at CREDENTIAL RESOLUTION: HTTP 403 with its unknown-credential
//!   class and the fixed sentence that stage carries, before any policy is read and never as an
//!   authorization denial — the identity service's own report of the caller included, which
//!   needs no permission but has no principal left to report; and
//! * a stored resource policy whose `Principal` named that role, or a session of it, names the
//!   entity that is gone: "when you save a policy that contains a principal, AWS transforms the
//!   principal's ARN into the principal's underlying unique ID", and "if you delete the
//!   principal entity, the principal ID in the policy is no longer valid" (IAM User Guide,
//!   *Principals*), so a read of the document reports that bare unique id — `AROA…` for the
//!   role and `AROA…:<session name>` for the session — and the statement grants nobody.
//!
//! A role created again under the same name is a DIFFERENT principal carrying a new unique id,
//! so neither half comes back: the old session stays refused everywhere, and a session of the
//! recreated role is authorized only by its own grants, not by a statement written for the role
//! that was deleted.
//!
//! Only a cross-service suite can pin it: IAM holds the role and the inline grant, STS mints
//! the session and records which role it was minted from, and Amazon SQS is the endpoint the
//! credential is presented to and the store that holds the resource policy — so no crate-local
//! suite can drive the whole walk.
//!
//! The rows differ along what the rule generalises over: which spelling the queue's policy names
//! the principal by (the session's own ARN, the role's ARN), the path the role is held under
//! (the default one and a nested one, which the session ARN names the role WITHOUT), the
//! operation the credential is presented to (an identity-service report, a data-plane send, an
//! attribute read), and the values the rule does not touch (the account root, the wildcard).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode, opt_element};

/// The account every ARN this emulator mints carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The long-term key every emulator publishes, which is the account's own administrative
/// credential: every fixture here is created with it.
const OWNER_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// The class the identity service names a credential that resolves to no principal by, and the
/// fixed sentence it carries. Spelled out rather than imported, because the NAMES are the
/// requirement.
const UNKNOWN_CREDENTIAL: (&str, &str) = (
    "InvalidClientTokenId",
    "The security token included in the request is invalid.",
);

/// The name Amazon SQS's JSON request form knows the same class by, and the legacy query code it
/// reports beside it for a client that asked for that report.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";
const UNRECOGNIZED_CLIENT_QUERY_CODE: &str = "InvalidClientTokenId";

/// The shape id Amazon SQS answers an authorization denial under.
const ACCESS_DENIED_SHAPE: &str = "com.amazon.coral.service#AccessDeniedException";

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// The session name the credential under test is minted under.
const OLD_SESSION: &str = "behavioural-old";

/// IAM, STS and Amazon SQS over ONE engine, as the router mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: what the rows are
    // about is which PRINCIPAL an access key id resolves to.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` and whose
/// credential is `access_key_id` — the key each service reads the caller's identity from.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One awsQuery form body posted to `signing_name`, presenting `access_key_id`.
async fn query(
    router: &MultiServiceRouter,
    access_key_id: &str,
    signing_name: &str,
    body: String,
) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(access_key_id, signing_name))
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One IAM action, presenting `access_key_id`.
async fn iam(router: &MultiServiceRouter, access_key_id: &str, body: String) -> (u16, String) {
    query(
        router,
        access_key_id,
        "iam",
        format!("Version=2010-05-08&{body}"),
    )
    .await
}

/// One AWS STS action, presenting `access_key_id`.
async fn sts(router: &MultiServiceRouter, access_key_id: &str, body: String) -> (u16, String) {
    query(
        router,
        access_key_id,
        "sts",
        format!("Version=2011-06-15&{body}"),
    )
    .await
}

/// One Amazon SQS call on its JSON request form (`awsJson1_0`, `AmazonSQS.<Operation>`), as its
/// status, the legacy query code it reports beside the class, and the parsed body.
async fn sqs(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, String, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("authorization", authorization(access_key_id, "sqs"))
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let query_code = response
        .headers()
        .get("x-amzn-query-error")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .to_string();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, query_code, parsed)
}

/// One Amazon SQS call that must be SERVED.
async fn served_sqs(
    router: &MultiServiceRouter,
    access_key_id: &str,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, _, parsed) = sqs(router, access_key_id, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} must be served, got {status} with {parsed}"
    );
    parsed
}

/// A trust policy letting the account root assume the role.
fn trust_policy() -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A queue whose `Policy` grants `principal` a send on it, created as the account owner and the
/// document written through `SetQueueAttributes` after the create — the order a client that
/// names the principal of a session it has just minted has to work in: its url and its ARN.
async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    principal: &str,
) -> (String, String) {
    let arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{name}");
    let document = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "sqs:SendMessage",
            "Resource": arn,
        }],
    })
    .to_string();
    let created = served_sqs(
        router,
        OWNER_KEY,
        case,
        "CreateQueue",
        &json!({"QueueName": name}),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue answered no QueueUrl: {created}"))
        .to_string();
    served_sqs(
        router,
        OWNER_KEY,
        case,
        "SetQueueAttributes",
        &json!({"QueueUrl": url, "Attributes": {"Policy": document}}),
    )
    .await;
    (url, arn)
}

/// One role of this account at `path`, trusting the account root, carrying one inline policy
/// allowing `granted_action` on `granted_resource`: its ARN and the `RoleId` IAM issued for it.
async fn given_role(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    path: &str,
    granted: Option<(&str, &str)>,
) -> (String, String) {
    let (status, body) = iam(
        router,
        OWNER_KEY,
        format!(
            "Action=CreateRole&RoleName={role_name}&Path={}&AssumeRolePolicyDocument={}",
            form_encode(path),
            form_encode(&trust_policy())
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role_name:?}) must be served, got {status}: {body}"
    );
    let role = (element(&body, "Arn"), element(&body, "RoleId"));
    if let Some((action, resource)) = granted {
        let document = json!({
            "Version": POLICY_VERSION,
            "Statement": [{"Effect": "Allow", "Action": action, "Resource": resource}],
        })
        .to_string();
        let (status, body) = iam(
            router,
            OWNER_KEY,
            format!(
                "Action=PutRolePolicy&RoleName={role_name}&PolicyName=granted&PolicyDocument={}",
                form_encode(&document)
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy({role_name:?}) must be served, got {status}: {body}"
        );
    }
    role
}

/// Assume `role_arn` under `session_name` as the account owner, and answer the access key id of
/// the session STS minted.
async fn assume_role(
    router: &MultiServiceRouter,
    case: &str,
    role_arn: &str,
    session_name: &str,
) -> String {
    let (status, body) = sts(
        router,
        OWNER_KEY,
        format!("Action=AssumeRole&RoleArn={role_arn}&RoleSessionName={session_name}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn:?}) must be served, got {status}: {body}"
    );
    element(&body, "AccessKeyId")
}

/// Delete `role_name` with the inline policy it carries, and wait for `GetRole` to report that
/// the account holds it no longer.
async fn withdraw_role(router: &MultiServiceRouter, case: &str, role_name: &str, granted: bool) {
    if granted {
        let (status, body) = iam(
            router,
            OWNER_KEY,
            format!("Action=DeleteRolePolicy&RoleName={role_name}&PolicyName=granted"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteRolePolicy({role_name:?}) must be served, got {status}: {body}"
        );
    }
    let (status, body) = iam(
        router,
        OWNER_KEY,
        format!("Action=DeleteRole&RoleName={role_name}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteRole({role_name:?}) must be served, got {status}: {body}"
    );
    let (status, body) = iam(
        router,
        OWNER_KEY,
        format!("Action=GetRole&RoleName={role_name}"),
    )
    .await;
    assert_eq!(
        (status, opt_element(&body, "Code").as_deref()),
        (404, Some("NoSuchEntity")),
        "case {case:?}: the account must hold {role_name:?} no longer, got {status}: {body}"
    );
}

/// The `Principal.AWS` values a stored queue `Policy` reads back as, in document order.
fn principal_values(document: &str) -> Vec<String> {
    let parsed: Value = serde_json::from_str(document).unwrap_or(Value::Null);
    parsed["Statement"]
        .as_array()
        .map(|statements| {
            statements
                .iter()
                .filter_map(|statement| statement["Principal"]["AWS"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The `Policy` a queue reports, read as the account owner.
async fn reported_policy(router: &MultiServiceRouter, case: &str, url: &str) -> String {
    let reported = served_sqs(
        router,
        OWNER_KEY,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["Policy"]}),
    )
    .await;
    reported["Attributes"]["Policy"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the queue must report its Policy: {reported}"))
        .to_string()
}

/// Every probe the credential under test makes once its role is gone: the identity service's own
/// report of the caller, and a send and an attribute read on each queue, every one of them
/// asserted REFUSED as an unknown credential.
///
/// Each endpoint answers in its own vocabulary — the identity service's awsQuery document, and
/// Amazon SQS's JSON class with the legacy query code beside it — and no refusal may be an
/// authorization denial: a credential that resolves to no principal is refused before any policy
/// is read. The identity report is refused with the rest: it needs no permission, but what it
/// would answer from is the principal the credential speaks for, and the account holds none.
async fn every_probe_is_refused(
    router: &MultiServiceRouter,
    access_key_id: &str,
    stage: &str,
    session_arn: &str,
    queues: &[(&str, &str)],
) {
    let (status, body) = sts(router, access_key_id, "Action=GetCallerIdentity".to_string()).await;
    assert_eq!(
        (
            status,
            opt_element(&body, "Code").unwrap_or_default(),
            opt_element(&body, "Message").unwrap_or_default(),
        ),
        (
            403,
            UNKNOWN_CREDENTIAL.0.to_string(),
            UNKNOWN_CREDENTIAL.1.to_string(),
        ),
        "case {stage:?}: GetCallerIdentity must be refused as an unknown credential, got \
         {status}: {body}"
    );
    assert!(
        !body.contains(session_arn),
        "case {stage:?}: the refusal must not report the withdrawn session, got {body}"
    );

    for (label, url) in queues {
        for (operation, request) in [
            (
                "SendMessage",
                json!({"QueueUrl": url, "MessageBody": "probe"}),
            ),
            (
                "GetQueueAttributes",
                json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
            ),
        ] {
            let (status, query_code, parsed) = sqs(router, access_key_id, operation, &request).await;
            let answered = (
                status,
                parsed["__type"].as_str().unwrap_or_default().to_string(),
                parsed["message"].as_str().unwrap_or_default().to_string(),
                query_code,
            );
            assert_eq!(
                (
                    answered.0,
                    answered.1.as_str(),
                    answered.2.as_str(),
                    answered.3.as_str()
                ),
                (
                    403,
                    UNRECOGNIZED_CLIENT,
                    UNKNOWN_CREDENTIAL.1,
                    UNRECOGNIZED_CLIENT_QUERY_CODE
                ),
                "case {stage:?} on {label}: {operation} must be refused as an unknown \
                 credential, got {answered:?}"
            );
        }
    }
}

/// RULE: deleting a role takes away the principal its outstanding sessions speak for, so every
/// service refuses the old credential at credential resolution, and a role created again under
/// the same name does not resurrect it — a session of the recreated role is authorized only by
/// its own grants, never by a statement written for the role that was deleted.
#[tokio::test]
async fn a_session_of_a_deleted_role_is_refused_and_is_not_resurrected_by_a_recreated_role() {
    let router = build_router();
    let role_name = "BehaviouralWithdrawn";
    let role_path = "/";
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{role_name}");
    let session_arn = format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role_name}/{OLD_SESSION}");
    let session_queue_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:Qsession");
    let role_queue_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:Qrole");

    // The role, carrying one inline grant: an attribute read on ONE of the two queues, so the
    // rows can tell a grant of the role's own from one a queue's policy made.
    let (_, first_id) = given_role(
        &router,
        "the first role",
        role_name,
        role_path,
        Some(("sqs:GetQueueAttributes", &session_queue_arn)),
    )
    .await;
    // Two queues, each naming the principal by a DIFFERENT spelling: one the session's own ARN,
    // one the role's.
    let (session_queue, _) =
        given_queue(&router, "the session-named queue", "Qsession", &session_arn).await;
    let (role_queue, _) = given_queue(&router, "the role-named queue", "Qrole", &role_arn).await;
    let old = assume_role(&router, "the old session", &role_arn, OLD_SESSION).await;

    // The positive control: while the role stands, every probe the rows make is served — the
    // identity report from the credential, each send from the queue's own statement, and the
    // attribute read from the role's inline grant.
    let (status, body) = sts(&router, &old, "Action=GetCallerIdentity".to_string()).await;
    assert_eq!(
        (status, element(&body, "Arn")),
        (200, session_arn.clone()),
        "case 'the live session': GetCallerIdentity must report the session's own identity, got \
         {status}: {body}"
    );
    for (label, url) in [
        ("the session-named queue", &session_queue),
        ("the role-named queue", &role_queue),
    ] {
        served_sqs(
            &router,
            &old,
            label,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": "probe"}),
        )
        .await;
    }
    served_sqs(
        &router,
        &old,
        "the live session",
        "GetQueueAttributes",
        &json!({"QueueUrl": session_queue, "AttributeNames": ["QueueArn"]}),
    )
    .await;

    withdraw_role(&router, "the deleted role", role_name, true).await;

    let queues = [
        ("the session-named queue", session_queue.as_str()),
        ("the role-named queue", role_queue.as_str()),
    ];
    every_probe_is_refused(&router, &old, "the role deleted", &session_arn, &queues).await;

    // The stored statements name the entity that is gone, each in the spelling the binding gave
    // it: the role's bare unique id, and that id with the session's own name after it.
    for (label, url, expected) in [
        (
            "the session-named queue",
            &session_queue,
            format!("{first_id}:{OLD_SESSION}"),
        ),
        ("the role-named queue", &role_queue, first_id.clone()),
    ] {
        let reported = principal_values(&reported_policy(&router, label, url).await);
        assert_eq!(
            reported,
            vec![expected.clone()],
            "case {label:?}: expected the deleted role's unique id {expected:?}, got {reported:?}"
        );
    }

    // A role created again under the SAME name carries a NEW unique id, so it is another
    // principal: the old session stays refused everywhere.
    let (_, second_id) = given_role(
        &router,
        "the recreated role",
        role_name,
        role_path,
        Some(("sqs:GetQueueAttributes", &session_queue_arn)),
    )
    .await;
    assert_ne!(
        second_id, first_id,
        "case 'the recreated role': a role created again must carry a new RoleId, got \
         {second_id:?}"
    );
    every_probe_is_refused(&router, &old, "the role recreated", &session_arn, &queues).await;

    // And a session of the RECREATED role is authorized by its own grants alone: the queue whose
    // statement named the old role grants it nothing, while the read its inline policy allows is
    // served.
    let fresh = assume_role(&router, "the new session", &role_arn, "behavioural-new").await;
    let (status, query_code, parsed) = sqs(
        &router,
        &fresh,
        "SendMessage",
        &json!({"QueueUrl": role_queue, "MessageBody": "probe"}),
    )
    .await;
    let expected_denial = format!(
        "User: arn:aws:sts::{ACCOUNT}:assumed-role/{role_name}/behavioural-new is not authorized \
         to perform: sqs:sendmessage on resource: {role_queue_arn} because no identity-based \
         policy allows the sqs:sendmessage action"
    );
    let answered = (
        status,
        parsed["__type"].as_str().unwrap_or_default().to_string(),
        parsed["Message"].as_str().unwrap_or_default().to_string(),
        query_code,
    );
    assert_eq!(
        (
            answered.0,
            answered.1.as_str(),
            answered.2.as_str(),
            answered.3.as_str()
        ),
        (403, ACCESS_DENIED_SHAPE, expected_denial.as_str(), "AccessDenied"),
        "case 'the new session': a statement written for the deleted role must grant the \
         recreated one nothing, got {answered:?}"
    );
    served_sqs(
        &router,
        &fresh,
        "the new session",
        "GetQueueAttributes",
        &json!({"QueueUrl": session_queue, "AttributeNames": ["QueueArn"]}),
    )
    .await;
}

/// One row of the read-back table: how the role is held, which spelling the statement names it
/// by, and the value the read must report once the role is gone.
struct ReadBack {
    case: &'static str,
    role_name: &'static str,
    path: &'static str,
    session_name: &'static str,
    /// Whether the statement names the SESSION's ARN rather than the role's.
    names_the_session: bool,
}

/// RULE: a stored `Principal` naming a role of this account, or a session of it, reports that
/// role's unique id once the account holds the role no longer — `AROA…` for the role and
/// `AROA…:<session name>` for the session — while every value this account is not the authority
/// on is reported exactly as it was written.
#[tokio::test]
async fn a_stored_principal_of_a_deleted_role_reads_back_as_its_unique_id() {
    // The rows span what the rule generalises over: the spelling the statement names the
    // principal by, and the path the role is held under — which the role's own ARN carries and
    // the session's ARN does not ("the ARN of the temporary security credentials that are
    // returned from the AssumeRole action", `AssumedRoleUser$Arn`).
    let rows = [
        ReadBack {
            case: "a role at the default path, named by its ARN",
            role_name: "PlainRoleGrant",
            path: "/",
            session_name: "plain",
            names_the_session: false,
        },
        ReadBack {
            case: "a role at the default path, named by its session ARN",
            role_name: "PlainSessionGrant",
            path: "/",
            session_name: "plain",
            names_the_session: true,
        },
        ReadBack {
            case: "a role under a nested path, named by its ARN",
            role_name: "PathedRoleGrant",
            path: "/teams/platform/",
            session_name: "pathed",
            names_the_session: false,
        },
        ReadBack {
            case: "a role under a nested path, named by its session ARN",
            role_name: "PathedSessionGrant",
            path: "/teams/platform/",
            session_name: "pathed",
            names_the_session: true,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        let router = build_router();
        let (role_arn, role_id) =
            given_role(&router, row.case, row.role_name, row.path, None).await;
        let session_arn = format!(
            "arn:aws:sts::{ACCOUNT}:assumed-role/{}/{}",
            row.role_name, row.session_name
        );
        let (named, expected) = match row.names_the_session {
            true => (
                session_arn.clone(),
                format!("{role_id}:{}", row.session_name),
            ),
            false => (role_arn.clone(), role_id.clone()),
        };
        // Two statements: the one the rule is about, and one naming values this account is not
        // the authority on, which the read must report exactly as they were written.
        let queue = format!("read-back-{index}");
        let queue_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{queue}");
        let document = json!({
            "Version": POLICY_VERSION,
            "Statement": [
                {
                    "Effect": "Allow",
                    "Principal": {"AWS": named},
                    "Action": "sqs:SendMessage",
                    "Resource": queue_arn,
                },
                {
                    "Effect": "Allow",
                    "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
                    "Action": "sqs:GetQueueAttributes",
                    "Resource": queue_arn,
                },
                {
                    "Effect": "Deny",
                    "Principal": {"AWS": "*"},
                    "Action": "sqs:DeleteQueue",
                    "Resource": queue_arn,
                },
            ],
        })
        .to_string();
        let created = served_sqs(
            &router,
            OWNER_KEY,
            row.case,
            "CreateQueue",
            &json!({"QueueName": queue, "Attributes": {"Policy": document}}),
        )
        .await;
        let url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: CreateQueue answered {created}", row.case))
            .to_string();

        // While the role stands, the read reports the ARNs the caller submitted.
        let reported = principal_values(&reported_policy(&router, row.case, &url).await);
        let untouched = vec![format!("arn:aws:iam::{ACCOUNT}:root"), "*".to_string()];
        assert_eq!(
            reported,
            [vec![named.clone()], untouched.clone()].concat(),
            "case {:?}: while the role stands the read must report the ARNs submitted, got \
             {reported:?}",
            row.case
        );

        withdraw_role(&router, row.case, row.role_name, false).await;

        let reported = principal_values(&reported_policy(&router, row.case, &url).await);
        assert_eq!(
            reported,
            [vec![expected.clone()], untouched].concat(),
            "case {:?}: expected the deleted role's unique id {expected:?} and every other \
             value untouched, got {reported:?}",
            row.case
        );
    }
}
