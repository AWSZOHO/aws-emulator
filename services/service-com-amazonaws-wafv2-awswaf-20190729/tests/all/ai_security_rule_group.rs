// SPDX-License-Identifier: CC0-1.0

//! The AI security managed rule group: a web ACL that RUNS it, and the Amazon Bedrock
//! Guardrails roles such a web ACL configures it with.
//!
//! Two rules under test:
//!
//! * a `ManagedRuleGroupStatement` naming a group of the catalogue this service publishes
//!   resolves — the AI security rule group is one of them, so a save that runs it with any
//!   of its `BedrockGuardrails` alternatives is accepted and STORED, and reads back with
//!   that configuration intact rather than being refused as a resource that does not
//!   exist;
//! * the guardrails roles the web ACLs of one namespace name between them are a quota of
//!   the account, so a save that would take it past
//!   `MAX_GUARDRAILS_ROLES_PER_SCOPE` DISTINCT roles is refused with the modelled
//!   `WAFLimitsExceededException` and nothing is stored, while a save naming only roles
//!   the namespace already holds is accepted whatever the count.
//!
//! The tables span what each rule generalises over: every alternative of the
//! configuration (the one that names no role and both that name one), both scopes for the
//! resolution, and — for the quota — the count at the bound, one past it, and a save that
//! re-uses a role already configured.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    MANAGED_RULE_GROUP_CATALOGUE, MAX_GUARDRAILS_ROLES_PER_SCOPE,
};

use crate::web_acl_lifecycle::{visibility, Waf};

/// The group every rule below runs: the AI security managed rule group, taken FROM the
/// catalogue this service publishes, so a catalogue that stops publishing it fails here
/// with a diagnosis rather than silently testing nothing.
const AI_SECURITY_GROUP: &str = "AWSManagedRulesAISecurityRuleSet";

/// The vendor that publishes it (`ManagedRuleGroupStatement$VendorName`).
fn vendor() -> &'static str {
    MANAGED_RULE_GROUP_CATALOGUE
        .iter()
        .find(|group| group.name == AI_SECURITY_GROUP)
        .map(|group| group.vendor_name)
        .unwrap_or_else(|| panic!("the published catalogue must list {AI_SECURITY_GROUP}"))
}

/// The ARN of this account's role `name`, in the form
/// `BedrockGuardrailsRequestOnly$RoleArn`'s `@pattern` fixes — "the role must be in the
/// same Amazon Web Services account as the web ACL" (that member's own doc).
pub(crate) fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{name}",
        ::engine::emulator_account_id()
    )
}

/// A rule running the AI security rule group with `guardrails` as its
/// `AWSManagedRulesAISecurityRuleSet` configuration.
///
/// A rule that RUNS a rule group carries `OverrideAction` rather than `Action` ("you can
/// only use this for rule statements that reference a rule group", `OverrideAction`'s own
/// doc), and a `ManagedRuleGroupStatement` is well placed only as a rule's own top-level
/// statement.
pub(crate) fn ai_security_rule(name: &str, guardrails: Value) -> Value {
    json!({
        "Name": name,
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
        "VisibilityConfig": visibility(name),
    })
}

/// The `CreateWebACL` body carrying `rules`, in `scope`.
pub(crate) fn create_body(scope: &str, name: &str, rules: Value) -> Value {
    json!({
        "Name": name,
        "Scope": scope,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": rules,
    })
}

/// RULE: a rule running a published managed rule group resolves, so a web ACL that runs
/// the AI security group is created and stores the configuration it was given.
///
/// The rows span every alternative `BedrockGuardrails` states — the one that turns the
/// guardrails off and names no role, and both that inspect and name one — crossed with
/// both namespaces, because a managed rule group is its vendor's publication and a scope
/// is only the namespace the web ACL lands in.
#[tokio::test]
async fn a_web_acl_runs_the_ai_security_group_in_either_scope() {
    // (case, the `BedrockGuardrails` the configuration states)
    let rows: Vec<(&str, Value)> = vec![
        ("the guardrails turned off", json!({ "Disable": {} })),
        (
            "guardrails inspecting requests",
            json!({ "ProtectRequestOnly": { "RoleArn": role_arn("waf-guardrails-requests") } }),
        ),
        (
            "guardrails inspecting requests and responses",
            json!({
                "ProtectRequestAndResponse": {
                    "RoleArn": role_arn("waf-guardrails-both"),
                }
            }),
        ),
    ];

    for scope in ["REGIONAL", "CLOUDFRONT"] {
        for (index, (case, guardrails)) in rows.iter().enumerate() {
            let waf = Waf::new();
            let name = format!("ai-security-{index}");
            let rules = json!([ai_security_rule("ai-security", guardrails.clone())]);
            let created = waf
                .ok("CreateWebACL", create_body(scope, &name, rules.clone()))
                .await;
            let summary = &created["Summary"];
            let id = summary["Id"].as_str().unwrap_or_else(|| {
                panic!("case {scope}/{case:?}: the create answers Summary.Id, got {created}")
            });
            assert!(
                summary["ARN"]
                    .as_str()
                    .is_some_and(|arn| arn.contains("webacl")),
                "case {scope}/{case:?}: the create answers the web ACL's ARN, got {created}"
            );
            // Read back: the configuration was STORED rather than accepted and dropped.
            let reported = waf
                .ok(
                    "GetWebACL",
                    json!({ "Name": &name, "Scope": scope, "Id": id }),
                )
                .await;
            assert_eq!(
                reported["WebACL"]["Rules"], rules,
                "case {scope}/{case:?}: the stored rules must be the ones created, got {reported}"
            );
        }
    }
}

/// RULE: the DISTINCT guardrails roles the web ACLs of one namespace name are bounded, so
/// the save that would introduce one role too many is refused with
/// `WAFLimitsExceededException` and stores nothing — while every save up to the bound is
/// served.
#[tokio::test]
async fn the_distinct_guardrails_roles_of_a_namespace_are_bounded() {
    let waf = Waf::new();
    let scope = "REGIONAL";
    let request_only = |role: &str| json!({ "ProtectRequestOnly": { "RoleArn": role_arn(role) } });

    // Every save up to the bound names one further distinct role and is served.
    for index in 0..MAX_GUARDRAILS_ROLES_PER_SCOPE {
        let name = format!("ai-security-role-{index}");
        let rules = json!([ai_security_rule(
            "ai-security",
            request_only(&format!("guardrails-{index}"))
        )]);
        let created = waf
            .ok("CreateWebACL", create_body(scope, &name, rules))
            .await;
        assert!(
            created["Summary"]["Id"].is_string(),
            "case \"role {index}\": the save must be served, got {created}"
        );
    }

    // A save naming a role the namespace ALREADY holds asks WAF to assume no further
    // role, so the bound does not refuse it.
    let reuse = json!([ai_security_rule("ai-security", request_only("guardrails-0"))]);
    let created = waf
        .ok(
            "CreateWebACL",
            create_body(scope, "ai-security-role-reused", reuse),
        )
        .await;
    assert!(
        created["Summary"]["Id"].is_string(),
        "case \"a role already configured\": the save must be served, got {created}"
    );

    // One distinct role past the bound is refused, and nothing is stored for it.
    let beyond = json!([ai_security_rule(
        "ai-security",
        request_only("guardrails-one-too-many")
    )]);
    let case = "one distinct role past the bound";
    waf.refused(
        "CreateWebACL",
        create_body(scope, "ai-security-role-beyond", beyond.clone()),
        "WAFLimitsExceededException",
        case,
    )
    .await;
    let listed = waf.ok("ListWebACLs", json!({ "Scope": scope })).await;
    let names: Vec<&str> = listed["WebACLs"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["Name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names.contains(&"ai-security-role-beyond"),
        "case {case:?}: the refused save must store nothing, got {names:?}"
    );

    // The bound is per namespace, so the same role count is available in the other scope.
    let elsewhere = json!([ai_security_rule(
        "ai-security",
        request_only("guardrails-global")
    )]);
    let created = waf
        .ok(
            "CreateWebACL",
            create_body("CLOUDFRONT", "ai-security-role-global", elsewhere),
        )
        .await;
    assert!(
        created["Summary"]["Id"].is_string(),
        "case \"the other namespace\": the save must be served, got {created}"
    );
}

/// RULE: the bound is about the roles the namespace holds AFTER the save, so an UPDATE
/// that replaces the roles one web ACL names is judged without them — the web ACL being
/// replaced no longer names what it named before.
#[tokio::test]
async fn an_update_is_judged_without_the_roles_it_replaces() {
    let waf = Waf::new();
    let scope = "REGIONAL";
    let request_only = |role: &str| json!({ "ProtectRequestOnly": { "RoleArn": role_arn(role) } });

    // Fill the namespace to the bound, the last web ACL holding the last distinct role.
    let mut last: (String, String) = (String::new(), String::new());
    for index in 0..MAX_GUARDRAILS_ROLES_PER_SCOPE {
        let name = format!("ai-security-update-{index}");
        let rules = json!([ai_security_rule(
            "ai-security",
            request_only(&format!("guardrails-{index}"))
        )]);
        let created = waf
            .ok("CreateWebACL", create_body(scope, &name, rules))
            .await;
        last = (
            created["Summary"]["Id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            created["Summary"]["LockToken"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
    }

    // Updating that web ACL onto a FRESH role keeps the namespace at the bound: the role
    // it named is replaced by the one it now names.
    let (id, lock_token) = last;
    let name = format!("ai-security-update-{}", MAX_GUARDRAILS_ROLES_PER_SCOPE - 1);
    let updated = waf
        .ok(
            "UpdateWebACL",
            json!({
                "Name": &name,
                "Scope": scope,
                "Id": &id,
                "LockToken": &lock_token,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(&name),
                "Rules": [ai_security_rule("ai-security", request_only("guardrails-replaced"))],
            }),
        )
        .await;
    assert!(
        updated["NextLockToken"].is_string(),
        "case \"an update that replaces the role it named\": the save must be served, got \
         {updated}"
    );

    // And a web ACL added beside it, naming one more distinct role, is past the bound.
    let beyond = json!([ai_security_rule(
        "ai-security",
        request_only("guardrails-one-too-many")
    )]);
    waf.refused(
        "CreateWebACL",
        create_body(scope, "ai-security-update-beyond", beyond),
        "WAFLimitsExceededException",
        "one distinct role past the bound after the update",
    )
    .await;
}
