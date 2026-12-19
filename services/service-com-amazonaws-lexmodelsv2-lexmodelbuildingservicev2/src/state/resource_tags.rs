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

/// What the tagging plane says when the ARN a request carries names a resource this control
/// plane does not hold.
///
/// A tagging call reports its target's absence as a TAGGING failure — the call could not be
/// performed because the resource it addresses is gone — and not as the read failure every
/// describe of this service states ([`super::RESOURCE_NOT_FOUND_MESSAGE`]), so the three
/// operations bound to `/tags/{resourceARN}` state it with this sentence instead. Like the
/// read sentence it is wholly fixed text: it names neither the kind of resource nor the ARN
/// the request carried.
pub const TAGGING_RESOURCE_NOT_FOUND_MESSAGE: &str =
    "Cannot perform tagging operation on resource since it does not exist";

/// The prefix of the tag-key namespace AWS keeps for the tags it manages itself.
///
/// Keys in this namespace are AWS's own to write, so the TAGGING plane — the surface a
/// caller reaches to add, replace or remove the tags of a resource that already exists —
/// refuses a request naming one ([`SYSTEM_TAG_MUTATION_MESSAGE`]). The tag maps a CREATE
/// takes are not that surface: they are stamped as the resource is provisioned, which is how
/// a provisioning service of AWS puts its own metadata on what it creates, so a create
/// stores whatever key it was given. The model constrains a `TagKey` only by length
/// (`smithy_query(query="shape",shape="TagKey")`: a string of 1..128 with no `@pattern`), so
/// this namespace is service behaviour rather than a modelled constraint.
pub const SYSTEM_TAG_KEY_PREFIX: &str = "aws:";

/// What this service says when a caller's request would write a tag of that namespace.
///
/// The whole sentence is fixed text: it names neither the key the request carried nor the
/// resource it addressed.
pub const SYSTEM_TAG_MUTATION_MESSAGE: &str =
    "Caller is an end user and not allowed to mutate system tags";

/// Whether `key` names a tag AWS manages itself, i.e. one in [`SYSTEM_TAG_KEY_PREFIX`].
///
/// The comparison of the prefix ignores case, the way a reserved namespace is matched: a key
/// shorter than the prefix, or one whose bytes do not open with it, is the caller's own.
pub fn is_system_tag_key(key: &str) -> bool {
    key.as_bytes()
        .get(..SYSTEM_TAG_KEY_PREFIX.len())
        .is_some_and(|opening| opening.eq_ignore_ascii_case(SYSTEM_TAG_KEY_PREFIX.as_bytes()))
}

/// Whether any key a request would write names a system tag — what every tagging write is
/// checked for before it changes anything.
pub fn writes_system_tag<'a>(keys: impl IntoIterator<Item = &'a String>) -> bool {
    keys.into_iter().any(|key| is_system_tag_key(key))
}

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
