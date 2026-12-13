// SPDX-License-Identifier: CC0-1.0

//! The ACTION each rule of a published managed rule group takes, as
//! `DescribeManagedRuleGroup` reports it — end to end over the wire.
//!
//! `RuleSummary` is "high-level information about a Rule … including the name and
//! the action" and its `Action` is a `RuleAction`, whose members `Block`, `Allow`,
//! `Count`, `Captcha`, `Challenge` and `Monetize` each have no required member
//! (`smithy_query(query="shape",shape="RuleAction,CountAction")`). So the RULE these
//! suites assert is: every rule of a published group reports exactly the one action
//! its VENDOR publishes for that rule in its rule list, written as that member
//! carrying its own empty structure — a count-only rule reports `{"Count": {}}` and
//! not an action with nothing in it, because the empty structure is what says which
//! action the rule takes and a caller reads it to decide which rules to override.
//!
//! The table below is written out by hand from the WAF Developer Guide's published
//! rule list for each group (the same source the service's catalogue entries are
//! taken from), so it checks the served actions against the publisher rather than
//! against the catalogue constant the response is built from — which is what
//! [`crate::managed_rule_group_description`] does, over the whole catalogue. The
//! rows span every action a vendor's rule list states (block, count and challenge),
//! groups whose rules all act alike and groups that mix, and both declared scopes.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::MANAGED_RULE_GROUP_CATALOGUE;

use crate::web_acl_lifecycle::Waf;

/// The operation under test, named once.
const OPERATION: &str = "DescribeManagedRuleGroup";

/// The vendor that publishes the groups below.
const AWS_VENDOR: &str = "AWS";

/// Published rule actions, as `(group, rule, action member)`.
///
/// Source: the WAF Developer Guide's rule list for each group, which states one
/// action per rule. The rows include the address-list groups (whose reputation and
/// reconnaissance rules block what they match while the DDoS-address rule only
/// counts it), the bot-control group (whose category rules count the traffic they
/// recognise and whose signal rules block it), the account-takeover group (which
/// counts every request it inspects and blocks what it finds) and the anti-DDoS
/// group (which challenges rather than blocking).
const PUBLISHED_ACTIONS: &[(&str, &str, &str)] = &[
    (
        "AWSManagedRulesAmazonIpReputationList",
        "AWSManagedIPReputationList",
        "Block",
    ),
    (
        "AWSManagedRulesAmazonIpReputationList",
        "AWSManagedReconnaissanceList",
        "Block",
    ),
    (
        "AWSManagedRulesAmazonIpReputationList",
        "AWSManagedIPDDoSList",
        "Count",
    ),
    ("AWSManagedRulesAnonymousIpList", "AnonymousIPList", "Block"),
    (
        "AWSManagedRulesAnonymousIpList",
        "HostingProviderIPList",
        "Block",
    ),
    (
        "AWSManagedRulesBotControlRuleSet",
        "CategorySearchEngine",
        "Count",
    ),
    (
        "AWSManagedRulesBotControlRuleSet",
        "CategoryScrapingFramework",
        "Block",
    ),
    (
        "AWSManagedRulesBotControlRuleSet",
        "SignalNonBrowserUserAgent",
        "Block",
    ),
    ("AWSManagedRulesATPRuleSet", "AllRequests", "Count"),
    ("AWSManagedRulesATPRuleSet", "TokenRejected", "Block"),
    (
        "AWSManagedRulesAntiDDoSRuleSet",
        "ChallengeDDoSRequests",
        "Challenge",
    ),
    (
        "AWSManagedRulesCommonRuleSet",
        "NoUserAgent_HEADER",
        "Block",
    ),
];

/// The rules a describe reports, as `(Name, Action)` pairs in the reported order.
fn reported_rules(response: &Value) -> Vec<(String, Value)> {
    response["Rules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|rule| {
            (
                rule["Name"].as_str().unwrap_or_default().to_string(),
                rule["Action"].clone(),
            )
        })
        .collect()
}

/// Describe `(AWS, name)` in `scope`.
async fn describe(waf: &Waf, scope: &str, name: &str) -> Value {
    waf.ok(
        OPERATION,
        json!({ "Scope": scope, "VendorName": AWS_VENDOR, "Name": name }),
    )
    .await
}

/// Every rule the published table names reports the action its vendor publishes for
/// it, as that member's own empty structure — in either scope, because a managed
/// rule group is the vendor's publication and a scope is only the namespace a request
/// is made in.
#[tokio::test]
async fn every_published_rule_reports_the_action_its_vendor_publishes() {
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let waf = Waf::new();
        for (group, rule, action) in PUBLISHED_ACTIONS {
            let case = format!("{scope} {group}/{rule}");
            let described = describe(&waf, scope, group).await;
            let reported = reported_rules(&described);
            let found = reported
                .iter()
                .find(|(name, _)| name == rule)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the group must report the rule, got {described}")
                });
            assert_eq!(
                found.1,
                Value::Object(
                    [((*action).to_string(), json!({}))]
                        .into_iter()
                        .collect()
                ),
                "case {case:?}: expected the published action {action} as an empty \
                 structure, got {}",
                found.1
            );
        }
    }
}

/// A published action is a MEMBER carrying an empty structure, so a rule never reads
/// as having no action at all: over the whole catalogue, every reported rule carries
/// an `Action` object with exactly one member, and that member is an object rather
/// than a null.
#[tokio::test]
async fn no_published_rule_reports_an_action_without_a_member() {
    let waf = Waf::new();
    for group in MANAGED_RULE_GROUP_CATALOGUE {
        let described = describe(&waf, "REGIONAL", group.name).await;
        let reported = reported_rules(&described);
        assert!(
            !reported.is_empty(),
            "case {:?}: a published group must report the rules it runs, got {described}",
            group.name
        );
        for (rule, action) in reported {
            let case = format!("{}/{rule}", group.name);
            let members = action
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: Action must be a structure, got {action}"));
            assert_eq!(
                members.len(),
                1,
                "case {case:?}: a rule takes exactly one action, got {action}"
            );
            let (name, settings) = members
                .iter()
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: Action must name one member"));
            assert!(
                settings.is_object(),
                "case {case:?}: the {name} member must carry its own structure, got \
                 {action}"
            );
        }
    }
}
