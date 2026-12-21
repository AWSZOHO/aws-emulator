// SPDX-License-Identifier: CC0-1.0

//! The IAM roles a web ACL's AI security rule groups call Amazon Bedrock Guardrails
//! with: which roles a rule list names, and how many DISTINCT ones the account may
//! have configured in one namespace at a time.
//!
//! A guardrails role is not a resource this service holds — it is a role of the
//! caller's own account, named in a rule's
//! `ManagedRuleGroupStatement$ManagedRuleGroupConfigs`
//! (`AWSManagedRulesAISecurityRuleSet$BedrockGuardrails`) — so nothing here stores
//! one; what is bounded is how many distinct roles the web ACLs of a namespace name
//! between them, which is a quota of the account rather than a property of any one
//! save.

use ::std::collections::BTreeSet;

use super::*;

/// The most DISTINCT Amazon Bedrock Guardrails roles the web ACLs of one namespace
/// may name between them before a save is refused with the modelled
/// `WAFLimitsExceededException`.
///
/// WAF publishes a per-account, per-Region quota on the guardrails roles the AI
/// security rule group may be configured with, so a save that would take the
/// namespace past it is refused and nothing is stored — the same reading as
/// [`MAX_WEB_ACLS_PER_SCOPE`], and counted the same way: per scope AND per region,
/// because a scope is a namespace and the quota is per Region
/// ([`Self::guardrails_roles_in_scope`](ComAmazonawsWafv2Awswaf20190729State::guardrails_roles_in_scope)).
///
/// It bounds the DISTINCT roles and not the rules that name them: a namespace at the
/// quota can still be given another web ACL whose rules name roles it already holds,
/// because such a save asks WAF to assume no further role.
pub const MAX_GUARDRAILS_ROLES_PER_SCOPE: usize = 10;

/// Every Amazon Bedrock Guardrails role `rules` names, deduplicated.
///
/// `BedrockGuardrails` is the AI security rule group's setting for "whether and how
/// the rule group uses Amazon Bedrock Guardrails"
/// (`smithy_query(query="shape",shape="AWSManagedRulesAISecurityRuleSet")`), and its
/// two INSPECTING alternatives each name "the IAM role that WAF uses to call Amazon
/// Bedrock Guardrails for the rule group"
/// (`smithy_query(query="shape",shape="BedrockGuardrailsRequestOnly")`, and
/// `BedrockGuardrailsRequestAndResponse` states the same). `Disable` names no role at
/// all — it "turns off the use of Amazon Bedrock Guardrails" — so a configuration
/// carrying it asks WAF to assume nothing and contributes nothing here.
///
/// Walked with an explicit worklist, like every other walk over a caller-supplied
/// rule tree ([`validate_statement_nesting`]): the tree is supplied by the request.
#[must_use]
pub fn guardrails_roles(rules: &[Rule]) -> BTreeSet<String> {
    let mut roles = BTreeSet::new();
    let mut pending: Vec<&Statement> = rules.iter().map(|rule| &rule.statement).collect();
    while let Some(statement) = pending.pop() {
        let configs = statement
            .managed_rule_group_statement
            .as_deref()
            .and_then(|managed| managed.managed_rule_group_configs.as_deref())
            .unwrap_or_default();
        for guardrails in configs
            .iter()
            .filter_map(|config| config.aws_managed_rules_ai_security_rule_set.as_ref())
            .map(|ai_security| &ai_security.bedrock_guardrails)
        {
            if let Some(inspection) = guardrails.protect_request_only.as_ref() {
                roles.insert(inspection.role_arn.clone());
            }
            if let Some(inspection) = guardrails.protect_request_and_response.as_ref() {
                roles.insert(inspection.role_arn.clone());
            }
        }
        pending.extend(nested_statements(statement));
    }
    roles
}

impl ComAmazonawsWafv2Awswaf20190729State {
    /// Every guardrails role the web ACLs of `(scope, region)` name between them,
    /// leaving out the one web ACL `saved_id` names where a save is replacing its
    /// rules.
    ///
    /// A READ of the stored rule lists: the roles are not stored beside a web ACL but
    /// read out of the rules it holds, so what this answers is always what the
    /// namespace currently has configured.
    #[must_use]
    pub fn guardrails_roles_in_scope(
        &self,
        scope: &str,
        region: &str,
        saved_id: Option<&str>,
    ) -> BTreeSet<String> {
        self.web_acls
            .values()
            .filter(|entry| entry.scope == scope && entry.region == region)
            .filter(|entry| saved_id.is_none_or(|saved| entry.web_acl.id != saved))
            .flat_map(|entry| guardrails_roles(entry.web_acl.rules.as_deref().unwrap_or_default()))
            .collect()
    }

    /// Whether saving `rules` onto `(scope, region)` would take the namespace past
    /// [`MAX_GUARDRAILS_ROLES_PER_SCOPE`] distinct guardrails roles, where `saved_id`
    /// names the web ACL being replaced on an update and is `None` on a create.
    ///
    /// Judged BEFORE anything is written, so a refused save leaves the namespace
    /// exactly as it was; a save that names only roles the namespace already holds is
    /// never refused, whatever the count, because it asks WAF to assume no further
    /// role.
    #[must_use]
    pub fn guardrails_roles_exhausted(
        &self,
        scope: &str,
        region: &str,
        saved_id: Option<&str>,
        rules: &[Rule],
    ) -> bool {
        let mut roles = self.guardrails_roles_in_scope(scope, region, saved_id);
        let held = roles.len();
        roles.extend(guardrails_roles(rules));
        roles.len() > MAX_GUARDRAILS_ROLES_PER_SCOPE && roles.len() > held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AWSManagedRulesAISecurityRuleSet, BedrockGuardrails, BedrockGuardrailsRequestAndResponse,
        BedrockGuardrailsRequestOnly, DisableBedrockGuardrails, ManagedRuleGroupConfig,
        ManagedRuleGroupStatement,
    };

    /// A rule running the AI security managed rule group whose `BedrockGuardrails` is
    /// `guardrails`, built as the handlers' own shapes.
    fn ai_security_rule(name: &str, guardrails: BedrockGuardrails) -> Rule {
        Rule {
            name: name.to_string(),
            priority: 0,
            statement: Statement {
                managed_rule_group_statement: Some(Box::new(ManagedRuleGroupStatement {
                    vendor_name: AWS_MANAGED_RULE_GROUP_VENDOR.to_string(),
                    name: "AWSManagedRulesAISecurityRuleSet".to_string(),
                    managed_rule_group_configs: Some(vec![ManagedRuleGroupConfig {
                        aws_managed_rules_ai_security_rule_set: Some(
                            AWSManagedRulesAISecurityRuleSet {
                                bedrock_guardrails: guardrails,
                            },
                        ),
                        ..ManagedRuleGroupConfig::default()
                    }]),
                    ..ManagedRuleGroupStatement::default()
                })),
                ..Statement::default()
            },
            ..Rule::default()
        }
    }

    /// The role ARN of this account's role `name`, in the form
    /// `BedrockGuardrailsRequestOnly$RoleArn`'s `@pattern` fixes.
    fn role_arn(name: &str) -> String {
        format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id())
    }

    /// RULE: the roles a rule list names are the ones its AI security configurations
    /// name under an INSPECTING alternative, deduplicated — nothing for the
    /// alternative that turns guardrails off, and nothing for a rule that runs any
    /// other group.
    #[test]
    fn the_roles_a_rule_list_names_are_its_inspecting_configurations() {
        let first = role_arn("guardrails-one");
        let second = role_arn("guardrails-two");
        let request_only = |arn: &str| BedrockGuardrails {
            protect_request_only: Some(BedrockGuardrailsRequestOnly {
                role_arn: arn.to_string(),
            }),
            ..BedrockGuardrails::default()
        };
        let request_and_response = |arn: &str| BedrockGuardrails {
            protect_request_and_response: Some(BedrockGuardrailsRequestAndResponse {
                role_arn: arn.to_string(),
            }),
            ..BedrockGuardrails::default()
        };
        let disabled = BedrockGuardrails {
            disable: Some(DisableBedrockGuardrails::default()),
            ..BedrockGuardrails::default()
        };
        // (case, the rules, the roles they name)
        let rows: Vec<(&str, Vec<Rule>, Vec<String>)> = vec![
            ("no rules at all", Vec::new(), Vec::new()),
            (
                "guardrails turned off",
                vec![ai_security_rule("off", disabled.clone())],
                Vec::new(),
            ),
            (
                "one role inspecting requests",
                vec![ai_security_rule("one", request_only(&first))],
                vec![first.clone()],
            ),
            (
                "one role inspecting requests and responses",
                vec![ai_security_rule("one", request_and_response(&first))],
                vec![first.clone()],
            ),
            (
                "the same role named by two rules",
                vec![
                    ai_security_rule("one", request_only(&first)),
                    ai_security_rule("two", request_and_response(&first)),
                ],
                vec![first.clone()],
            ),
            (
                "two distinct roles, beside a disabled configuration",
                vec![
                    ai_security_rule("one", request_only(&first)),
                    ai_security_rule("two", request_only(&second)),
                    ai_security_rule("off", disabled),
                ],
                vec![first.clone(), second.clone()],
            ),
        ];
        for (case, rules, expected) in rows {
            let named = guardrails_roles(&rules);
            let wanted: BTreeSet<String> = expected.into_iter().collect();
            assert_eq!(
                named, wanted,
                "case {case:?}: expected the roles {wanted:?}, got {named:?}"
            );
        }
    }
}
