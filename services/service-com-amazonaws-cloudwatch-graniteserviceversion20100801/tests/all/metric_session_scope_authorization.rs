// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SESSION POLICIES a temporary credential was minted with, with IAM
//! and the token service mounted beside this one on ONE engine — so the scope a call is capped
//! by is the one the mint recorded.
//!
//! RULE: "the resulting session's permissions are the intersection of the role's
//! identity-based policies and the session policies" (`sts:AssumeRole`), so a call signed with
//! a credential a mint SCOPED is served only where the role's own documents allow it AND the
//! scope allows it too: an action the scope leaves out is withheld even where the role permits
//! it, and an action the scope denies outright is withheld whatever the role says. The refusal
//! is the same HTTP 403 `AccessDenied` as every other authorization refusal of this service,
//! and its reason clause names the SCOPE that withheld the call rather than the role's own
//! documents. A credential no mint scoped is capped by nothing and keeps being served.
//!
//! The rows span what the rule generalises over: which operation is asked for (a read the
//! scope names and one it does not), what the scope says about it (an `Allow` of it alone, an
//! explicit `Deny` of it beside an `Allow` of everything, and no scope at all) and which of
//! this service's protocols the call arrives in.

use serde_json::json;

use super::metric_identity_authorization::{
    body_of, call_as, emulator, setup_query, statement, xml_element, ACCESS_DENIED, ACCOUNT_KEY,
    DENIED_STATUS, NAMESPACE,
};

/// The `RoleSessionName` every mint here asks for — the last segment of the assumed-role ARN a
/// refusal names as the principal.
const SESSION: &str = "scoped-probe";

/// The one action every scope below names, and the read it admits.
const SCOPED_ACTION: &str = "cloudwatch:GetMetricData";

/// The operation that action is, as a call names it.
const SCOPED_OPERATION: &str = "GetMetricData";

/// An action of this service the scopes below do NOT name, and the read it would admit.
const UNSCOPED_ACTION: &str = "cloudwatch:ListMetrics";

/// The operation that action is.
const UNSCOPED_OPERATION: &str = "ListMetrics";

/// One session of a role the account holds: the access key id it signs with, and the ARN a
/// refusal must blame it by.
struct ScopedSession {
    access_key_id: String,
    arn: String,
}

/// Create a role carrying `role_policy`, assume it with `session_policy` as the session policy
/// the mint passes, and answer the credential that mint vended.
async fn scoped_session(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_name: &str,
    role_policy: &str,
    session_policy: Option<&str>,
) -> ScopedSession {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    setup_query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    setup_query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", role_policy.to_string()),
        ],
    )
    .await;
    let mut params = vec![
        ("RoleArn", format!("arn:aws:iam::{account}:role/{role_name}")),
        ("RoleSessionName", SESSION.to_string()),
    ];
    if let Some(policy) = session_policy {
        params.push(("Policy", policy.to_string()));
    }
    let assumed = setup_query(router, "sts", "2011-06-15", "AssumeRole", &params).await;
    ScopedSession {
        access_key_id: xml_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
        arn: xml_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
    }
}

/// A document allowing every action of this service, so the ROLE is never what withholds a
/// call below and the scope is the only thing that can.
fn every_action_of_this_service() -> String {
    statement("Allow", "cloudwatch:*", "*")
}

/// The reason clause a refusal carries when the scope STATES NOTHING about the action, as IAM
/// words it. Spelled here independently of the crates under test, so this suite pins the
/// sentence and not only its composition.
fn no_session_policy_allows(action: &str) -> String {
    format!("because no session policy allows the {action} action")
}

/// The reason clause a refusal carries when the scope DENIES the action outright.
const SESSION_POLICY_EXPLICIT_DENY: &str = "with an explicit deny in a session policy";

/// The whole sentence a refused call answers with: the principal, the action and the reason
/// clause. An action IAM judges over every resource addresses no single resource, so the
/// sentence names none.
fn denial(principal: &str, action: &str, reason: &str) -> String {
    format!("User: {principal} is not authorized to perform: {action} {reason}")
}

#[tokio::test]
async fn a_scoped_credential_is_capped_by_the_session_policy_its_mint_passed() {
    let router = emulator();
    // Rows differ along WHAT the scope says about the action asked for: an `Allow` of one
    // action alone (so the other falls to the scope's default deny), the same `Allow` beside an
    // explicit `Deny` of the other, and no scope at all.
    let allow_one = json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": [SCOPED_ACTION], "Resource": "*"}],
    })
    .to_string();
    let allow_one_deny_other = json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": "cloudwatch:*", "Resource": "*"},
            {"Effect": "Deny", "Action": [UNSCOPED_ACTION], "Resource": "*"},
        ],
    })
    .to_string();

    for (case, role, scope, refusal) in [
        (
            "a scope allowing the one action asked for",
            "cw-scope-allow-one",
            Some(allow_one.as_str()),
            Some(no_session_policy_allows(UNSCOPED_ACTION)),
        ),
        (
            "a scope denying the other action outright",
            "cw-scope-deny-other",
            Some(allow_one_deny_other.as_str()),
            Some(SESSION_POLICY_EXPLICIT_DENY.to_string()),
        ),
        ("no scope at all", "cw-scope-none", None, None),
    ] {
        let session = scoped_session(&router, role, &every_action_of_this_service(), scope).await;

        // The action the scope names is served: the role allows it and the scope allows it.
        let (status, answered) = call_as(
            &router,
            &session.access_key_id,
            SCOPED_OPERATION,
            &body_of(SCOPED_OPERATION),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {SCOPED_OPERATION} to be served, got {status} {answered}"
        );

        // The action it does not is withheld, even though the role allows every action of this
        // service — unless nothing scoped the credential at all.
        let (status, answered) = call_as(
            &router,
            &session.access_key_id,
            UNSCOPED_OPERATION,
            &body_of(UNSCOPED_OPERATION),
        )
        .await;
        let Some(reason) = refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {UNSCOPED_OPERATION} to be served for a credential no \
                 mint scoped, got {status} {answered}"
            );
            continue;
        };
        assert_eq!(
            (status, answered["__type"].as_str()),
            (DENIED_STATUS, Some(ACCESS_DENIED)),
            "case {case:?}: expected {UNSCOPED_OPERATION} to be refused {DENIED_STATUS} \
             {ACCESS_DENIED}, got {status} {answered}"
        );
        let message = answered["message"].as_str().unwrap_or_default();
        assert_eq!(
            message,
            denial(&session.arn, UNSCOPED_ACTION, &reason),
            "case {case:?}: expected the refusal to name the scope that withheld the call, got \
             {message:?}"
        );
    }
}

#[tokio::test]
async fn the_scoped_refusal_is_rendered_in_the_protocol_the_call_arrived_in() {
    let router = emulator();
    let scope = json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": [SCOPED_ACTION], "Resource": "*"}],
    })
    .to_string();
    let session = scoped_session(
        &router,
        "cw-scope-query",
        &every_action_of_this_service(),
        Some(&scope),
    )
    .await;

    // The awsQuery protocol, which is the one an AWS SDK calls this service in.
    let body = format!(
        "Action={UNSCOPED_OPERATION}&Version=2010-08-01&Namespace={}",
        NAMESPACE.replace('/', "%2F")
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "monitoring.us-east-1.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={}/20260101/us-east-1/monitoring/aws4_request, \
                 SignedHeaders=host, Signature=not-verified",
                session.access_key_id
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        (status, xml_element(&answered, "Code").as_deref()),
        (DENIED_STATUS, Some(ACCESS_DENIED)),
        "case \"a query call outside the scope\": expected {DENIED_STATUS} {ACCESS_DENIED}, got \
         {status} {answered}"
    );
    assert_eq!(
        xml_element(&answered, "Message").as_deref(),
        Some(
            denial(
                &session.arn,
                UNSCOPED_ACTION,
                &no_session_policy_allows(UNSCOPED_ACTION),
            )
            .as_str()
        ),
        "case \"a query call outside the scope\": expected the scope's own refusal, got \
         {answered}"
    );

    // And the account's own published credential, which no mint scoped, is served.
    let (status, answered) = call_as(
        &router,
        ACCOUNT_KEY,
        UNSCOPED_OPERATION,
        &body_of(UNSCOPED_OPERATION),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the account's own credential\": expected it to be served, got {status} {answered}"
    );
}
