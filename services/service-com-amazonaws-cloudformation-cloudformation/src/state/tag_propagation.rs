// SPDX-License-Identifier: CC0-1.0

//! Which of a stack's resources a stack OPERATION's `Tags` reach.
//!
//! ## The rule this module implements
//!
//! A stack operation's `Tags` are "propagated to the resources that CloudFormation creates in
//! the stack", and a resource carries them through the OWNING SERVICE's own tagging — the tag
//! set its create takes, or the tagging calls that reconcile the set of a resource that
//! already exists. So a stack's tags reach a resource only where that service holds tags ON
//! one: a resource type whose provider definition schema declares the resource not taggable
//! holds no tag set for an operation's `Tags` to land in, and nothing about such a resource
//! changes when a deployment states the stack's tags differently.
//!
//! That is what decides which resources a TAGS-ONLY update touches. Such an update changes no
//! declaration, so the only resources it acts on are the ones it re-tags: a taggable resource
//! is updated by it — which is what its status and its per-resource events report — and a
//! resource no tag can reach is left exactly as it is, with nothing asked of its service and
//! no event recorded for it. The one reading of that question, so the deployment's own walk
//! ([`super::provisioning`]) and the plan a change set previews of the same deployment
//! ([`super::change_plan::tag_changes`]) cannot disagree about which resources an update's
//! tags touch.
//!
//! ## Bounds
//!
//! One lookup in a fixed table per resource, so the work is the deployment's own resource
//! count, already held to the per-template quota
//! ([`super::template::MAX_RESOURCES_PER_TEMPLATE`]).

use super::template;

/// The resource types whose provider definition schema declares the resource NOT taggable, so
/// that CloudFormation propagates no stack tag to one.
///
/// Every row is a type whose resource is the ACCESS POLICY of another resource: the policy is
/// not a resource of the owning service at all but a DOCUMENT that service holds about the
/// resource the declaration names — the `Policy` attribute of a queue or a topic, the policy
/// `PutBucketPolicy` attaches to a bucket — and that service's tagging calls address that
/// resource rather than the policy, so there is no tag set on the policy for a stack's tags to
/// reach. The two INLINE types of each pair are the same case as the PLURAL ones beside them:
/// which resources the policy names decides its identity
/// ([`template::composite_identity_properties`]) and nothing about its tags.
///
/// Deliberately PARTIAL and FAIL-OPEN, as every catalogue of this crate is: a type with no row
/// is treated exactly as it was before — as one a stack's tags reach — because "this emulator
/// does not record whether the type is taggable" is not "the type carries no tags". A type is
/// added here only where its schema states so, and publishing no tag PROPERTY is not that on
/// its own: CloudFormation propagates its tags to a taggable type that publishes none (an
/// `AWS::S3Tables::Table` carries the set CloudFormation gives it through that service's own
/// `TagResource`).
const UNTAGGABLE_RESOURCE_TYPES: &[&str] = &[
    template::SQS_QUEUE_POLICY,
    template::SQS_QUEUE_INLINE_POLICY,
    template::SNS_TOPIC_POLICY,
    template::SNS_TOPIC_INLINE_POLICY,
    super::provisioner::S3_BUCKET_POLICY,
    template::S3TABLES_TABLE_BUCKET_POLICY,
    template::S3TABLES_TABLE_POLICY,
    "AWS::SecretsManager::ResourcePolicy",
];

/// Whether a stack's `Tags` reach a resource of `resource_type` at all
/// ([`UNTAGGABLE_RESOURCE_TYPES`]).
///
/// `true` for every type this emulator does not record as untaggable, which is the fail-open
/// position that catalogue states.
pub fn stack_tags_reach(resource_type: &str) -> bool {
    !UNTAGGABLE_RESOURCE_TYPES.contains(&resource_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a stack's tags reach a resource only where the owning service holds tags on one —
    /// so no resource type that IS the access policy of another resource, and every type this
    /// emulator does not record as untaggable, is reached.
    ///
    /// The rows span what the rule generalises over: both halves of a policy pair (the one that
    /// names ONE resource and the one that names a LIST), all four services whose policy types
    /// are recorded, a taggable type of each of those services, a type that is taggable while
    /// publishing no `Tags` property of its own, and a type the catalogue does not record at
    /// all.
    #[test]
    fn a_stacks_tags_reach_every_type_but_the_recorded_untaggable_ones() {
        for (case, resource_type, reached) in [
            (
                "the inline policy of one queue",
                template::SQS_QUEUE_INLINE_POLICY,
                false,
            ),
            (
                "the policy over a list of queues",
                template::SQS_QUEUE_POLICY,
                false,
            ),
            (
                "the inline policy of one topic",
                template::SNS_TOPIC_INLINE_POLICY,
                false,
            ),
            (
                "the policy over a list of topics",
                template::SNS_TOPIC_POLICY,
                false,
            ),
            (
                "a bucket's policy",
                super::super::provisioner::S3_BUCKET_POLICY,
                false,
            ),
            (
                "a table bucket's policy",
                template::S3TABLES_TABLE_BUCKET_POLICY,
                false,
            ),
            ("a table's policy", template::S3TABLES_TABLE_POLICY, false),
            (
                "a secret's resource policy",
                "AWS::SecretsManager::ResourcePolicy",
                false,
            ),
            ("the queue a policy is declared on", template::SQS_QUEUE, true),
            ("the topic a policy is declared on", template::SNS_TOPIC, true),
            ("the bucket a policy is declared on", template::S3_BUCKET, true),
            (
                "the secret a resource policy is declared on",
                template::SECRETSMANAGER_SECRET,
                true,
            ),
            (
                "a taggable type that publishes no Tags property of its own",
                template::S3TABLES_TABLE,
                true,
            ),
            (
                "a type the catalogue does not record",
                "AWS::CloudFormation::WaitConditionHandle",
                true,
            ),
        ] {
            let judged = stack_tags_reach(resource_type);
            assert_eq!(
                judged, reached,
                "case {case:?}: expected a stack's tags to reach {resource_type} = {reached}, \
                 got {judged}"
            );
        }
    }
}
