// SPDX-License-Identifier: CC0-1.0

//! The tags one resource of this control plane carries: what a create supplied, what
//! `TagResource` merges into them, what `UntagResource` removes from them and what
//! `ListTagsForResource` reads back.
//!
//! A tag set belongs to the RESOURCE rather than to a map of its own: a bot holds the
//! `botTags` its create supplied ([`super::Bot::bot_tags`]) and a bot alias the `tags` its
//! own create supplied ([`super::BotAlias::tags`]) — including the alias Amazon Lex keeps
//! for testing a bot, which carries the `testBotAliasTags` that bot was created with — so
//! every operation of this slice reads and writes those same records and a tag a create set
//! is the tag a read reports.
//!
//! "Only bots, bot aliases, and bot channels can have tags associated with them"
//! (`ListTagsForResource`), and this model publishes no channel, so the resources a tagging
//! call may address are exactly the two this control plane names by ARN. The ARN a request
//! carries is therefore read through the ONE reading of an `AmazonResourceName` this crate
//! has ([`super::policy_resource`]), and a value naming neither kind names no resource to
//! tag.

use super::*;

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// The tags the resource `resource` names carries, or `None` when this store holds no
    /// such resource — which is what separates "this bot has no tags" (an empty set) from
    /// "there is no such bot" (nothing at all).
    ///
    /// Any due status transition of the resource is applied first, the same way every read
    /// of it applies one, so a resource whose create has settled by the clock is found
    /// exactly as a read of it would find it.
    pub fn resource_tags(&mut self, resource: &PolicyResource) -> Option<HashMap<String, String>> {
        match resource {
            PolicyResource::Bot { bot_id } => self
                .settled_bot(bot_id)
                .map(|bot| bot.bot_tags.clone().unwrap_or_default()),
            PolicyResource::BotAlias {
                bot_id,
                bot_alias_id,
            } => self
                .settled_bot_alias(bot_id, bot_alias_id)
                .map(|alias| alias.tags.clone().unwrap_or_default()),
        }
    }

    /// Add `tags` to the resource `resource` names and answer the set it now carries, or
    /// `None` when this store holds no such resource.
    ///
    /// "If a tag key already exists, the existing value is replaced with the new value"
    /// (`TagResource`), so an entry whose key the resource already carries replaces that
    /// value and every other entry is added beside the ones already there.
    pub fn tag_resource(
        &mut self,
        resource: &PolicyResource,
        tags: &HashMap<String, String>,
    ) -> Option<HashMap<String, String>> {
        self.with_resource_tags(resource, |carried| {
            for (key, value) in tags {
                carried.insert(key.clone(), value.clone());
            }
        })
    }

    /// Remove the tags `keys` names from the resource `resource` names and answer the set it
    /// now carries, or `None` when this store holds no such resource.
    ///
    /// A key the resource does not carry removes nothing: `UntagResource` takes "a list of
    /// tag keys to remove from the resource" and reports no per-key outcome, so the call is
    /// about the set the keys name and not about which of them were there.
    pub fn untag_resource(
        &mut self,
        resource: &PolicyResource,
        keys: &[String],
    ) -> Option<HashMap<String, String>> {
        self.with_resource_tags(resource, |carried| {
            for key in keys {
                carried.remove(key);
            }
        })
    }

    /// Hand the tag set of `resource` to `edit` and answer it as it now stands, or `None`
    /// when this store holds no such resource.
    ///
    /// The one place a tag set is reached for WRITING, so the two calls that edit one cannot
    /// come to disagree about where a resource's tags are held.
    fn with_resource_tags(
        &mut self,
        resource: &PolicyResource,
        edit: impl FnOnce(&mut HashMap<String, String>),
    ) -> Option<HashMap<String, String>> {
        // The resource is resolved through the settling read first, so a tagging call
        // reaches the same record a read of the resource would — and answers the resource it
        // does not hold the same way.
        self.resource_tags(resource)?;
        let carried = match resource {
            PolicyResource::Bot { bot_id } => {
                &mut self.bots.get_mut(bot_id)?.bot_tags
            }
            PolicyResource::BotAlias {
                bot_id,
                bot_alias_id,
            } => {
                &mut self
                    .bot_aliases
                    .get_mut(&bot_alias_key(bot_id, bot_alias_id))?
                    .tags
            }
        };
        let held = carried.get_or_insert_with(HashMap::new);
        edit(held);
        Some(held.clone())
    }
}
