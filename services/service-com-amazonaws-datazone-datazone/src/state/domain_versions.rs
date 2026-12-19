// SPDX-License-Identifier: CC0-1.0

//! Which of this service's API families a domain SERVES at all, decided by the version the
//! domain was created at.
//!
//! A concern of its own, so it lives in its own module beside `state.rs`; everything it
//! declares is re-exported there, so a handler reaches it as `crate::state::…` like the rest
//! of the store.
//!
//! `DomainVersion` has two members, V1 and V2
//! (`smithy_query(query="shape",shape="DomainVersion")`), and some of the resources this
//! service models exist only in the newer one. An operation on such a resource is not a
//! capability of a V1 domain at all: the whole family it belongs to is unavailable there, so
//! the call is refused for the domain's VERSION — before the request's own members are
//! examined and before anything is written — rather than answered as though the family were
//! served.

use super::{ComAmazonawsDatazoneDatazoneState, Domain};

/// The `DomainVersion` member a domain that serves the V2-only families carries (model enum
/// `com.amazonaws.datazone#DomainVersion`: V1 | V2), the companion of
/// [`super::DEFAULT_DOMAIN_VERSION`].
pub const DOMAIN_VERSION_V2: &str = "V2";

/// The `ValidationException` message a call into an API family the addressed domain's version
/// does not serve is refused with.
///
/// Fixed text for this error class: the refusal is about the VERSION of the domain, so it
/// interpolates nothing from the request — no domain identifier, no operation name and none
/// of the members the body carried.
pub const API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE: &str =
    "API not supported for domain version";

impl Domain {
    /// Whether this domain serves the API families that exist only in the newer domain
    /// version — the account pools a V2 domain resolves its accounts from.
    ///
    /// Read off the version the domain was CREATED at and stored with
    /// ([`Domain::domain_version`]), which never changes afterwards: no operation this
    /// service models moves a domain between versions.
    #[must_use]
    pub fn serves_v2_only_api(&self) -> bool {
        self.domain_version == DOMAIN_VERSION_V2
    }
}

impl ComAmazonawsDatazoneDatazoneState {
    /// Whether a call into a V2-only API family, scoped to the domain `domain_identifier`,
    /// has to be refused for that domain's version.
    ///
    /// False for an identifier this store serves no domain for, so the gate decides nothing
    /// about a domain nobody created: such a request is already denied by
    /// [`Self::authorizes_domain`], which every domain-scoped handler consults first, and a
    /// version refusal would otherwise tell an unauthorized caller which identifiers this
    /// account holds.
    #[must_use]
    pub fn refuses_v2_only_api(&self, domain_identifier: &str) -> bool {
        self.domains
            .get(domain_identifier)
            .is_some_and(|domain| !domain.serves_v2_only_api())
    }
}
