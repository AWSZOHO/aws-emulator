// SPDX-License-Identifier: CC0-1.0

//! The RESTRICTED glossary terms an asset carries: which terms may be associated with one,
//! and what every operation that reports an asset reports for them.
//!
//! A restricted — "governed" — term is an entry of a glossary that carries the
//! `ASSET_GOVERNED_TERMS` usage restriction ("The glossary terms in a restricted glossary",
//! smithy_query operation="AssociateGovernedTerms"), so what makes a term associable is the
//! glossary it is an entry of and the term's own status, never the asset it is attached to.
//!
//! The association is held on the ASSET rather than on one of its revisions:
//! `AssociateGovernedTermsInput` names no revision (smithy_query
//! operation="AssociateGovernedTerms"), so the terms live on [`Asset`] beside the ownership
//! transfer and the time series, and recording a new revision neither duplicates nor drops
//! them. That is also why every report of an asset — and of the catalog record of one —
//! reports the terms the asset carries NOW rather than a snapshot taken when some earlier
//! call ran: a revision's `glossaryTerms` belong to that revision, a governed term belongs
//! to the asset.

use super::{term_usage_restrictions, Asset, Domain, GLOSSARY_TERM_STATUS_ENABLED};

/// The only member of `GlossaryUsageRestriction` (model enum
/// `com.amazonaws.datazone#GlossaryUsageRestriction`: ASSET_GOVERNED_TERMS) — the
/// restriction that makes a glossary's terms associable as an asset's governed terms.
pub const GLOSSARY_USAGE_RESTRICTION_ASSET_GOVERNED_TERMS: &str = "ASSET_GOVERNED_TERMS";

/// The most restricted glossary terms one asset carries.
///
/// The modelled bound, not a chosen one: `governedGlossaryTerms` is reported with length
/// 0..20 wherever an asset is reported (smithy_query shape="GetAssetOutput"), so an asset
/// holding more could not be reported at all. One call associates at most five of them
/// (`AssociateGovernedTermsInput$governedGlossaryTerms` is 1..5), so the bound is reached
/// by repeating the call and the refusal past it is the `ValidationException` the operation
/// models.
pub const MAX_GOVERNED_TERMS_PER_ASSET: usize = 20;

/// The `ValidationException` message a request naming a term that is not
/// [`GLOSSARY_TERM_STATUS_ENABLED`] is refused with.
///
/// Recorded behaviour: the fixed text `GlossaryTerm: ` … ` is not enabled`, with the one
/// variable part read from the REQUEST — the `GlossaryTermId` it named, which carries no
/// `@sensitive` trait (smithy_query shape="GlossaryTermId"), so naming it reveals nothing
/// the model withholds.
#[must_use]
pub fn governed_term_not_enabled_message(term_id: &str) -> String {
    format!("GlossaryTerm: {term_id} is not enabled")
}

/// The `ValidationException` message a request naming a term whose glossary carries no
/// [`GLOSSARY_USAGE_RESTRICTION_ASSET_GOVERNED_TERMS`] restriction is refused with: only a
/// restricted glossary's terms are governed terms, so a term of any other glossary is bad
/// input for this member.
///
/// Worded in the form the service's recorded refusal of an unusable term takes
/// ([`governed_term_not_enabled_message`]), with the same one variable part read from the
/// request.
#[must_use]
pub fn governed_term_not_restricted_message(term_id: &str) -> String {
    format!("GlossaryTerm: {term_id} is not in a restricted glossary")
}

/// The `ValidationException` message a request that would take an asset past
/// [`MAX_GOVERNED_TERMS_PER_ASSET`] is refused with: the one variable part is the bound
/// itself, which the model states.
#[must_use]
pub fn too_many_governed_terms_message() -> String {
    format!(
        "An asset carries at most {MAX_GOVERNED_TERMS_PER_ASSET} restricted glossary terms, \
         so governedGlossaryTerms cannot be associated"
    )
}

/// Why a request's `governedGlossaryTerms` cannot be associated with an asset, as the
/// modelled error each case is answered with.
///
/// A closed set, so a handler cannot invent a third way to refuse the member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GovernedTermRefusal {
    /// The domain holds no glossary term under one of the ids named: a resource the
    /// request addresses is not there, so the call is answered as a miss.
    TermNotFound,
    /// Every term named is stored, but one of them cannot be associated: bad input,
    /// answered with this message.
    Invalid(String),
}

/// The governed terms `asset` carries once `requested` is associated with it, or why that
/// association is refused.
///
/// Associating is a UNION: a term the asset already carries is not carried twice, and the
/// order is the order the terms were first associated in, so repeating a call leaves the
/// asset exactly as the first one did. Every term named is resolved against the domain
/// BEFORE anything is written, so a refused call leaves the asset untouched.
pub fn governed_terms_after_association(
    domain: &Domain,
    asset: &Asset,
    requested: &[String],
) -> Result<Vec<String>, GovernedTermRefusal> {
    let mut associated = asset.governed_glossary_terms.clone();
    for term_id in requested {
        let term = domain
            .glossary_terms
            .get(term_id)
            .ok_or(GovernedTermRefusal::TermNotFound)?;
        // A term that is not enabled is not usable, so it cannot be put in front of an
        // asset's consumers.
        if term.status != GLOSSARY_TERM_STATUS_ENABLED {
            return Err(GovernedTermRefusal::Invalid(
                governed_term_not_enabled_message(term_id),
            ));
        }
        // A governed term is an entry of a RESTRICTED glossary; a term of any other
        // glossary is attached through an asset's own `glossaryTerms` instead.
        if !is_restricted_glossary(domain, &term.glossary_id) {
            return Err(GovernedTermRefusal::Invalid(
                governed_term_not_restricted_message(term_id),
            ));
        }
        if !associated.iter().any(|held| held == term_id) {
            associated.push(term_id.clone());
        }
    }
    if associated.len() > MAX_GOVERNED_TERMS_PER_ASSET {
        return Err(GovernedTermRefusal::Invalid(too_many_governed_terms_message()));
    }
    Ok(associated)
}

/// Whether the glossary `glossary_id` of `domain` is a RESTRICTED glossary: one whose
/// `usageRestrictions` carry [`GLOSSARY_USAGE_RESTRICTION_ASSET_GOVERNED_TERMS`], read
/// through the same lookup a term reports its restriction with
/// ([`super::term_usage_restrictions`]), so the two cannot disagree about one glossary.
#[must_use]
pub fn is_restricted_glossary(domain: &Domain, glossary_id: &str) -> bool {
    term_usage_restrictions(domain, glossary_id).is_some_and(|restrictions| {
        restrictions
            .iter()
            .any(|restriction| restriction == GLOSSARY_USAGE_RESTRICTION_ASSET_GOVERNED_TERMS)
    })
}

/// The `governedGlossaryTerms` an operation reporting an asset by TERM ID answers with.
///
/// Shared by every such operation (`GetAsset`, `CreateAsset`, `CreateAssetRevision`, the
/// inventory search's asset item), so none of them can report a different set for the same
/// stored asset. An asset carrying none reports no member at all rather than an empty list:
/// nothing has been associated with it.
#[must_use]
pub fn governed_glossary_terms_view(asset: &Asset) -> Option<Vec<String>> {
    (!asset.governed_glossary_terms.is_empty()).then(|| asset.governed_glossary_terms.clone())
}

/// The `governedGlossaryTerms` a report of an asset's CATALOG RECORD answers with: each
/// term the asset carries now as a `DetailedGlossaryTerm` — its name and short description
/// — resolved against the domain's stored terms the way a listing's other terms are
/// ([`super::listing_glossary_terms`]).
///
/// EMPTY rather than missing when the published entity carries none, which is how every
/// list member of a listing's item is reported; empty too when the catalog's record
/// outlives the entity it records, since a deleted asset carries nothing.
#[must_use]
pub fn governed_detailed_terms(
    domain: &Domain,
    entity_id: &str,
) -> Vec<crate::ops::types::DetailedGlossaryTerm> {
    let Some(asset) = domain.assets.get(entity_id) else {
        return Vec::new();
    };
    super::detailed_glossary_terms(&super::listing_glossary_terms(
        domain,
        &asset.governed_glossary_terms,
    ))
}
