// SPDX-License-Identifier: CC0-1.0

//! A resource handler's TAGGING call that the stack's permissions do not allow: the class
//! CloudFormation files that failure under, and the guidance its resource-provider plugin
//! nests the handler's own message inside.
//!
//! A handler puts the `Tags` of a declaration in force by calling the owning service's own
//! tagging API, so a stack whose permissions withhold that one action is denied exactly that
//! call. AWS singles such a denial out from every other authorization failure, because it is
//! the one a client clears by ADDING tag permissions: the failed resource's event carries the
//! handler's message NESTED inside a sentence naming those permissions and linking the
//! remediation, and the failure is filed under the plugin's own tagging class rather than
//! under the general denial class — which is what lets a pipeline tell "grant the missing tag
//! permissions" from "this principal may not deploy this at all".
//!
//! Recorded behaviour, read from the `ResourceStatusReason` of the `AWS::SQS::Queue` whose
//! in-place tag update was denied `sqs:TagQueue` (in the behavioral corpus
//! `simparity-behavioral-aws-v1`, check `cloudformation__iam__sqs.sqs-queue-handler-\
//! permission-update-denied-then-delete-denied-recovers`, whose reason reads `Resource
//! handler returned message: "<the guidance below> Resource handler returned message: "<the
//! service's own authorization sentence and its SDK's diagnostic>"" (RequestToken: …,
//! HandlerErrorCode: UnauthorizedTaggingOperation)`). Nothing about it is this type's: the
//! guidance is the plugin's and the call it is about is the one every handler makes to apply
//! a declaration's tags, so it is decided here for every type, by the ACTION the denied call
//! invoked and never by the type that invoked it.

/// The `HandlerErrorCode` CloudFormation files a denied TAGGING call under.
///
/// It is the resource-provider PLUGIN's own class rather than one of the classes an owning
/// service's error code falls in ([`super::HANDLER_ERROR_CLASSES`]): the provider classified
/// the denial itself, from the call it was making, so the class travels as the refusal's own
/// code and is reported as it stands — the same way every other refusal a provider classified
/// before any service answered does.
pub(super) const UNAUTHORIZED_TAGGING_OPERATION: &str = "UnauthorizedTaggingOperation";

/// The sentence the plugin's tagging exception states before the message it wrapped: what
/// went wrong, what to add, and where the remediation is written down.
const TAGGING_PERMISSION_GUIDANCE: &str = "Encountered a permissions error performing a \
     tagging operation, please add required tag permissions. See \
     https://repost.aws/knowledge-center/cloudformation-tagging-permission-error for how to \
     resolve.";

/// The message a provider reports a denied tagging call with: the guidance above, then the
/// handler's own message as the plugin nests it — `nested` is that message already quoted the
/// way CloudFormation quotes a handler's answer ([`super::handler_returned_message`]), so the
/// reason carries the opener twice and the inner answer stays quoted inside the outer one.
pub(super) fn tagging_permission_message(nested: &str) -> String {
    format!("{TAGGING_PERMISSION_GUIDANCE} {nested}")
}

/// The verbs an operation that CHANGES a resource's tags without being named `Tag…` begins
/// with, each of them followed by the tags it acts on.
///
/// Source: the tag-writing operations of the services this emulator provisions over —
/// `CreateTags`/`DeleteTags` (Amazon EC2 and Amazon Redshift), `AddTags`/`RemoveTags` (Elastic
/// Load Balancing, Amazon EMR), `AddTagsToResource`/`RemoveTagsFromResource` (AWS Systems
/// Manager, Amazon RDS, Amazon ElastiCache) and `ChangeTagsForResource` (Amazon Route 53).
/// A read of the tags is none of them: it is the handler's report of what the resource
/// carries rather than the call that applies the declaration.
const TAG_WRITING_VERBS: &[&str] = &[
    "Add", "Change", "Create", "Delete", "Put", "Remove", "Set", "Update",
];

/// Whether a call of `operation` is one that APPLIES OR REMOVES a resource's tags, which is
/// the call a handler makes to put a declaration's `Tags` in force.
///
/// Two namings cover every AWS service: the tagging API named after the act itself — `Tag…`
/// and `Untag…`, which is `TagResource`/`UntagResource` for most services and the
/// resource-specific `TagQueue`/`UntagQueue`, `TagRole`/`UntagRole` spelling for the older
/// ones — and the one naming the TAGS a mutating verb acts on ([`TAG_WRITING_VERBS`]).
///
/// The name after `Tag`/`Untag` has to begin a word of its own, so that an operation about
/// something else whose name merely opens with those letters is not read as a tagging call.
pub(super) fn applies_tags(operation: &str) -> bool {
    if let Some(resource) = operation
        .strip_prefix("Untag")
        .or_else(|| operation.strip_prefix("Tag"))
    {
        return resource.starts_with(|first: char| first.is_ascii_uppercase());
    }
    TAG_WRITING_VERBS
        .iter()
        .any(|verb| operation.strip_prefix(verb).is_some_and(|rest| rest.starts_with("Tags")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a call that applies or removes a resource's TAGS is read as a tagging call,
    /// whichever of the two namings AWS gives it, and no other call is — a read of the tags
    /// and the handler's other calls among them.
    ///
    /// The rows differ along what the rule generalises over: the naming (`Tag…`/`Untag…`
    /// against a mutating verb on the tags), the service the operation belongs to, the
    /// resource-specific against the generic spelling, and — the boundary — the reads of the
    /// same tags, the calls of the same handlers that are about anything else, and a name that
    /// merely opens with the same letters.
    #[test]
    fn a_call_that_writes_tags_is_the_only_one_read_as_a_tagging_call() {
        // (the operation, whether it writes the resource's tags).
        let rows: &[(&str, bool)] = &[
            // The act named after itself, generic and resource-specific alike.
            ("TagResource", true),
            ("UntagResource", true),
            ("TagQueue", true),
            ("UntagQueue", true),
            ("TagRole", true),
            ("UntagRole", true),
            ("TagLogGroup", true),
            ("UntagLogGroup", true),
            // A mutating verb on the tags.
            ("CreateTags", true),
            ("DeleteTags", true),
            ("AddTags", true),
            ("RemoveTags", true),
            ("AddTagsToResource", true),
            ("RemoveTagsFromResource", true),
            ("ChangeTagsForResource", true),
            ("UpdateTagsForResource", true),
            // The boundary: reading the tags is not applying them.
            ("ListQueueTags", false),
            ("ListTagsForResource", false),
            ("DescribeTags", false),
            ("GetTags", false),
            ("ListTagsOfResource", false),
            // ...nor is any other call of the same handlers.
            ("CreateQueue", false),
            ("DeleteQueue", false),
            ("SetQueueAttributes", false),
            ("UpdateTable", false),
            ("CreateTable", false),
            // ...nor a name that merely opens with the same letters: the remainder has to
            // begin a word, and a call about something else named after tags states its verb
            // first (AWS Service Catalog's `CreateTagOption`), which is not a mutating verb on
            // the `Tags` themselves.
            ("Tagging", false),
            ("CreateTagOption", false),
            ("UpdateTagOption", false),
        ];
        for (operation, expected) in rows {
            let actual = applies_tags(operation);
            assert_eq!(
                actual, *expected,
                "case {operation:?}: expected applies_tags to answer {expected}, got {actual}"
            );
        }
    }

    /// RULE: the message a denied tagging call is reported with opens with the plugin's
    /// guidance — the sentence and the remediation link — and carries the handler's own
    /// answer, quoted, after it.
    #[test]
    fn the_reported_message_wraps_the_handlers_own_answer() {
        let nested = "Resource handler returned message: \"the handler's own answer\"";
        let reported = tagging_permission_message(nested);
        assert!(
            reported.ends_with(nested),
            "case \"a denied tagging call\": expected the handler's answer at the end, got \
             {reported:?}"
        );
        assert!(
            reported.starts_with("Encountered a permissions error performing a tagging \
                 operation, please add required tag permissions. See "),
            "case \"a denied tagging call\": expected the guidance to open the message, got \
             {reported:?}"
        );
        assert!(
            reported.contains(
                "https://repost.aws/knowledge-center/cloudformation-tagging-permission-error"
            ),
            "case \"a denied tagging call\": expected the remediation link, got {reported:?}"
        );
    }
}
