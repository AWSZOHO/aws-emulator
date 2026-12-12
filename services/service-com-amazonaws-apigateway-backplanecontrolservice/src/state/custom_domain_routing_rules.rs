// SPDX-License-Identifier: CC0-1.0

//! The ROUTING RULES created against a custom domain name of this control plane.
//!
//! A custom domain name is ONE resource of the account. The record this control plane creates
//! (`CreateDomainName`, `POST /domainnames`) is the same custom domain name API Gateway's
//! second control plane addresses, and the `RoutingRule` collection of a domain name —
//! "the order in which API Gateway evaluates a rule" against the requests arriving at it — is
//! modelled only on that second plane, whose operations name the domain name in their path
//! (`/v2/domainnames/{DomainName}/routingrules`). So a rule created on a domain name THIS
//! plane holds is a record OF that record, and lives inside it
//! ([`super::DomainNameEntry::routing_rules`]) the way a base path mapping does: the rules of a
//! deleted domain name go with it instead of being left as orphans a later create of the same
//! name would inherit, and no second map beside the domain names can drift out of step with
//! them.
//!
//! The entries here hold what the rule's own operations carry, in this plane's own record form
//! rather than as another service's modelled shapes: the id and the ARN the write minted, the
//! priority the rule is evaluated at, the conditions a request is matched on and the actions a
//! match is served by. The service that MODELS those operations projects them onto its
//! modelled shapes where it serves them.

use std::collections::BTreeMap;

/// The routing rules of ONE custom domain name, and the seed its rule ids are drawn from.
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleCollection {
    /// The rules, keyed by the `RoutingRuleId` the write minted — the identifier the
    /// rule's own operations address it by. `BTreeMap` for the stable key order a listing
    /// pages over.
    pub rules: BTreeMap<String, RoutingRuleEntry>,
    /// Drives the minting of this domain name's next rule id. Per-domain-name, because a
    /// `RoutingRuleId` only has to be unique within the domain name that owns it.
    pub id_seed: u64,
}

/// One stored routing rule of a custom domain name of this control plane.
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleEntry {
    /// The identifier this entry is keyed by.
    pub routing_rule_id: String,
    /// The rule's ARN, built once at write time so it stays stable for the life of the rule.
    pub routing_rule_arn: String,
    /// The order in which API Gateway evaluates this rule, within the range the member that
    /// carries it is modelled with.
    pub priority: i32,
    /// What a request arriving at the domain name is MATCHED on, in the order the write gave
    /// them.
    pub conditions: Vec<RoutingRuleConditionEntry>,
    /// What a matched request is SERVED by, in the order the write gave them, each with every
    /// optional setting resolved to the value the rule is evaluated under.
    pub actions: Vec<RoutingRuleActionEntry>,
}

/// One condition of a rule: exactly one of the two alternatives a condition offers — the base
/// paths a request may arrive on, or the headers it may carry.
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleConditionEntry {
    pub match_base_paths: Option<Vec<String>>,
    pub match_headers: Option<Vec<RoutingRuleHeaderMatchEntry>>,
}

/// One header a condition matches on: the header's name and the pattern its value is matched
/// against.
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleHeaderMatchEntry {
    pub header: String,
    pub value_glob: String,
}

/// One action of a rule. The only action API Gateway supports is invoking an api, so the
/// entry carries that one rather than a choice of several.
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleActionEntry {
    pub invoke_api: RoutingRuleInvokeApiEntry,
}

/// The api stage a matched request is served by: the reference the write carried, kept exactly
/// as it was written, and whether the matched base path is stripped from the path the api is
/// invoked with.
#[derive(Debug, Clone, Default)]
pub struct RoutingRuleInvokeApiEntry {
    pub api_id: String,
    pub stage: String,
    pub strip_base_path: Option<bool>,
}
