// SPDX-License-Identifier: CC0-1.0

//! Which kind of AppConfig resource an extension association's `ResourceIdentifier`
//! ADDRESSES, and the refusal that names that kind when no such resource is there.
//!
//! One concern, in one file: `ResourceIdentifier` is "the ARN of an application,
//! configuration profile, or environment"
//! (`smithy_query(query="doc",shape="CreateExtensionAssociationRequest",member="ResourceIdentifier")`),
//! so the identifier a caller sends CARRIES the kind of resource it addresses. The reading
//! of that kind and the sentence an identifier resolving to nothing earns belong together —
//! the ARN itself travelled in the request, so naming the kind is the only thing the
//! refusal adds.

use super::*;

/// The kind of resource the `ResourceIdentifier` `identifier` ADDRESSES, as a
/// [`not_found_message`] names it, or `None` when the identifier addresses no resource kind
/// an extension association binds.
///
/// The kinds an association binds are the three the member documents, each spelled with the
/// token that kind's own refusals already carry ([`KIND_APPLICATION`] and its siblings), so
/// the kind is named the same way whichever operation has it as the subject. Which SEGMENT
/// of the path is the unresolvable one does not change the subject: the resource addressed
/// by an environment ARN is the environment, whether the application or the environment
/// segment is the one nothing answers to — the same reading
/// [`configuration_profile_not_found_exception`] states for an operation addressing a
/// profile by path ids.
///
/// `None` is every other identifier, and keeps the generic subject: an ARN whose resource
/// portion names a kind no association binds (a deployment, a deployment strategy, an
/// extension) addresses a resource that is not looked up here at all, and an identifier
/// that is not an ARN — an application id or name, the one non-ARN form
/// [`ComAmazonawsAppconfigAmazonappconfigState::resolve_association_resource`] resolves —
/// states no kind to name.
pub fn association_resource_kind(identifier: &str) -> Option<&'static str> {
    match parse_resource_arn(identifier)? {
        TaggedResource::Application { .. } => Some(KIND_APPLICATION),
        TaggedResource::Environment { .. } => Some(KIND_ENVIRONMENT),
        TaggedResource::ConfigurationProfile { .. } => Some(KIND_CONFIGURATION_PROFILE),
        _ => None,
    }
}

/// `Message` for a `ResourceIdentifier` that addresses no resource an extension association
/// can be bound to.
///
/// The subject is the kind that identifier addresses ([`association_resource_kind`]), the
/// identifier is echoed as the request sent it under the [`ARN_LABEL`] label, and the
/// account the lookup was scoped to is reported — so a caller that creates-if-absent learns
/// WHICH resource on the path it has to create.
pub fn association_resource_not_found(identifier: &str) -> String {
    not_found_message(
        association_resource_kind(identifier).unwrap_or(KIND_RESOURCE),
        &[(ARN_LABEL, identifier)],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}
