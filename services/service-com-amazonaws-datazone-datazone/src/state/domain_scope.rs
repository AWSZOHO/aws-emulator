// SPDX-License-Identifier: CC0-1.0

//! The DOMAIN SCOPE a request is decided in: which identifier the caller holds a permission
//! on, and which identifier this store still keeps a record under at all.
//!
//! A DataZone permission is held ON a domain, and the service decides a domain-scoped request
//! by authorization BEFORE it resolves the domain or any resource inside it. Four different
//! questions follow from that, and each is asked in one place:
//!
//! * [`ComAmazonawsDatazoneDatazoneState::held_domain`] — does this account still hold a
//!   domain under this identifier at all? A delete TAKES the domain, so a record carrying the
//!   terminal status is an absent domain, and the operation that resolves its domain rather
//!   than denying reports its own miss for it.
//! * [`ComAmazonawsDatazoneDatazoneState::authorizes_domain`] — may the caller act in this
//!   domain at all? Every domain-scoped handler asks this first. A domain a delete has TAKEN
//!   is no longer one the account holds, so a request addressing an identifier that never
//!   named a domain and one addressing a domain whose delete has taken it are refused the
//!   SAME way: the refusal of a permission the caller does not hold
//!   ([`super::not_permitted_message`], or [`super::DOMAIN_SCOPE_DENIED_MESSAGE`] where the
//!   request's own identifier IS the scope). Nothing of the store appears in that refusal, so
//!   it discloses neither that the identifier once named a domain nor that it never did.
//! * [`super::ComAmazonawsDatazoneDatazoneState::live_domain`] — is this a domain to act IN?
//!   A domain is that only while it is `AVAILABLE`: a domain whose delete is under way holds
//!   nothing a caller still reaches, because its contents are going with it, and a request
//!   that would hang a NEW resource off such a domain conflicts with the status it is in.
//! * [`ComAmazonawsDatazoneDatazoneState::records_domain`] — does the store still keep a
//!   record under this identifier, in whatever status it carries? Only the domain's own
//!   status read asks this: a delete reports the terminal status it reached, and that status
//!   is what the caller polls the domain for until its record is reaped
//!   (`super::ComAmazonawsDatazoneDatazoneState::settle_clock`).

use super::{ComAmazonawsDatazoneDatazoneState, Domain, DOMAIN_STATUS_DELETED};

impl ComAmazonawsDatazoneDatazoneState {
    /// The domain `domain_identifier` the ACCOUNT still holds: the record a delete has not
    /// taken, whatever other status it carries.
    ///
    /// The one reading of "this account holds a domain under this identifier", shared by the
    /// authorization question below and by the one operation that RESOLVES its domain rather
    /// than denying (`CreateProject`), so the rule that a DELETED record is an ABSENT domain
    /// lives in one place.
    #[must_use]
    pub fn held_domain(&self, domain_identifier: &str) -> Option<&Domain> {
        self.domains
            .get(domain_identifier)
            .filter(|domain| domain.status != DOMAIN_STATUS_DELETED)
    }

    /// Whether a request scoped to the domain `domain_identifier` is authorized.
    ///
    /// A caller holds nothing on an identifier this account holds no domain under — whether
    /// the store never held one under it, or held one a delete has since taken — so such a
    /// request is denied rather than answered with an existence report about the domain, with
    /// a conflict about its status, or with a miss about something inside it.
    #[must_use]
    pub fn authorizes_domain(&self, domain_identifier: &str) -> bool {
        self.held_domain(domain_identifier).is_some()
    }

    /// Whether this store still keeps a domain record under `domain_identifier`, whatever
    /// status that record carries.
    ///
    /// The question the domain's OWN status read settles, and nothing else: a delete reports
    /// the terminal status it reached, so the domain reads back with that status until the
    /// clock reaps its record, after which the identifier names no domain at all.
    #[must_use]
    pub fn records_domain(&self, domain_identifier: &str) -> bool {
        self.domains.contains_key(domain_identifier)
    }
}
