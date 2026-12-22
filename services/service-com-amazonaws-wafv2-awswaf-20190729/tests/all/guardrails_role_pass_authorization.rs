// SPDX-License-Identifier: CC0-1.0

//! Who may hand WAF an Amazon Bedrock Guardrails role — end to end over the wire.
//!
//! The rule under test: a web ACL save that configures the AI security rule group with a
//! `BedrockGuardrails` role asks WAF to act AS that role ("the IAM role that WAF uses to
//! call Amazon Bedrock Guardrails for the rule group"), which is the IAM action
//! `iam:PassRole` performed on the ROLE and not anything WAF publishes — "to pass a role to
//! a service, a user must have permission to pass the role to the service". So a caller
//! whose identity-based policies allow it to write the web ACL but say nothing about
//! `iam:PassRole` for the role its rules name is refused with the AWS-common
//! `AccessDeniedException` carrying IAM's own sentence, and NOTHING of the request is
//! applied: a refused create stores no web ACL and a refused update leaves every member of
//! the stored one — its rules, its default action and its lock token — exactly as it was.
//! A configuration that names no role hands nothing over and is decided by nothing here.
//!
//! The decision is the real one: the principals below are IAM's OWN records, written
//! through IAM's own operations over the same engine (`CreateRole` + `PutRolePolicy`), and
//! the evaluation is `service_common::iam_authorization`, shared with every other service
//! that authorizes.
//!
//! The tables span what the rule generalises over rather than the one reported call: both
//! operations that save a rule list (`CreateWebACL`, `UpdateWebACL`), every
//! `BedrockGuardrails` alternative (the one that names no role and both that name one),
//! the number of roles one request hands over, and what the caller's policies say about
//! `iam:PassRole` (nothing at all, every resource, exactly that role, this account's roles
//! by a wildcard, another role, a grant conditioned on the service the role goes to, that
//! condition naming another service, and an explicit deny beside a wildcard allow).

use serde_json::{json, Value};

use crate::ai_security_rule_group::{ai_security_rule, create_body, role_arn};
use crate::protected_resource_association_authorization::{
    allow, assert_access_denied, no_policy_allows, not_authorized, put_role_policy, role_session,
    Principal, EXPLICIT_DENY,
};
use crate::web_acl_lifecycle::{visibility, Waf};

/// The namespace every web ACL below lives in.
const SCOPE: &str = "REGIONAL";

/// The IAM action handing a role to a service performs, taken from the gate that asks about
/// it so a rename there fails here rather than silently testing another action.
const PASS_ROLE: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::service::pass_role::PASS_ROLE_ACTION;

/// The condition key AWS publishes for that action: the service a role is being handed to.
const PASSED_TO_SERVICE: &str = "iam:PassedToService";

/// The service principal WAF assumes a guardrails role as — the value the condition key
/// above carries for a hand-over to this service.
const WAF_SERVICE_PRINCIPAL: &str =
    service_com_amazonaws_wafv2_awswaf_20190729::service::management_events::EVENT_SOURCE;

/// Every WAF action on every resource: what each caller below holds for the SAVE itself, so
/// the only thing a refused row lacks is the permission to hand the role over.
fn waf_editor() -> String {
    allow(json!("wafv2:*"), json!("*"))
}

/// A grant of `PASS_ROLE` on `resource`, held under `condition` where the row states one.
fn allow_pass_role(resource: Value, condition: Option<Value>) -> String {
    let mut statement = json!({
        "Effect": "Allow",
        "Action": PASS_ROLE,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
}

/// An explicit deny of `PASS_ROLE` on `resource`.
fn deny_pass_role(resource: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Deny", "Action": PASS_ROLE, "Resource": resource }],
    })
    .to_string()
}

/// A `StringEquals` clause over [`PASSED_TO_SERVICE`].
fn passed_to(service_principal: &str) -> Value {
    json!({ "StringEquals": { PASSED_TO_SERVICE: service_principal } })
}

/// The `BedrockGuardrails` alternative that inspects requests with `role`.
fn request_only(role: &str) -> Value {
    json!({ "ProtectRequestOnly": { "RoleArn": role } })
}

/// The alternative that inspects requests and responses with `role`.
fn request_and_response(role: &str) -> Value {
    json!({ "ProtectRequestAndResponse": { "RoleArn": role } })
}

/// The alternative that turns the guardrails off, which names no role.
fn disabled() -> Value {
    json!({ "Disable": {} })
}

/// A role session holding `policies`, named after `label` so each row drives its own
/// principal.
async fn caller_holding(
    waf: &Waf,
    engine: &::std::sync::Arc<::engine::InMemoryEngine>,
    label: &str,
    policies: &[String],
) -> Principal {
    role_session(
        waf,
        engine,
        &format!("waf-passer-{label}"),
        "/emulator/",
        &format!("passer{label}"),
        policies,
    )
    .await
}

/// The names `ListWebACLs` reports in `SCOPE`, read with the account's own credential so
/// what a refused caller did or did not store is observed independently of its permissions.
async fn listed_names(waf: &Waf) -> Vec<String> {
    let listed = waf.ok("ListWebACLs", json!({ "Scope": SCOPE })).await;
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

/// RULE: creating a web ACL whose rules name a guardrails role is allowed only where the
/// caller's identity-based policies allow `iam:PassRole` on that role — and a refused
/// create stores nothing.
///
/// One row per thing the rule generalises over in the POLICIES: every row drives the same
/// save of the same configuration naming the same role, so the only difference between a
/// served row and a refused one is the decision.
#[tokio::test]
async fn creating_a_web_acl_that_hands_over_a_role_needs_pass_role() {
    let (waf, engine) = Waf::mounting_iam();
    let handed = role_arn("waf-guardrails-handed");
    let another = role_arn("waf-guardrails-other");
    let every_role_of_this_account = format!("arn:aws:iam::{}:role/*", ::engine::emulator_account_id());

    // (case, what the caller holds beside every WAF action, whether the save is served)
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        ("a caller holding no iam:PassRole at all", Vec::new(), false),
        (
            "a caller allowed iam:PassRole on every resource",
            vec![allow_pass_role(json!("*"), None)],
            true,
        ),
        (
            "a caller allowed iam:PassRole on exactly the role it hands over",
            vec![allow_pass_role(json!(&handed), None)],
            true,
        ),
        (
            "a caller allowed iam:PassRole on this account's roles by a wildcard",
            vec![allow_pass_role(json!(every_role_of_this_account), None)],
            true,
        ),
        (
            "a caller allowed iam:PassRole on another role only",
            vec![allow_pass_role(json!(&another), None)],
            false,
        ),
        (
            "a grant conditioned on the service the role is handed to",
            vec![allow_pass_role(
                json!("*"),
                Some(passed_to(WAF_SERVICE_PRINCIPAL)),
            )],
            true,
        ),
        (
            "that condition naming another service",
            vec![allow_pass_role(
                json!("*"),
                Some(passed_to("bedrock.amazonaws.com")),
            )],
            false,
        ),
        (
            "a caller allowed everything and denied iam:PassRole on that role",
            vec![allow(json!("*"), json!("*")), deny_pass_role(json!(&handed))],
            false,
        ),
    ];

    for (index, (case, pass_role, served)) in rows.iter().enumerate() {
        let mut policies = vec![waf_editor()];
        policies.extend(pass_role.iter().cloned());
        let caller = caller_holding(&waf, &engine, &index.to_string(), &policies).await;
        let name = format!("guardrails-create-{index}");
        let rules = json!([ai_security_rule("ai-security", request_only(&handed))]);
        let (status, body) = waf
            .call_as(
                &caller.access_key_id,
                "CreateWebACL",
                create_body(SCOPE, &name, rules),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the save must be served, got {status} with {body}"
            );
            assert!(
                body["Summary"]["Id"].is_string(),
                "case {case:?}: the served save must answer the web ACL's Summary, got {body}"
            );
        } else {
            assert_access_denied(case, status, &body);
            assert!(
                body.get("Summary").is_none(),
                "case {case:?}: a refused save must answer no Summary, got {body}"
            );
            let names = listed_names(&waf).await;
            assert!(
                !names.contains(&name),
                "case {case:?}: the refused save must store nothing, got {names:?}"
            );
        }
    }
}

/// RULE: the decision is about the ROLE the configuration names, so a configuration that
/// names none hands nothing over and a request is accepted or refused as a WHOLE — every
/// role it names has to be one the caller may pass.
#[tokio::test]
async fn the_gate_is_about_the_roles_the_configuration_names() {
    let (waf, engine) = Waf::mounting_iam();
    let granted = role_arn("waf-guardrails-granted");
    let withheld = role_arn("waf-guardrails-withheld");
    // The caller may write any web ACL, and may hand over exactly ONE of the two roles.
    let caller = caller_holding(
        &waf,
        &engine,
        "kinds",
        &[waf_editor(), allow_pass_role(json!(&granted), None)],
    )
    .await;

    // (case, the rules the save carries, whether the save is served)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a configuration that names no role",
            json!([ai_security_rule("ai-security", disabled())]),
            true,
        ),
        (
            "requests inspected by the role the grant names",
            json!([ai_security_rule("ai-security", request_only(&granted))]),
            true,
        ),
        (
            "requests inspected by a role the grant withholds",
            json!([ai_security_rule("ai-security", request_only(&withheld))]),
            false,
        ),
        (
            "requests and responses inspected by the role the grant names",
            json!([ai_security_rule(
                "ai-security",
                request_and_response(&granted)
            )]),
            true,
        ),
        (
            "requests and responses inspected by a role the grant withholds",
            json!([ai_security_rule(
                "ai-security",
                request_and_response(&withheld)
            )]),
            false,
        ),
        (
            "two rules naming the granted role twice",
            json!([
                ai_security_rule("ai-security", request_only(&granted)),
                ai_security_rule("ai-security-too", request_and_response(&granted)),
            ]),
            true,
        ),
        (
            "two rules, one of them naming a withheld role",
            json!([
                ai_security_rule("ai-security", request_only(&granted)),
                ai_security_rule("ai-security-too", request_only(&withheld)),
            ]),
            false,
        ),
        (
            "a rule naming no role beside one naming a withheld role",
            json!([
                ai_security_rule("ai-security", disabled()),
                ai_security_rule("ai-security-too", request_only(&withheld)),
            ]),
            false,
        ),
    ];

    for (index, (case, rules, served)) in rows.iter().enumerate() {
        let name = format!("guardrails-kinds-{index}");
        // Two rules in one web ACL cannot share a priority, so each one is given its own.
        let mut numbered = rules.clone();
        if let Some(list) = numbered.as_array_mut() {
            for (priority, rule) in list.iter_mut().enumerate() {
                rule["Priority"] = json!(priority);
            }
        }
        let (status, body) = waf
            .call_as(
                &caller.access_key_id,
                "CreateWebACL",
                create_body(SCOPE, &name, numbered),
            )
            .await;
        let names = listed_names(&waf).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the save must be served, got {status} with {body}"
            );
            assert!(
                names.contains(&name),
                "case {case:?}: the served save must be stored, got {names:?}"
            );
        } else {
            assert_access_denied(case, status, &body);
            assert!(
                !names.contains(&name),
                "case {case:?}: the refused save must store nothing, got {names:?}"
            );
        }
    }
}

/// RULE: the refusal is IAM's own sentence — the principal that signed, `iam:PassRole`, the
/// ARN of the ROLE the request named, and which of IAM's rules refused the hand-over.
///
/// The rows span both of IAM's rules (its default deny and an explicit deny), both
/// operations that save a rule list, and both configuration alternatives that name a role,
/// so the sentence cannot be a per-operation or per-member literal.
#[tokio::test]
async fn the_refusal_is_iams_sentence_about_the_role_the_request_named() {
    let (waf, engine) = Waf::mounting_iam();
    // A web ACL naming no role, created by the account: what the update rows rewrite.
    let created = waf
        .ok(
            "CreateWebACL",
            create_body(
                SCOPE,
                "guardrails-sentence",
                json!([ai_security_rule("ai-security", disabled())]),
            ),
        )
        .await;
    let id = created["Summary"]["Id"]
        .as_str()
        .expect("Summary.Id")
        .to_string();
    let lock_token = created["Summary"]["LockToken"]
        .as_str()
        .expect("Summary.LockToken")
        .to_string();

    let refused_role = role_arn("waf-guardrails-sentence");
    let update_body = |guardrails: Value| {
        json!({
            "Name": "guardrails-sentence",
            "Scope": SCOPE,
            "Id": &id,
            "LockToken": &lock_token,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility("guardrails-sentence"),
            "Rules": [ai_security_rule("ai-security", guardrails)],
        })
    };

    // (case, the operation, the request, the caller's policies, the clause IAM closes with)
    let rows: Vec<(&str, &str, Value, Vec<String>, String)> = vec![
        (
            "a create no policy allows the hand-over for",
            "CreateWebACL",
            create_body(
                SCOPE,
                "guardrails-sentence-create",
                json!([ai_security_rule("ai-security", request_only(&refused_role))]),
            ),
            vec![waf_editor()],
            no_policy_allows(PASS_ROLE),
        ),
        (
            "a create an explicit deny refuses",
            "CreateWebACL",
            create_body(
                SCOPE,
                "guardrails-sentence-denied",
                json!([ai_security_rule(
                    "ai-security",
                    request_and_response(&refused_role)
                )]),
            ),
            vec![allow(json!("*"), json!("*")), deny_pass_role(json!("*"))],
            EXPLICIT_DENY.to_string(),
        ),
        (
            "an update no policy allows the hand-over for",
            "UpdateWebACL",
            update_body(request_only(&refused_role)),
            vec![waf_editor()],
            no_policy_allows(PASS_ROLE),
        ),
        (
            "an update an explicit deny refuses",
            "UpdateWebACL",
            update_body(request_and_response(&refused_role)),
            vec![allow(json!("*"), json!("*")), deny_pass_role(json!("*"))],
            EXPLICIT_DENY.to_string(),
        ),
    ];

    for (index, (case, operation, request, policies, reason)) in rows.iter().enumerate() {
        let caller = caller_holding(&waf, &engine, &format!("sentence{index}"), policies).await;
        let (status, body) = waf
            .call_as(&caller.access_key_id, operation, request.clone())
            .await;
        assert_access_denied(case, status, &body);
        assert_eq!(
            body["Message"].as_str().unwrap_or_default(),
            not_authorized(&caller.arn, PASS_ROLE, &refused_role, reason),
            "case {case:?}: expected IAM's refusal sentence about the role, got {body}"
        );
    }
}

/// RULE: the decision is taken before any member of an update is applied, so a refused
/// update changes nothing a later caller sees — and the identical request is served once
/// the caller may hand that role over.
#[tokio::test]
async fn a_refused_update_applies_no_part_of_it() {
    let (waf, engine) = Waf::mounting_iam();
    let name = "guardrails-atomic";
    let handed = role_arn("waf-guardrails-atomic");
    let rules_before = json!([ai_security_rule("ai-security", disabled())]);
    let created = waf
        .ok(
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
        .expect("Summary.Id")
        .to_string();
    let lock_token = created["Summary"]["LockToken"]
        .as_str()
        .expect("Summary.LockToken")
        .to_string();

    // An editor that may rewrite the web ACL and holds no grant to hand the role over.
    let editor_role = "waf-passer-atomic";
    let editor = role_session(
        &waf,
        &engine,
        editor_role,
        "/emulator/",
        "acl-editor",
        &[waf_editor()],
    )
    .await;

    // The update switches the default action AND the guardrails configuration at once.
    let update = json!({
        "Name": name,
        "Scope": SCOPE,
        "Id": &id,
        "LockToken": &lock_token,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [ai_security_rule("ai-security", request_only(&handed))],
    });
    let case = "an update naming a role the editor may not hand over";
    let (status, body) = waf
        .call_as(&editor.access_key_id, "UpdateWebACL", update.clone())
        .await;
    assert_access_denied(case, status, &body);
    assert!(
        body.get("NextLockToken").is_none(),
        "case {case:?}: a refused update must answer no NextLockToken, got {body}"
    );

    // Read back with the account's own credential: not one member of the refused update
    // was applied, and the lock token did not rotate.
    let reported = waf
        .ok("GetWebACL", json!({ "Name": name, "Scope": SCOPE, "Id": &id }))
        .await;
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

    // Granted `iam:PassRole` on exactly that role, the IDENTICAL request is served and the
    // configuration it names is stored.
    put_role_policy(
        &waf,
        editor_role,
        "pass-the-guardrails-role",
        &allow_pass_role(json!(&handed), None),
    )
    .await;
    let served = "the identical update, once the hand-over is granted";
    let (status, body) = waf
        .call_as(&editor.access_key_id, "UpdateWebACL", update)
        .await;
    assert_eq!(
        status, 200,
        "case {served:?}: the update must be served, got {status} with {body}"
    );
    assert!(
        body["NextLockToken"].is_string(),
        "case {served:?}: the served update must answer a NextLockToken, got {body}"
    );
    let reported = waf
        .ok("GetWebACL", json!({ "Name": name, "Scope": SCOPE, "Id": &id }))
        .await;
    assert_eq!(
        reported["WebACL"]["Rules"],
        json!([ai_security_rule("ai-security", request_only(&handed))]),
        "case {served:?}: the stored rules must be the ones the update named, got {reported}"
    );
    assert_eq!(
        reported["WebACL"]["DefaultAction"],
        json!({ "Allow": {} }),
        "case {served:?}: the stored default action must be the updated one, got {reported}"
    );
}
