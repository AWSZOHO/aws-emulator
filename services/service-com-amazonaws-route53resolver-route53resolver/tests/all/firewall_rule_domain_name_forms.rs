// SPDX-License-Identifier: CC0-1.0

//! How `ListFirewallRuleDomains` NAMES one domain in each of its two views.
//!
//! RULE: one stored domain is reported in the form the view asked for names it.
//! The managed-LIST view — the one a `FirewallDomainListId` selects — reports the
//! domains the list HOLDS, so it names them the way a domain list names every
//! domain on it: the canonical rooted form, with a trailing period. The rule
//! REVIEW view — the one a `FirewallThreatProtectionId` selects — reports the
//! domains DNS Firewall observed for the rule, and names each of them without the
//! root, which is the spelling a caller that allowed or denied it wrote, so the
//! name it reads back is the name it sent.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts. The transport helpers are the shared ones in
//! [`super::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    firewall_domain_canonical, FIREWALL_DOMAIN_STATUS_ALLOWED, FIREWALL_DOMAIN_STATUS_DENIED,
    FIREWALL_DOMAIN_STATUS_OBSERVED,
};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{emulator, ok, string_member};

/// The domains the rows below review, spanning what the rule generalises over:
/// a name the caller wrote bare, the same kind of name written already rooted,
/// one of a single label, and one whose labels carry a hyphen and digits — so
/// what is asserted is the FORM each view reports and not one spelling.
const REVIEWED: &[&str] = &[
    "bare.example.test",
    "rooted.example.test.",
    "singlelabel",
    "host-7.sub-2.example.test",
];

/// Create one rule group and answer the id Route 53 Resolver minted for it.
async fn rule_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers with the FirewallRuleGroup"),
        "Id",
    )
}

/// Create one AutoAllowlist rule in `group` and answer its threat-protection id
/// beside the id of the managed domain list DNS Firewall created for it.
async fn auto_allowlist_rule(
    router: &MultiServiceRouter,
    group: &str,
    name: &str,
) -> (String, String) {
    let created = ok(
        router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": format!("rule-{name}"),
            "FirewallRuleGroupId": group,
            "Name": name,
            "Priority": 100,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 24 } },
        }),
    )
    .await;
    let rule = created
        .get("FirewallRule")
        .expect("the create answers with the FirewallRule")
        .clone();
    let list_id = string_member(
        rule.get("FirewallRuleType")
            .and_then(|rule_type| rule_type.get("AutoAllowlist"))
            .unwrap_or_else(|| {
                panic!("the rule carries FirewallRuleType.AutoAllowlist, got {rule}")
            }),
        "AutoAllowlistFirewallDomainListId",
    );
    (string_member(&rule, "FirewallThreatProtectionId"), list_id)
}

/// The `DomainName`s one view reports, in the order it reported them.
async fn reported_names(router: &MultiServiceRouter, selector: Value) -> Vec<String> {
    let page = ok(router, "ListFirewallRuleDomains", selector).await;
    page.get("Domains")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("a page carries Domains, got {page}"))
        .iter()
        .map(|domain| string_member(domain, "DomainName"))
        .collect()
}

/// The managed-list view names every domain in the canonical rooted form, and
/// the rule's review view names the same domain without the root — in every
/// review status the review view reports.
#[tokio::test]
async fn each_view_names_a_domain_in_its_own_form() {
    let router = emulator();
    let group = rule_group(&router, "domain-name-forms").await;
    let (threat_protection_id, list_id) =
        auto_allowlist_rule(&router, &group, "domain-name-forms").await;

    ok(
        &router,
        "UpdateFirewallDomains",
        json!({
            "FirewallDomainListId": list_id,
            "Operation": "ADD",
            "Domains": REVIEWED,
        }),
    )
    .await;

    // The list the rule allows names each domain rooted, whichever way the
    // caller spelled it.
    let mut on_list = reported_names(
        &router,
        json!({
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": list_id,
        }),
    )
    .await;
    on_list.sort();
    let mut rooted: Vec<String> = REVIEWED
        .iter()
        .map(|domain| firewall_domain_canonical(domain))
        .collect();
    rooted.sort();
    assert_eq!(
        on_list, rooted,
        "case \"the managed-list view\": every domain must be named in the canonical rooted \
         form, expected {rooted:?}, got {on_list:?}"
    );
    for name in &on_list {
        assert!(
            name.ends_with('.'),
            "case \"the managed-list view\": {name:?} must carry the trailing period"
        );
    }

    // The review view of the same domains names each of them without the root,
    // in each status the review reports: the domains the rule allows, the ones
    // it no longer allows, and the ones a caller denied.
    let unrooted = |domains: &[&str]| -> Vec<String> {
        let mut names: Vec<String> = domains
            .iter()
            .map(|domain| {
                firewall_domain_canonical(domain)
                    .trim_end_matches('.')
                    .to_string()
            })
            .collect();
        names.sort();
        names
    };

    for (case, operation, domains, status) in [
        (
            "the domains the rule allows",
            None,
            REVIEWED,
            FIREWALL_DOMAIN_STATUS_ALLOWED,
        ),
        (
            "the domains the rule no longer allows",
            Some("REMOVE"),
            REVIEWED,
            FIREWALL_DOMAIN_STATUS_OBSERVED,
        ),
        (
            "the domains a caller denied",
            Some("DENY"),
            REVIEWED,
            FIREWALL_DOMAIN_STATUS_DENIED,
        ),
    ] {
        if let Some(operation) = operation {
            ok(
                &router,
                "UpdateFirewallDomains",
                json!({
                    "FirewallDomainListId": list_id,
                    "Operation": operation,
                    "Domains": domains,
                }),
            )
            .await;
        }
        let mut reviewed = reported_names(
            &router,
            json!({
                "FirewallRuleGroupId": group,
                "FirewallThreatProtectionId": threat_protection_id,
                "QueryOptions": { "DomainStatus": status },
            }),
        )
        .await;
        reviewed.sort();
        let expected = unrooted(domains);
        assert_eq!(
            reviewed, expected,
            "case {case:?}: the review view must name every domain without the root, \
             expected {expected:?}, got {reviewed:?}"
        );
        for name in &reviewed {
            assert!(
                !name.ends_with('.'),
                "case {case:?}: {name:?} must carry no trailing period"
            );
        }
    }

    // The denial took the domains off the list the rule allows, so the two views
    // now report two different collections — which is exactly why a client
    // confirming its denial reads the review view.
    let allowed = reported_names(
        &router,
        json!({
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": list_id,
        }),
    )
    .await;
    assert!(
        allowed.is_empty(),
        "case \"the managed-list view after the denial\": a denied domain is no longer on the \
         list, got {allowed:?}"
    );
}
