// SPDX-License-Identifier: CC0-1.0

//! The resource-based policy a bot or a bot alias of this control plane carries: what
//! `CreateResourcePolicy` records, what `UpdateResourcePolicy` replaces, what
//! `DescribeResourcePolicy` reads back and what `DeleteResourcePolicy` removes.
//!
//! A policy is attached to ONE resource — "the Amazon Resource Name (ARN) of the bot or
//! bot alias that the resource policy is attached to" — so the ARN a request carries is
//! read for WHICH resource of this store it names ([`policy_resource`]) and the policy is
//! held under that resource rather than under the ARN's text: the same bot addressed from
//! another Region's spelling of its ARN carries the same one policy.
//!
//! A resource has to exist before a policy can be attached to it, so `CreateResourcePolicy`
//! resolves the ARN against the stored bots and aliases first; an ARN naming neither is
//! reported as the resource this control plane does not hold
//! ([`super::RESOURCE_NOT_FOUND_MESSAGE`]).
//!
//! Every edit of a policy mints the next REVISION of it ([`ResourcePolicy::revision_id`]),
//! which is the token the operations that edit a policy take as `expectedRevisionId`: "the
//! identifier of the revision to edit. If this ID doesn't match the current revision
//! number, Amazon Lex returns an exception", and a request carrying none edits whatever
//! revision the store holds ([`ResourcePolicy::edited_at_revision`]).

use super::*;

/// The `aws.api#service$arnNamespace` of the Lex family, and so the vendor field of every
/// ARN this control plane's resources are named by
/// (`smithy_query(query="service_info")` reports `arnNamespace` `lex`).
pub const LEX_ARN_VENDOR: &str = "lex";

/// How a bot's ARN names it: `arn:aws:lex:<region>:<account>:bot/<botId>`.
pub const BOT_ARN_RESOURCE_TYPE: &str = "bot";

/// How a bot alias's ARN names it:
/// `arn:aws:lex:<region>:<account>:bot-alias/<botId>/<botAliasId>`.
pub const BOT_ALIAS_ARN_RESOURCE_TYPE: &str = "bot-alias";

/// The revision a policy carries the moment it is created: the modelled `RevisionId` is a
/// decimal number (`@pattern("^[0-9]+$")`, `@length(min:1,max:5)`), counted from one, and
/// every edit of the policy mints the next one.
pub const FIRST_POLICY_REVISION: u32 = 1;

/// The largest revision the modelled `RevisionId` can carry: the shape is at most five
/// characters of `[0-9]`, so the counter stops here rather than minting a value the
/// response member could not hold.
pub const LAST_POLICY_REVISION: u32 = 99_999;

/// Which resource of this control plane an `AmazonResourceName` a policy request carries
/// names: the two kinds of resource a Lex V2 resource policy can be attached to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyResource {
    /// A bot, named by the `botId` its create minted.
    Bot { bot_id: String },
    /// One alias of one bot, named by that bot and the `botAliasId` of the alias.
    BotAlias {
        bot_id: String,
        bot_alias_id: String,
    },
}

impl PolicyResource {
    /// The key the policy of this resource is held under: the resource field of its ARN,
    /// which names the resource and nothing about the account, the Region or the partition
    /// the ARN was spelled with.
    #[must_use]
    pub fn policy_key(&self) -> String {
        match self {
            Self::Bot { bot_id } => format!("{BOT_ARN_RESOURCE_TYPE}/{bot_id}"),
            Self::BotAlias {
                bot_id,
                bot_alias_id,
            } => format!("{BOT_ALIAS_ARN_RESOURCE_TYPE}/{bot_id}/{bot_alias_id}"),
        }
    }
}

/// The resource `resource_arn` names, or `None` when it names no resource a Lex V2
/// resource policy can be attached to.
///
/// The ARN is read through the one parse every service reads a caller-supplied ARN with
/// (`service_common::arn`): it has to be a well-formed ARN of the Lex vendor, and its
/// resource field has to be one of the two forms above, with every identifier present.
/// The Region and the account are deliberately not matched — this store serves one
/// account and the resources it holds are not per-Region — so what decides is the
/// resource the ARN addresses.
#[must_use]
pub fn policy_resource(resource_arn: &str) -> Option<PolicyResource> {
    let arn = ::service_common::arn::parse_of(resource_arn, LEX_ARN_VENDOR)?;
    let mut fields = arn.resource.split('/');
    let resource_type = fields.next()?;
    let resolved = match resource_type {
        BOT_ARN_RESOURCE_TYPE => PolicyResource::Bot {
            bot_id: non_empty(fields.next())?.to_string(),
        },
        BOT_ALIAS_ARN_RESOURCE_TYPE => PolicyResource::BotAlias {
            bot_id: non_empty(fields.next())?.to_string(),
            bot_alias_id: non_empty(fields.next())?.to_string(),
        },
        _ => return None,
    };
    // An ARN carrying more path than the form names addresses something else again.
    if fields.next().is_some() {
        return None;
    }
    Some(resolved)
}

/// `field` when it is there and not empty: an identifier an ARN leaves empty names
/// nothing.
fn non_empty(field: Option<&str>) -> Option<&str> {
    field.filter(|value| !value.is_empty())
}

/// What this control plane says when a request names a resource that has no resource
/// policy: the fixed head `There is no policy for resourceArn `, the ARN exactly as the
/// request spelled it, and the fixed tail that says what to do about it.
///
/// This is the sentence a read of a policy that is not there answers, which is the
/// recorded wording of the modelled `ResourceNotFoundException` for this slice ("You asked
/// to describe a resource that doesn't exist"), and the one every operation of the slice
/// that requires an attached policy — the read, the replace and the delete — states.
#[must_use]
pub fn no_policy_for_resource(resource_arn: &str) -> String {
    format!(
        "There is no policy for resourceArn {resource_arn}. Create a resource-based policy \
         and try your request again."
    )
}

/// What it says when a CREATE is given a resource that already carries a policy.
///
/// `CreateResourcePolicy` "creates a NEW resource policy" and takes no
/// `expectedRevisionId`, while `UpdateResourcePolicy` is the operation that "replaces the
/// existing resource policy for a bot or bot alias with a new one" — so the precondition
/// the create's modelled `PreconditionFailedException` (HTTP 412) states is that the
/// resource carries no policy yet. The sentence is the inverse of
/// [`no_policy_for_resource`], with the same fixed head and tail form and the ARN from the
/// request as its only variable part.
#[must_use]
pub fn policy_already_exists(resource_arn: &str) -> String {
    format!(
        "There is already a policy for resourceArn {resource_arn}. Update the existing \
         resource-based policy and try your request again."
    )
}

/// What it says when an edit names a revision that is not the policy's current one: the
/// revision the request asked to edit, the revision the policy is actually at and the ARN
/// the request named, all three read back so the caller can re-read the policy and retry.
///
/// `expectedRevisionId` is documented as "the identifier of the revision to edit. If this
/// ID doesn't match the current revision number, Amazon Lex returns an exception", and the
/// exception the operations that take it model for it is `PreconditionFailedException`
/// (HTTP 412). The sentence states that condition in this service's own idiom — the clause
/// that failed, then what to do about it, ending in the family's "and try your request
/// again." — with every value in it taken from the request and from the stored policy.
#[must_use]
pub fn policy_revision_mismatch(expected: &str, current: &str, resource_arn: &str) -> String {
    format!(
        "The revision ID {expected} doesn't match the current revision ID {current} of the \
         policy for resourceArn {resource_arn}. Describe the resource policy to get the \
         current revision ID and try your request again."
    )
}

/// What it says when the `policy` a request carries is not a resource-based policy
/// document: the clause of the IAM JSON policy language the document broke.
///
/// The member is documented as "a JSON structure that contains one or more statements that
/// define the policy. The policy must follow the IAM syntax … If the policy isn't valid,
/// Amazon Lex returns a validation exception", and the modelled `Policy` shape bounds only
/// its length — so the grammar is read by this service, through the ONE reading of that
/// language (`service_common::iam_policy`), and a document outside it is refused rather
/// than stored as a policy no reader could evaluate.
#[must_use]
pub fn invalid_policy_document(defect: ::service_common::iam_policy::PolicyDefect) -> String {
    format!("The resource policy is not valid: {defect}")
}

/// The resource policy of one bot or bot alias, as the create recorded it and every later
/// read reports it.
#[derive(Debug, Clone)]
pub struct ResourcePolicy {
    /// The policy document, with the insignificant whitespace between its JSON tokens
    /// dropped: a document this service takes as an opaque string member is reported back
    /// in that one form, so a caller that diffs or hashes what a read gives it sees a
    /// difference only when the document itself differs
    /// (`service_common::json_document::minified`).
    pub policy: String,
    /// Which revision of this policy the store holds: counted from
    /// [`FIRST_POLICY_REVISION`] and advanced by every edit.
    pub revision: u32,
}

impl ResourcePolicy {
    /// The policy a create records: the document it carried, at the first revision.
    #[must_use]
    pub fn created(policy: &str) -> Self {
        Self {
            policy: ::service_common::json_document::minified(policy),
            revision: FIRST_POLICY_REVISION,
        }
    }

    /// Replace the document with `policy` and mint the next revision of it.
    pub fn replace(&mut self, policy: &str) {
        self.policy = ::service_common::json_document::minified(policy);
        self.revision = self.revision.saturating_add(1).min(LAST_POLICY_REVISION);
    }

    /// This revision as the modelled `RevisionId` carries it: the decimal number.
    #[must_use]
    pub fn revision_id(&self) -> String {
        self.revision.to_string()
    }

    /// Whether a request asking to edit revision `expected` is editing the revision the
    /// store holds. A request naming NO revision edits the current one, whatever it is:
    /// "if you don't specify a revision ID, Amazon Lex will delete the current policy".
    #[must_use]
    pub fn edited_at_revision(&self, expected: Option<&str>) -> bool {
        expected.is_none_or(|expected| expected == self.revision_id())
    }

    /// The sentence that refuses an edit of this policy naming revision `expected`, or
    /// `None` when that edit is of the revision the store holds
    /// ([`ResourcePolicy::edited_at_revision`]) and so is served. The one place the
    /// precondition every edit of a policy carries is decided and worded, so the two
    /// operations that take `expectedRevisionId` cannot come to differ about it.
    #[must_use]
    pub fn revision_refusal(&self, expected: Option<&str>, resource_arn: &str) -> Option<String> {
        let expected = expected.filter(|expected| !self.edited_at_revision(Some(expected)))?;
        Some(policy_revision_mismatch(
            expected,
            &self.revision_id(),
            resource_arn,
        ))
    }
}

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// Whether this store holds the bot or bot alias `resource` names, with any due status
    /// transition of it applied first — so a resource whose create has settled by the
    /// clock is found exactly as a read of it would find it.
    pub fn holds_policy_resource(&mut self, resource: &PolicyResource) -> bool {
        match resource {
            PolicyResource::Bot { bot_id } => self.settled_bot(bot_id).is_some(),
            PolicyResource::BotAlias {
                bot_id,
                bot_alias_id,
            } => self.settled_bot_alias(bot_id, bot_alias_id).is_some(),
        }
    }

    /// The policy attached to `resource`, or `None` when it carries none.
    #[must_use]
    pub fn resource_policy(&self, resource: &PolicyResource) -> Option<&ResourcePolicy> {
        self.resource_policies.get(&resource.policy_key())
    }

    /// Attach `policy` to `resource` as its FIRST revision, and answer the record stored.
    pub fn create_resource_policy(
        &mut self,
        resource: &PolicyResource,
        policy: &str,
    ) -> ResourcePolicy {
        let created = ResourcePolicy::created(policy);
        self.resource_policies
            .insert(resource.policy_key(), created.clone());
        created
    }

    /// Replace the document of the policy attached to `resource` and answer the record as
    /// it now stands, or `None` when it carries no policy to replace.
    pub fn replace_resource_policy(
        &mut self,
        resource: &PolicyResource,
        policy: &str,
    ) -> Option<ResourcePolicy> {
        let stored = self.resource_policies.get_mut(&resource.policy_key())?;
        stored.replace(policy);
        Some(stored.clone())
    }

    /// Remove the policy attached to `resource` and answer the record that went, or `None`
    /// when it carries none.
    pub fn remove_resource_policy(&mut self, resource: &PolicyResource) -> Option<ResourcePolicy> {
        self.resource_policies.remove(&resource.policy_key())
    }
}
