// SPDX-License-Identifier: CC0-1.0

//! The configuration errors a stored firewall policy reports, for both
//! generations of policy document.
//!
//! `FirewallPolicyResponse$Errors` and `FirewallPolicyV2Response$Errors` are
//! "any configuration errors that apply to the ... policy", which "Network
//! Firewall detects ... asynchronously, after you create or update the policy"
//! and "clears ... automatically after you resolve the problem". So they are not
//! a refusal of the write and not a stored field either: they are DERIVED, each
//! time a policy is projected, from the policy document and the rule groups it
//! names — which is what makes an error appear once the rule groups say so and
//! disappear once the document or those rule groups no longer do.
//!
//! One code is derived here. `ROUTE53_RESOLVED_IP_VALIDATION_MISSING` is
//! reported when "an associated stateful rule group uses the
//! `aws_route_53_resolved_domain` keyword, but the policy doesn't have resolved
//! IP validation configured" (`FirewallPolicyError$Code`), the matching the
//! policy-level `Route53ResolvedIPValidation` configuration is the counterpart
//! of. A rule group expresses that matching the two ways the model pairs: the
//! `AWS_ROUTE_53_RESOLVED_DOMAIN` target type of a domain list, and the
//! `aws_route_53_resolved_domain` rule option of a stateful rule — "stateful
//! rule groups that use the `AWS_ROUTE_53_RESOLVED_DOMAIN` target type or the
//! `aws_route_53_resolved_domain` rule keyword"
//! (`Route53ResolvedIPValidation`) — so both are read, in a referenced rule
//! group's stored document and in a Next Generation policy's embedded one
//! alike.
//!
//! The other code, `DNS_FIREWALL_RULE_GROUP_UNAVAILABLE`, is about "the Amazon
//! Route 53 Resolver DNS Firewall rule group that resolved IP validation
//! references", a resource of ANOTHER service: nothing here owns it, so this
//! service never knows it to be unavailable and reports no such error rather
//! than inventing one.
//!
//! Every function here READS: it derives what a projection reports and changes
//! nothing a later caller sees.

use super::{stateful_rules, ComAmazonawsNetworkfirewallNetworkfirewall20201112State};
use crate::ops::types::{
    FirewallPolicy, FirewallPolicyError, FirewallPolicyV2, FirewallRulesSource, RuleGroup,
    RuleOption, RulesSource, RulesSourceList,
};

/// The `FirewallPolicyErrorCode` member that reports a policy whose associated
/// stateful rule groups match Route 53 resolved domains while the policy
/// configures no resolved IP validation
/// (`smithy_query(query="shape",shape="FirewallPolicyErrorCode")`).
pub const POLICY_ERROR_RESOLVED_IP_VALIDATION_MISSING: &str =
    "ROUTE53_RESOLVED_IP_VALIDATION_MISSING";

/// The `TargetType` member a domain list matches Route 53 resolved domains with
/// (`smithy_query(query="shape",shape="TargetType")`).
pub const TARGET_TYPE_RESOLVED_DOMAIN: &str = "AWS_ROUTE_53_RESOLVED_DOMAIN";

/// The Suricata rule option a stateful rule matches Route 53 resolved domains
/// with, as `Route53ResolvedIPValidation` names it.
pub const RESOLVED_DOMAIN_KEYWORD: &str = "aws_route_53_resolved_domain";

/// What a [`POLICY_ERROR_RESOLVED_IP_VALIDATION_MISSING`] entry says: the
/// problem and how to resolve it, which is what `FirewallPolicyError$Message` is
/// ("a description of the error and how to resolve it").
///
/// FIXED text, with nothing from the request in it: the error is about the
/// policy document as a whole, so there is no name, id or value of one run to
/// fill in. It states the description `FirewallPolicyError$Code` gives this code
/// within the alphabet `StatusReason` permits a message to use (`@pattern`
/// `^[a-zA-Z0-9- ]+$`, so no punctuation beyond the hyphen, and the keyword
/// itself unspellable), which is why the matching is named in words rather than
/// by the keyword.
const RESOLVED_IP_VALIDATION_MISSING_MESSAGE: &str =
    "An associated stateful rule group matches Route 53 resolved domains but this policy has no \
     resolved IP validation configured - the affected rules are inactive until you add resolved IP \
     validation to the policy or remove those rules";

impl ComAmazonawsNetworkfirewallNetworkfirewall20201112State {
    /// The `Errors` a first-generation policy document reports.
    ///
    /// Its stateful rule groups are REFERENCED
    /// (`FirewallPolicy$StatefulRuleGroupReferences`), so what each of them
    /// matches is read from the rule group's own stored document; a reference
    /// whose rule group this service holds no DOCUMENT for — one it does not
    /// hold at all, or one Amazon Web Services publishes, whose rules are
    /// published rather than stored here — says nothing, since there is no
    /// document to read the matching off.
    pub fn firewall_policy_errors(
        &self,
        policy: &FirewallPolicy,
    ) -> Option<Vec<FirewallPolicyError>> {
        let matching = policy
            .stateful_rule_group_references
            .iter()
            .flatten()
            .any(|reference| self.rule_group_matches_resolved_domains(&reference.resource_arn));
        resolved_ip_validation_errors(matching, policy.route53_resolved_ip_validation.is_some())
    }

    /// The `Errors` a Next Generation policy document reports.
    ///
    /// Each section entry either EMBEDS its engine rule group or references one
    /// ("provide either `ResourceArn` ... or `InlineRuleGroup`"), so an embedded
    /// group is read where it sits and a referenced one out of the store.
    pub fn firewall_policy_v2_errors(
        &self,
        policy: &FirewallPolicyV2,
    ) -> Option<Vec<FirewallPolicyError>> {
        let firewall_section = policy
            .firewall_rule_group_entries
            .iter()
            .flatten()
            .any(|entry| {
                entry
                    .inline_rule_group
                    .as_ref()
                    .is_some_and(|group| firewall_rules_source_matches(&group.rules_source))
                    || self.reference_matches_resolved_domains(entry.resource_arn.as_deref())
            });
        let ips_section = policy.ips_rule_group_entries.iter().flatten().any(|entry| {
            entry
                .inline_rule_group
                .as_ref()
                .is_some_and(|group| rules_string_matches(group.rules_source.rules_string.as_deref()))
                || self.reference_matches_resolved_domains(entry.resource_arn.as_deref())
        });
        resolved_ip_validation_errors(
            firewall_section || ips_section,
            policy.route53_resolved_ip_validation.is_some(),
        )
    }

    /// Whether the rule group `arn` names — one this service holds — matches
    /// Route 53 resolved domains.
    fn rule_group_matches_resolved_domains(&self, arn: &str) -> bool {
        self.rule_group_arn_index
            .get(arn)
            .and_then(|key| self.rule_groups.get(key))
            .is_some_and(|record| rule_group_matches(&record.rule_group))
    }

    /// [`Self::rule_group_matches_resolved_domains`] for an entry that may name
    /// no rule group at all.
    fn reference_matches_resolved_domains(&self, arn: Option<&str>) -> bool {
        arn.is_some_and(|arn| self.rule_group_matches_resolved_domains(arn))
    }
}

/// The `Errors` a policy reports about its resolved IP validation: the one
/// entry when its rule groups match resolved domains and the policy configures
/// no validation, and no `Errors` member at all otherwise — a policy with
/// nothing to report carries no empty list, `Errors` being "any configuration
/// errors that apply".
fn resolved_ip_validation_errors(
    matching: bool,
    validation_configured: bool,
) -> Option<Vec<FirewallPolicyError>> {
    (matching && !validation_configured).then(|| {
        vec![FirewallPolicyError {
            code: POLICY_ERROR_RESOLVED_IP_VALIDATION_MISSING.to_string(),
            message: RESOLVED_IP_VALIDATION_MISSING_MESSAGE.to_string(),
            // `ResourceId` is "the ID of the resource that the error relates to,
            // WHEN APPLICABLE", and the model names it for the other code only:
            // this error is a property of the policy document, which the
            // response already identifies.
            resource_id: None,
        }]
    })
}

/// Whether a stored rule group's document matches Route 53 resolved domains.
fn rule_group_matches(group: &RuleGroup) -> bool {
    rules_source_matches(&group.rules_source)
}

/// Whether a `RulesSource` matches them: its domain list's target types, its
/// structured stateful rules' options, or its Suricata rules string.
fn rules_source_matches(source: &RulesSource) -> bool {
    target_types_match(source.rules_source_list.as_ref())
        || source
            .stateful_rules
            .iter()
            .flatten()
            .any(|rule| options_match(&rule.rule_options))
        || rules_string_matches(source.rules_string.as_deref())
}

/// [`rules_source_matches`] for a firewall engine rule group's rules source,
/// whose structured rules are `FirewallRule`s.
fn firewall_rules_source_matches(source: &FirewallRulesSource) -> bool {
    target_types_match(source.rules_source_list.as_ref())
        || source
            .firewall_rules
            .iter()
            .flatten()
            .any(|rule| rule.rule_options.as_deref().is_some_and(options_match))
        || rules_string_matches(source.rules_string.as_deref())
}

/// Whether a domain list targets Route 53 resolved domains.
fn target_types_match(list: Option<&RulesSourceList>) -> bool {
    list.is_some_and(|list| {
        list.target_types
            .iter()
            .any(|target| target == TARGET_TYPE_RESOLVED_DOMAIN)
    })
}

/// Whether a structured rule's options state the resolved-domain keyword.
fn options_match(options: &[RuleOption]) -> bool {
    options
        .iter()
        .any(|option| option.keyword == RESOLVED_DOMAIN_KEYWORD)
}

/// Whether a Suricata rules string states the resolved-domain keyword in any of
/// its rules.
fn rules_string_matches(rules: Option<&str>) -> bool {
    rules.is_some_and(|rules| {
        stateful_rules::rules_string_states_option(rules, RESOLVED_DOMAIN_KEYWORD)
    })
}
