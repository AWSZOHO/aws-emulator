// SPDX-License-Identifier: CC0-1.0

//! How a `resourceArn` names the resource whose tags the tagging API reads and writes.
//!
//! One concern, one module: the tagging operations address a resource by its ARN rather
//! than by the identifier the resource's own operations take, so the resolution from an
//! ARN to the stored record that holds the tags lives here once and
//! `ListTagsForResource`, `TagResource` and `UntagResource` all go through it — none of
//! them reads an ARN on its own.
//!
//! The tags are NOT a store of their own. They live ON the resource record every other
//! operation of that resource reads and writes (`tags` on [`super::AgentSpaceRecord`],
//! on [`super::TargetDomainRecord`], and on each other record its create persists them
//! to), so a tag this API writes is the one a later read of that resource reports, and a
//! resource's tags go away with the resource when it is deleted rather than outliving it
//! in a second map.
//!
//! An ARN is read through the tree's ONE ARN parse (`::service_common::arn`), so this
//! module writes down no ARN grammar of its own; what it does state is which resource
//! TYPES name which resource class ([`AGENT_SPACE_TAGGING_ARN_KINDS`],
//! [`TARGET_DOMAIN_TAGGING_ARN_KINDS`]).

use std::collections::BTreeMap;

use ::service_common::arn::{parse, resource_id_of_type};

use super::ComAmazonawsSecurityagentSecurityagentState;

/// The resource types an agent space's ARN is written with, either of which names that
/// agent space.
///
/// RECORDED, not modelled, for both. The ARN every agent space RESPONSE of this service
/// reports carries the type the service's own records use for the resource,
/// [`super::AGENT_SPACE_ARN_KIND`] (`agent-instance`) — the form recorded on the create,
/// update and batch-read bodies (see
/// `issues/things-that-now-work/20261023T182459Z-securityagent-agent-space-and-target-domain-responses-drop-wire.md`).
/// The resource-tagging surface addresses the SAME agent space by the type that names the
/// resource CLASS, [`AGENT_SPACE_ARN_KIND_TAGGING`] (`agent-space`): that is the ARN form
/// the recorded tagging calls carry, which the real service served
/// (`securityagent.tag-resource-merges-into-agent-space-tags`,
/// `securityagent.untag-resource-removes-only-named-agent-space-tags` and
/// `securityagent.list-tags-for-resource-on-deleted-agent-space-rejected` each address
/// `agent-space/<agentSpaceId>`). A caller holds whichever of the two it was handed — the
/// one it read off a create, or the one the tagging surface takes — so both name the
/// resource here and neither is refused as naming nothing.
pub const AGENT_SPACE_TAGGING_ARN_KINDS: [&str; 2] =
    [super::AGENT_SPACE_ARN_KIND, AGENT_SPACE_ARN_KIND_TAGGING];

/// The ARN resource type the tagging surface addresses an agent space by; see
/// [`AGENT_SPACE_TAGGING_ARN_KINDS`].
pub const AGENT_SPACE_ARN_KIND_TAGGING: &str = "agent-space";

/// The most tags one resource of this account carries once a tagging call has been
/// applied to it.
///
/// NOT chosen: `TagMap` carries no `@length` in the model, so the boundary validator
/// passes a map of any size, but AWS's resource-tagging rules allow a resource at most 50
/// tags. It bounds what repeated calls can accumulate in the store for ONE resource — a
/// tag map is kept on the record and reported on every later read of it — so neither the
/// store nor one response can be grown without end by tagging the same resource again and
/// again.
pub const MAX_RESOURCE_TAGS: usize = 50;

/// The resource types the tagging surface addresses a target domain by.
///
/// RECORDED, not modelled: `CreateTargetDomain` takes a `tags` map, so a target domain is
/// one of the taggable resources `ResourceArn` is documented for, and the recorded tagging
/// calls address it by the type that names the resource class,
/// [`super::TARGET_DOMAIN_ARN_KIND`] (`target-domain`) — the one form a target domain's
/// ARN is minted and reported under ([`super::target_domain_arn`]).
pub const TARGET_DOMAIN_TAGGING_ARN_KINDS: [&str; 1] = [super::TARGET_DOMAIN_ARN_KIND];

/// Which stored resource a tagging `resourceArn` names, as the id of the record that
/// holds that resource's tags.
///
/// One variant per TAGGABLE resource class of this store — the classes whose records carry
/// an ARN of their own — so the two accessors below share one resolution and cannot
/// disagree about which resource an ARN names.
enum AddressedResource<'a> {
    /// The ARN names the agent space of this `agentSpaceId`.
    AgentSpace(&'a str),
    /// The ARN names the target domain of this `targetDomainId`.
    TargetDomain(&'a str),
}

impl ComAmazonawsSecurityagentSecurityagentState {
    /// The tags of the resource `resource_arn` names, or `None` when this account holds
    /// no resource under that ARN — which the tagging layer refuses for itself (see
    /// `crate::scaffolded::Scaffolded::tagged_resource_not_found`).
    pub fn resource_tags(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        match self.addressed_resource(resource_arn)? {
            AddressedResource::AgentSpace(id) => {
                self.agent_spaces.get(id).map(|record| &record.tags)
            }
            AddressedResource::TargetDomain(id) => {
                self.target_domains.get(id).map(|record| &record.tags)
            }
        }
    }

    /// [`Self::resource_tags`] for a write: the same resolution, handing back the ONE tag
    /// map the resolved record holds, so a tag written through it is written to the
    /// resource itself.
    pub fn resource_tags_mut(
        &mut self,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        match self.addressed_resource(resource_arn)? {
            AddressedResource::AgentSpace(id) => {
                self.agent_spaces.get_mut(id).map(|record| &mut record.tags)
            }
            AddressedResource::TargetDomain(id) => self
                .target_domains
                .get_mut(id)
                .map(|record| &mut record.tags),
        }
    }

    /// The resource the ARN `identifier` names, when it is the ARN of a resource this
    /// store holds, or `None` when it names none.
    ///
    /// The ARN's resource field carries the resource's own id, which is the key of its
    /// store, so the record is looked up rather than searched for. That record's OWN ARN
    /// is then the authority for every field but the resource type: it is minted at create
    /// time from the Region the create was signed for ([`super::agent_space_arn`],
    /// [`super::target_domain_arn`]) and stored, so an identifier naming another
    /// partition, vendor, Region or account is not an ARN of THIS resource, and nothing of
    /// the ARN form is written down here a second time to disagree with the builders that
    /// mint it. Every resource type a class is addressed by resolves
    /// ([`AGENT_SPACE_TAGGING_ARN_KINDS`], [`TARGET_DOMAIN_TAGGING_ARN_KINDS`]).
    ///
    /// A class is reached here exactly when a caller can hold an ARN of it: its create
    /// mints one, stores it on the record and the ARN is the resource's caller-visible
    /// identity. The remaining records of this store keep the tags their create persisted
    /// but carry no ARN of their own, so no caller has an ARN that names one; when a
    /// resource class starts carrying its ARN, its records join the resolution here and
    /// the three tagging operations need no change.
    fn addressed_resource<'a>(&self, identifier: &'a str) -> Option<AddressedResource<'a>> {
        let addressed = parse(identifier)?;
        // The resource field's own ARN is the authority for the rest of the ARN: an
        // identifier naming another partition, vendor, Region or account names another
        // resource, whatever id it carries.
        let agrees = |own_arn: &str| {
            parse(own_arn).is_some_and(|own| {
                addressed.partition == own.partition
                    && addressed.vendor == own.vendor
                    && addressed.region == own.region
                    && addressed.account == own.account
            })
        };
        if let Some(id) = addressed_id(identifier, &AGENT_SPACE_TAGGING_ARN_KINDS) {
            let record = self.agent_spaces.get(id)?;
            return agrees(&record.arn).then_some(AddressedResource::AgentSpace(id));
        }
        if let Some(id) = addressed_id(identifier, &TARGET_DOMAIN_TAGGING_ARN_KINDS) {
            let record = self.target_domains.get(id)?;
            return agrees(&record.arn).then_some(AddressedResource::TargetDomain(id));
        }
        None
    }
}

/// The id `identifier` carries under any of `kinds`, or `None` when its resource field
/// names none of them.
///
/// The resource types of one class, read through the tree's one ARN parse, so an ARN
/// written with either form of a class's type names the same resource and a type of
/// another class resolves to nothing here.
fn addressed_id<'a>(identifier: &'a str, kinds: &[&str]) -> Option<&'a str> {
    kinds
        .iter()
        .find_map(|kind| resource_id_of_type(identifier, kind))
}
