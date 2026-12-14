// SPDX-License-Identifier: CC0-1.0

//! Driving this service as a LEAST-PRIVILEGE principal: the IAM role, its inline policy and
//! the STS session a suite signs with.
//!
//! One harness rather than one per suite: a suite whose rule is about what the policies in
//! force let a caller do takes the emulator and these helpers from here, so the way a role is
//! made, given a document and assumed is described once. The emulator is DynamoDB beside IAM
//! and STS over ONE shared engine — the role lives in IAM's store and its session credential
//! is minted by STS, exactly as `core/router` assembles the three.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account every generated emulator presents.
pub const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region the suites that use this harness sign for.
pub const REGION: &str = "us-east-1";

/// The long-term key every emulator publishes, which is the account's own credential.
pub const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// The session name every `AssumeRole` here asks for, which is the last segment of the
/// assumed-role ARN a refusal names.
pub const SESSION: &str = "probe";

/// The policy-language version every document here states.
pub const POLICY_VERSION: &str = "2012-10-17";

/// The emulator the suites drive: DynamoDB, IAM and STS over ONE engine.
pub fn emulator_with_iam() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Unsigned requests: the `Authorization` header below still names the Region and the
    // access key id, which is what the service reads the caller's identity from.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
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

/// A SigV4 `Authorization` header whose credential scope names `signing_name` and whose
/// credential is `access_key_id`.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
    )
}

/// Send one DynamoDB operation as `access_key_id`, answering its status and parsed body.
pub async fn ddb_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("DynamoDB_20120810.{operation}"))
        .header("authorization", authorization(access_key_id, "dynamodb"))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// [`ddb_as`] for a call that must be served, answering its parsed body.
pub async fn ddb_ok_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: Value,
) -> Value {
    let (status, answered) = ddb_as(router, access_key_id, operation, body.clone()).await;
    assert_eq!(
        status, 200,
        "{operation} {body} must be served, got {status} with {answered}"
    );
    answered
}

/// Post one awsQuery form body to `signing_name` as the account's own credential.
async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(AMBIENT_KEY, signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Percent-encode one `application/x-www-form-urlencoded` component through the maintained
/// encoder rather than by hand.
fn form_encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The text of the first `<name>…</name>` element of an XML body.
fn element(case: &str, body: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let (_, rest) = body
        .split_once(&open)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry <{name}>, got {body}"));
    let (text, _) = rest
        .split_once(&close)
        .unwrap_or_else(|| panic!("case {case:?}: <{name}> must be closed, got {body}"));
    text.to_string()
}

/// A trust policy letting the account assume the role.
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

/// Make one IAM role carrying `document` (when it carries one), assume it, and answer the
/// access key id of the session STS minted — the credential a least-privilege caller signs
/// with.
pub async fn assumed_session(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    document: Option<&str>,
) -> String {
    let (status, body) = query(
        router,
        "iam",
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
            form_encode(role),
            form_encode(&trust_policy())
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) must answer 200, got {status} with {body}"
    );
    let role_arn = element(case, &body, "Arn");
    if let Some(document) = document {
        let (status, body) = query(
            router,
            "iam",
            format!(
                "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=probe&\
                 PolicyDocument={}",
                form_encode(role),
                form_encode(document)
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} with {body}"
        );
    }
    let (status, body) = query(
        router,
        "sts",
        format!(
            "Action=AssumeRole&Version=2011-06-15&RoleArn={}&RoleSessionName={SESSION}",
            form_encode(&role_arn)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn}) must answer 200, got {status} with {body}"
    );
    element(case, &body, "AccessKeyId")
}

/// One identity-based statement list, as a document.
pub fn policy(statements: Value) -> String {
    json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
}

/// One `Allow` of `actions` on `resources`.
pub fn allow(actions: Value, resources: Value) -> String {
    policy(json!([{"Effect": "Allow", "Action": actions, "Resource": resources}]))
}

/// The ARN of one table of this account in [`REGION`].
pub fn table_arn(name: &str) -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/{name}")
}

/// The ARN of one secondary index of that table — a resource of its own in this service's
/// IAM namespace.
pub fn index_arn(table: &str, index: &str) -> String {
    format!("{}/index/{index}", table_arn(table))
}

/// The ARN of the account's whole table namespace in [`REGION`].
pub fn table_namespace() -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/*")
}

/// The principal an assumed-role session of `role` speaks for, as `sts:GetCallerIdentity`
/// reports it and a refusal names it.
pub fn session_principal(role: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION}")
}

/// The sentence AWS refuses an unauthorized request with.
pub fn refusal(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}"
    )
}

/// The reason clause of an implicit deny: nothing grants the action at all.
pub fn no_grant(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}
