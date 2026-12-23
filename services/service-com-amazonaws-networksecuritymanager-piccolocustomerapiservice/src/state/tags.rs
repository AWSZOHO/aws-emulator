// SPDX-License-Identifier: CC0-1.0

//! The TAG SET a stored entity carries, addressed the way a tag call addresses one: by the
//! ARN this service minted for it, whichever of its entities that is.
//!
//! Every entity record holds the `tags` its own create was given ([`super::Rule`],
//! [`super::Template`], [`super::Policy`], [`super::Scope`], [`super::Deployment`]), so a tag
//! read is that record's own field rather than a set of its own — one copy, which is what makes
//! a tag a client set through a create visible to the tag calls and the reverse.

use std::collections::BTreeMap;

use super::*;

impl ComAmazonawsNetworksecuritymanagerPiccolocustomerapiserviceState {
    /// The tags the resource `identifier` names carries, or `None` when no stored entity
    /// answers to it — which is the modelled 404 of a tag call.
    ///
    /// `identifier` is the ARN the tag operations take ("The ARN of the resource to list tags
    /// for"), and each entity resolves it exactly as its own `Get…` does, so a tag read reaches
    /// the same record that read answers from. An entity carrying no tags answers an EMPTY set,
    /// which is a different answer from `None`: the resource exists and holds no tags.
    pub fn tags_of_resource(&self, identifier: &str) -> Option<BTreeMap<String, String>> {
        if let Some(rule) = self.rule_by_identifier(identifier) {
            return Some(rule.tags.clone());
        }
        if let Some(template) = self.template_by_identifier(identifier) {
            return Some(template.tags.clone());
        }
        if let Some(policy) = self.policy_by_identifier(identifier) {
            return Some(policy.tags.clone());
        }
        if let Some(scope) = self.scope_by_identifier(identifier) {
            return Some(scope.tags.clone());
        }
        self.deployment_by_identifier(identifier)
            .map(|deployment| deployment.tags.clone())
    }
}

/// The `ServiceResourceType` an identifier ADDRESSES, read out of the identifier itself
/// ([`entity_type_in`], the first segment of an ARN's resource field) rather than out of any
/// store — what a tag call's miss reports for an ARN nothing answers to.
///
/// An ARN whose resource field names none of this service's entity types, and a value that is
/// no ARN at all, address nothing this service holds: both are reported as the generic miss
/// that names neither an entity nor an id ([`RESOURCE_NOT_FOUND_MESSAGE`]), which is what
/// [`resource_not_found`] words for a deployment.
pub fn addressed_resource_type(identifier: &str) -> &'static str {
    let named = entity_type_in(identifier).unwrap_or_default();
    for resource_type in [
        RESOURCE_TYPE_RULE,
        RESOURCE_TYPE_TEMPLATE,
        RESOURCE_TYPE_POLICY,
        RESOURCE_TYPE_SCOPE,
    ] {
        if named.eq_ignore_ascii_case(resource_type) {
            return resource_type;
        }
    }
    RESOURCE_TYPE_DEPLOYMENT
}
