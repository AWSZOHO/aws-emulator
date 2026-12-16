// SPDX-License-Identifier: CC0-1.0

//! The `ARN` the tagging operations take, read for its FORM.
//!
//! `AddTags`, `ListTags` and `RemoveTags` each take an `ARN` the model constrains by LENGTH
//! alone (`@length(min: 20, max: 2048)` with pattern `.*`), so the request boundary admits
//! any text of that size and reading the value is the service's own job. The service tags
//! three resources — a domain, an application and a direct query data source — and it
//! addresses each of them by an ARN of its own namespace, so a value that cannot be read as
//! one of those ARNs names no resource this service could ever tag, whatever the account
//! holds: that is a fact of the VALUE and is refused as a malformed ARN.
//!
//! It is a FORM test only, and the two answers are deliberately different: a value this
//! module rejects could name nothing in any account, while one it admits is an ARN whose
//! resource the account either holds or does not — which the store is what answers
//! ([`super::ComAmazonawsOpensearchAmazonopensearchserviceState::tagged_resource`]). WHICH
//! refusal that second answer is depends on the resource the ARN NAMES
//! ([`absent_tagged_resource`]): each of the three resources has its own surface, and a miss
//! on one of them is stated the way that surface states one rather than as a miss on a
//! domain whatever the ARN named.
//!
//! Nothing here reaches the clock or the store: each rule is a pure function of the value a
//! request carried, so the same value decides the same way twice.

use ::service_common::arn;

use crate::ops::types::{ResourceNotFoundException, ValidationException};

/// The resource types the three tagging operations' `ARN` can name: the resources this
/// service tags, as the ARN each of them is addressed by spells its type —
/// [`super::domain_arn`], [`super::application_arn`] and
/// [`super::direct_query_data_source_arn`].
///
/// `AddTags` documents the member as "the Amazon Resource Name (ARN) of the domain, data
/// source, or application to attach resource tags to", so these three ARE the set, and an
/// ARN naming any other kind of resource is not a value the operation takes.
const TAGGED_RESOURCE_TYPES: [&str; 3] = ["domain", "application", "datasource"];

/// Whether `value` can be read as the ARN of a resource this service tags.
///
/// Every such ARN is minted by this service ([`::engine::emulator_arn`]), so the form is
/// the one it mints: the six ARN fields, one of this service's two namespaces in the vendor
/// field — the domain plane's for a domain, the OpenSearch Service plane's for an
/// application and for a direct query data source ([`super::ARN_NAMESPACE`],
/// [`super::OPENSEARCH_ARN_NAMESPACE`]) — a Region LABEL, an account id, and a resource
/// field naming one of the types this service tags ([`TAGGED_RESOURCE_TYPES`]) with a
/// non-empty id after it.
///
/// The Region and the account are not compared against this emulator's: an ARN of another
/// Region or another account is a well-formed ARN that names a resource this account does
/// not hold here, which is the resolution's answer rather than this one's.
#[must_use]
pub fn names_a_tagged_resource(value: &str) -> bool {
    let Some(parsed) = arn::parse(value) else {
        return false;
    };
    let of_this_service =
        parsed.vendor == super::ARN_NAMESPACE || parsed.vendor == super::OPENSEARCH_ARN_NAMESPACE;
    let addressable =
        arn::region_label(parsed.region).is_some() && arn::is_account_id(parsed.account);
    let names_a_resource = TAGGED_RESOURCE_TYPES.contains(&parsed.resource_type())
        && arn::resource_id_of_type(value, parsed.resource_type())
            .is_some_and(|id| !id.is_empty());
    of_this_service && addressable && names_a_resource
}

/// How this service states that a tagging `ARN` is not an ARN of a resource it tags: one
/// fixed sentence with no variable part.
///
/// The value could not be READ, so there is nothing of it to report back — what the caller
/// has to fix is the form of the input, not which resource it named. Distinct from
/// [`super::tagged_resource_absent`], which is what an ARN that IS one of this service's
/// answers when the account holds no such resource.
pub const MALFORMED_TAGGING_ARN: &str = "Invalid ARN format.";

/// The refusal a tagging operation answers an `ARN` that is not an ARN of a resource this
/// service tags with, or `None` for one that is.
///
/// Stated before the account's resources are consulted, because it rests on the VALUE
/// alone: a value no resource of this service could be addressed by resolves to nothing in
/// every account, so there is nothing to look up. All three tagging operations state it,
/// so a reader and the writers of one tag set refuse the same value identically.
pub fn malformed_tagging_arn_refusal(value: &str) -> Option<ValidationException> {
    if names_a_tagged_resource(value) {
        return None;
    }
    Some(ValidationException {
        message: Some(MALFORMED_TAGGING_ARN.to_string()),
    })
}

/// What a tagging operation answers for an ARN it CAN read whose resource this account does
/// not hold: the refusal the surface of the resource that ARN names states for a miss on it.
///
/// Which resource an ARN names is a fact of its resource field ([`TAGGED_RESOURCE_TYPES`]),
/// and each of those resources has its own answer to "this account holds no such resource" —
/// the domain surface's, the application surface's, the direct query data source surface's.
/// A tagging ARN resolving to nothing is a miss on the resource it NAMES, so it is answered
/// the way that resource's own surface answers one, rather than as a miss on a domain
/// whatever the ARN named.
#[derive(Debug)]
pub enum AbsentTaggedResource {
    /// The missing-resource error shape, which the reader models and the two writers do not:
    /// what the APPLICATION surface answers an id naming no application of this account with
    /// ([`super::application_not_found`]).
    NotFound(ResourceNotFoundException),
    /// The client-input error shape every tagging operation models: what the DOMAIN surface
    /// ([`super::tagged_resource_absent`]) and the direct query data source surface
    /// ([`super::direct_query_data_source_absent`]) answer a miss with.
    Invalid(ValidationException),
}

impl AbsentTaggedResource {
    /// The sentence this refusal states, whatever shape it travels in — so an operation
    /// that models only one of the two shapes states the same sentence in the shape it has.
    #[must_use]
    pub fn message(&self) -> Option<String> {
        match self {
            Self::NotFound(error) => error.message.clone(),
            Self::Invalid(error) => error.message.clone(),
        }
    }
}

/// The refusal for a readable tagging `ARN` whose resource the account does not hold, keyed
/// by the resource the ARN names.
///
/// An ARN naming none of the resources this service tags never reaches here: that is a fact
/// of the value, answered by [`malformed_tagging_arn_refusal`] before any resource is
/// resolved. The domain's answer is the fallback for a value read this far, so every path
/// states something.
#[must_use]
pub fn absent_tagged_resource(value: &str) -> AbsentTaggedResource {
    match arn::parse(value).map(|parsed| parsed.resource_type()) {
        // "Application does not exist": the sentence the application's own CRUD surface
        // states, which names no id — the ARN is the one the request is about.
        Some("application") => AbsentTaggedResource::NotFound(super::application_not_found()),
        // The direct query data source surface's own sentence for a name resolving to none.
        Some("datasource") => {
            AbsentTaggedResource::Invalid(super::direct_query_data_source_absent())
        }
        _ => AbsentTaggedResource::Invalid(super::tagged_resource_absent()),
    }
}

/// The same refusal in the ONE shape a tagging WRITER models: `AddTags` and `RemoveTags`
/// declare no missing-resource error at all, so the sentence the resource's own surface
/// states travels in their client-input shape instead.
#[must_use]
pub fn absent_tagged_resource_as_validation(value: &str) -> ValidationException {
    match absent_tagged_resource(value) {
        AbsentTaggedResource::Invalid(error) => error,
        absent => ValidationException {
            message: absent.message(),
        },
    }
}
