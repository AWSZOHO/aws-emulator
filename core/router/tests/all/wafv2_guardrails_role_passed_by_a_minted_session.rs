// SPDX-License-Identifier: CC0-1.0

//! Handing WAF an Amazon Bedrock Guardrails role from a credential the TOKEN SERVICE minted,
//! on the emulator as it is assembled.
//!
//! RULE: **a web ACL save whose rules configure the AI security managed rule group with a
//! `BedrockGuardrails` role asks WAF to act AS that role, which is `iam:PassRole` performed
//! on the ROLE — an action of IAM's own namespace, decided separately from the permission to
//! write the web ACL — so the save is served only where the identity-based policies in force
//! on the principal that SIGNED allow that action on every role its rules name, and is
//! otherwise refused with the AWS-common `AccessDeniedException` carrying IAM's own sentence,
//! with NOTHING of the request applied. The alternative that turns the guardrails off names
//! no role, hands nothing over, and is decided by nothing here.**
//!
//! Only a cross-service suite can pin this over the path a client really takes: the role and
//! its inline documents are IAM's OWN records, written through `CreateRole` and
//! `PutRolePolicy`, and the credential that signs the WAFv2 call is one the token service
//! MINTED through `AssumeRole` — so the principal a refusal blames is the session ARN STS
//! reported for that credential rather than an identity any one service made up. The service's
//! own suites write the session record directly, because reaching the token service from
//! inside that crate is not available to them.
//!
//! The rows differ along what the rule generalises over: which `BedrockGuardrails`
//! alternative the configuration states (the one that names no role and both that name one),
//! what the session's documents say about `iam:PassRole` (nothing at all, every resource,
//! exactly the role handed over, another role only, and an explicit deny beside a wildcard
//! allow), and which of the two operations that save a rule list is called.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_wafv2_awswaf_20190729::state::MANAGED_RULE_GROUP_CATALOGUE;

use crate::query_wire::{element, form_encode};

/// The Region every call below is signed for, and the namespace the web ACLs land in.
const REGION: &str = "us-east-1";
const SCOPE: &str = "REGIONAL";

/// The access key id the SETUP and the read-back legs present: IAM holds no record for it, so
/// it resolves to the account's own identity, which this gate does not bound — the position
/// AWS account root credentials are in.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The AWS-common refusal an authorization failure carries, and the status this `awsJson1_1`
/// endpoint answers every caller refusal under.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The IAM action handing a role to a service performs. It lives in IAM's namespace rather
/// than WAF's, because the resource it is performed on is the ROLE.
const PASS_ROLE: &str = "iam:PassRole";

/// The managed rule group every rule below runs, taken FROM the catalogue this service
/// publishes so a catalogue that stops publishing it fails here with a diagnosis.
const AI_SECURITY_GROUP: &str = "AWSManagedRulesAISecurityRuleSet";

/// The vendor that publishes it (`ManagedRuleGroupStatement$VendorName`).
fn vendor() -> &'static str {
    MANAGED_RULE_GROUP_CATALOGUE
        .iter()
        .find(|group| group.name == AI_SECURITY_GROUP)
        .map(|group| group.vendor_name)
        .unwrap_or_else(|| panic!("the published catalogue must list {AI_SECURITY_GROUP}"))
}

/// A principal a WAFv2 call is signed as: the key id it presents, and the ARN a refusal must
/// blame it by — which, for a session, is the one the token service reported for it.
#[derive(Debug)]
struct Principal {
    access_key_id: String,
    arn: String,
}

/// The emulator these rows drive: WAFv2 beside the IAM that holds the roles and documents and
/// the STS that mints the sessions, over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: every call carries a credential scope so
    // the router can name the target service, and the key id is what resolves the caller.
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
    router.register_service(
        service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, presented under
/// `access_key_id`.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One WAFv2 call, signed with `access_key_id`, answered with its status and parsed body.
async fn waf(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let host = format!("wafv2.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSWAF_20190729.{operation}"))
        .header("authorization", authorization(access_key_id, "wafv2"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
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

/// One WAFv2 call signed as the ACCOUNT, which has to succeed: the setup and read-back legs.
async fn waf_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = waf(router, ACCOUNT_KEY, operation, body).await;
    assert_eq!(
        status, 200,
        "setup: {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One awsQuery setup call to IAM or STS, signed as the account, which has to succeed.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{signing_name}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(ACCOUNT_KEY, signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: {action} must answer 200, got {status} with {text}"
    );
    text
}

/// The ARN of this account's role `name` — the form `BedrockGuardrailsRequestOnly$RoleArn`
/// fixes, the role being "in the same Amazon Web Services account as the web ACL".
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// Create the IAM role `role_name` carrying `policies` as its inline documents, assume it
/// through the token service, and answer the credential that session is presented by.
async fn assumed_session(
    router: &MultiServiceRouter,
    role_name: &str,
    session_name: &str,
    policies: &[String],
) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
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
    for (index, policy) in policies.iter().enumerate() {
        put_role_policy(router, role_name, &format!("inline-{index}"), policy).await;
    }
    let assumed = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(role_name)),
            ("RoleSessionName", session_name.to_string()),
        ],
    )
    .await;
    Principal {
        access_key_id: element(&assumed, "AccessKeyId"),
        arn: element(&assumed, "Arn"),
    }
}

/// Put one more inline document on `role_name`, through IAM's own operation.
async fn put_role_policy(
    router: &MultiServiceRouter,
    role_name: &str,
    policy_name: &str,
    document: &str,
) {
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", policy_name.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
}

/// A policy document whose one statement states `effect` for `action` on `resource`.
fn statement(effect: &str, action: Value, resource: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": action, "Resource": resource }],
    })
    .to_string()
}

/// Every WAF action on every resource: what each session below holds for the SAVE itself, so
/// the only thing a refused row lacks is the permission to hand the role over.
fn waf_editor() -> String {
    statement("Allow", json!("wafv2:*"), json!("*"))
}

/// The `VisibilityConfig` a web ACL and a rule each carry.
fn visibility(metric: &str) -> Value {
    json!({
        "SampledRequestsEnabled": false,
        "CloudWatchMetricsEnabled": false,
        "MetricName": metric,
    })
}

/// A rule RUNNING the AI security rule group with `guardrails` as its configuration. A rule
/// that runs a rule group carries `OverrideAction` rather than `Action`.
fn ai_security_rule(guardrails: Value) -> Value {
    json!({
        "Name": "ai-security",
        "Priority": 0,
        "Statement": {
            "ManagedRuleGroupStatement": {
                "VendorName": vendor(),
                "Name": AI_SECURITY_GROUP,
                "ManagedRuleGroupConfigs": [{
                    "AWSManagedRulesAISecurityRuleSet": { "BedrockGuardrails": guardrails }
                }],
            }
        },
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility("ai-security"),
    })
}

/// The `CreateWebACL` body carrying `rules`.
fn create_body(name: &str, rules: Value) -> Value {
    json!({
        "Name": name,
        "Scope": SCOPE,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": rules,
    })
}

/// The sentence IAM refuses an identity-based authorization failure with, when no readable
/// statement allows the action — its DEFAULT deny.
fn no_policy_allows(principal: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {PASS_ROLE} on resource: {resource} \
         because no identity-based policy allows the {PASS_ROLE} action"
    )
}

/// Assert that `body` answered at `status` is this endpoint's authorization refusal.
fn assert_access_denied(case: &str, status: u16, body: &Value) {
    let code = body["__type"].as_str().unwrap_or_default();
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {status} with \
         {body}"
    );
    assert!(
        code.ends_with(ACCESS_DENIED),
        "case {case:?}: expected the error code {ACCESS_DENIED}, got {code:?} in {body}"
    );
}

/// The web ACL names `ListWebACLs` reports, read with the account's own credential so what a
/// refused session did or did not store is observed independently of its permissions.
async fn listed_names(router: &MultiServiceRouter) -> Vec<String> {
    let listed = waf_ok(router, "ListWebACLs", json!({ "Scope": SCOPE })).await;
    listed["WebACLs"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["Name"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a session minted by the token service may save a web ACL running the AI security
/// managed rule group, and may hand WAF the guardrails roles its rules name only where its
/// own IAM documents allow `iam:PassRole` on each of them — a served save storing the
/// configuration it was given, a refused one storing nothing.
#[tokio::test]
async fn a_minted_session_saves_the_ai_security_group_only_where_it_may_pass_its_roles() {
    let router = emulator();
    let handed = role_arn("waf-guardrails-handed");
    let another = role_arn("waf-guardrails-other");

    // (case, the `BedrockGuardrails` stated, what the session holds beside every WAF action,
    //  whether the save is served)
    let rows: Vec<(&str, Value, Vec<String>, bool)> = vec![
        (
            "the guardrails turned off, by a session holding no hand-over grant",
            json!({ "Disable": {} }),
            Vec::new(),
            true,
        ),
        (
            "a role the session holds no hand-over grant for",
            json!({ "ProtectRequestOnly": { "RoleArn": &handed } }),
            Vec::new(),
            false,
        ),
        (
            "a grant on exactly the role handed over",
            json!({ "ProtectRequestOnly": { "RoleArn": &handed } }),
            vec![statement("Allow", json!(PASS_ROLE), json!(&handed))],
            true,
        ),
        (
            "a grant on every resource",
            json!({ "ProtectRequestAndResponse": { "RoleArn": &handed } }),
            vec![statement("Allow", json!(PASS_ROLE), json!("*"))],
            true,
        ),
        (
            "a grant on another role only",
            json!({ "ProtectRequestAndResponse": { "RoleArn": &handed } }),
            vec![statement("Allow", json!(PASS_ROLE), json!(&another))],
            false,
        ),
        (
            "an explicit deny beside a wildcard allow",
            json!({ "ProtectRequestOnly": { "RoleArn": &handed } }),
            vec![
                statement("Allow", json!("*"), json!("*")),
                statement("Deny", json!(PASS_ROLE), json!(&handed)),
            ],
            false,
        ),
    ];

    for (index, (case, guardrails, pass_role, served)) in rows.iter().enumerate() {
        let mut policies = vec![waf_editor()];
        policies.extend(pass_role.iter().cloned());
        let session = assumed_session(
            &router,
            &format!("waf-passer-{index}"),
            &format!("passer{index}"),
            &policies,
        )
        .await;
        let name = format!("guardrails-session-{index}");
        let rules = json!([ai_security_rule(guardrails.clone())]);
        let (status, body) = waf(
            &router,
            &session.access_key_id,
            "CreateWebACL",
            create_body(&name, rules.clone()),
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the save must be served, got {status} with {body}"
            );
            let id = body["Summary"]["Id"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the served save answers Summary.Id, got {body}")
            });
            // Read back with the account's own credential: the managed rule group resolved
            // and its configuration was STORED rather than accepted and dropped.
            let reported = waf_ok(
                &router,
                "GetWebACL",
                json!({ "Name": &name, "Scope": SCOPE, "Id": id }),
            )
            .await;
            assert_eq!(
                reported["WebACL"]["Rules"], rules,
                "case {case:?}: the stored rules must be the ones saved, got {reported}"
            );
        } else {
            assert_access_denied(case, status, &body);
            assert!(
                body.get("Summary").is_none(),
                "case {case:?}: a refused save must answer no Summary, got {body}"
            );
            let names = listed_names(&router).await;
            assert!(
                !names.contains(&name),
                "case {case:?}: the refused save must store nothing, got {names:?}"
            );
        }
    }
}

/// RULE: the refusal is IAM's own sentence about the SIGNING principal — which, for a
/// credential the token service minted, is the session ARN that service reported — the
/// action, and the ARN of the role the request named; and it is taken before any member of
/// the save is applied, so a refused update changes nothing a later caller sees.
#[tokio::test]
async fn the_refusal_blames_the_session_the_token_service_reported_and_applies_nothing() {
    let router = emulator();
    let refused_role = role_arn("waf-guardrails-sentence");

    // A web ACL naming no role, saved by the account: what the update row rewrites.
    let name = "guardrails-sentence";
    let rules_before = json!([ai_security_rule(json!({ "Disable": {} }))]);
    let created = waf_ok(
        &router,
        "CreateWebACL",
        json!({
            "Name": name,
            "Scope": SCOPE,
            "DefaultAction": { "Block": {} },
            "VisibilityConfig": visibility(name),
            "Rules": rules_before.clone(),
        }),
    )
    .await;
    let id = created["Summary"]["Id"]
        .as_str()
        .expect("the setup create answers Summary.Id")
        .to_string();
    let lock_token = created["Summary"]["LockToken"]
        .as_str()
        .expect("the setup create answers Summary.LockToken")
        .to_string();

    // One session that may write any web ACL and holds no hand-over grant at all.
    let editor_role = "waf-passer-sentence";
    let session = assumed_session(&router, editor_role, "sentence", &[waf_editor()]).await;
    assert!(
        session.arn.contains("assumed-role"),
        "setup: the token service must report a session ARN, got {:?}",
        session.arn
    );

    // The update switches the default action AND the guardrails configuration at once.
    let update = json!({
        "Name": name,
        "Scope": SCOPE,
        "Id": &id,
        "LockToken": &lock_token,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [ai_security_rule(json!({ "ProtectRequestOnly": { "RoleArn": &refused_role } }))],
    });

    // (case, the operation, the request it carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a create naming a role the session may not hand over",
            "CreateWebACL",
            create_body(
                "guardrails-sentence-create",
                json!([ai_security_rule(
                    json!({ "ProtectRequestAndResponse": { "RoleArn": &refused_role } })
                )]),
            ),
        ),
        (
            "an update naming a role the session may not hand over",
            "UpdateWebACL",
            update.clone(),
        ),
    ];
    for (case, operation, request) in &rows {
        let (status, body) = waf(&router, &session.access_key_id, operation, request.clone()).await;
        assert_access_denied(case, status, &body);
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            no_policy_allows(&session.arn, &refused_role),
            "case {case:?}: expected IAM's refusal sentence about the role, got {body}"
        );
    }

    // Not one member of the refused update was applied, and the lock token did not rotate.
    let reported = waf_ok(
        &router,
        "GetWebACL",
        json!({ "Name": name, "Scope": SCOPE, "Id": &id }),
    )
    .await;
    let case = "an update naming a role the session may not hand over";
    assert_eq!(
        reported["WebACL"]["DefaultAction"],
        json!({ "Block": {} }),
        "case {case:?}: the stored default action must be the one created, got {reported}"
    );
    assert_eq!(
        reported["WebACL"]["Rules"], rules_before,
        "case {case:?}: the stored rules must be the ones created, got {reported}"
    );
    assert_eq!(
        reported["LockToken"].as_str().unwrap_or_default(),
        lock_token,
        "case {case:?}: the lock token must not rotate, got {reported}"
    );

    // Granted `iam:PassRole` on exactly that role, the IDENTICAL update is served and the
    // configuration it names is stored.
    put_role_policy(
        &router,
        editor_role,
        "pass-the-guardrails-role",
        &statement("Allow", json!(PASS_ROLE), json!(&refused_role)),
    )
    .await;
    let served = "the identical update, once the hand-over is granted";
    let (status, body) = waf(&router, &session.access_key_id, "UpdateWebACL", update).await;
    assert_eq!(
        status, 200,
        "case {served:?}: the update must be served, got {status} with {body}"
    );
    assert!(
        body["NextLockToken"].is_string(),
        "case {served:?}: the served update must answer a NextLockToken, got {body}"
    );
    let reported = waf_ok(
        &router,
        "GetWebACL",
        json!({ "Name": name, "Scope": SCOPE, "Id": &id }),
    )
    .await;
    assert_eq!(
        reported["WebACL"]["Rules"],
        json!([ai_security_rule(
            json!({ "ProtectRequestOnly": { "RoleArn": &refused_role } })
        )]),
        "case {served:?}: the stored rules must be the ones the update named, got {reported}"
    );
}
