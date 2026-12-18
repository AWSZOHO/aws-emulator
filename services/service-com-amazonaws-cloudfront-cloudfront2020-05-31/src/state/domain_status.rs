// SPDX-License-Identifier: CC0-1.0

//! The REASON a distribution tenant's domain stands at the status it is reported under.
//!
//! `DomainResult$Status` says whether a domain is "active or inactive"; `$StatusReasonCode`
//! is "the reason for the domain's status", drawn from the modelled `StatusReasonCode` value
//! set, and `$StatusReason` "explains the reason for the domain's status". The reason is a
//! property of WHAT SERVES the domain, so it is decided from the same records the status is:
//! the certificates attached to the tenant and to the multi-tenant distribution it sits
//! under.
//!
//! The rule, as the model states the value set
//! (`smithy_query(query="doc",shape="DomainResult",member="StatusReasonCode")`):
//!
//! * an INACTIVE domain is one CloudFront does not answer viewer requests for, which it
//!   reports as control over the domain not being established
//!   ([`DOMAIN_CONTROL_NOT_ESTABLISHED`]) — the one reason the value set gives for a domain
//!   that is not active;
//! * an ACTIVE domain a certificate of the TENANT covers is served over that certificate
//!   ([`HTTPS_TENANT_CERTIFICATE`]);
//! * an active domain no tenant certificate covers, while the multi-tenant distribution
//!   names a custom certificate, is served over the DISTRIBUTION's
//!   ([`HTTPS_DISTRIBUTION_CERTIFICATE`]);
//! * an active domain neither covers is served over no certificate at all, so it is served
//!   only over HTTP ([`HTTP_ONLY_NO_COVERING_CERTIFICATE`]).
//!
//! WHICH certificate covers a domain is read where this service already reads it — the
//! tenant's own ([`crate::state::StoredDistributionTenant::certificate_covers_domain`]) and
//! the distribution's ([`crate::state::names_custom_certificate`]) — so the reason a domain
//! reports and the refusals those same records decide can never disagree.
//!
//! The two EXPIRED reasons the value set carries
//! ([`HTTP_ONLY_EXPIRED_TENANT_CERTIFICATE`] and
//! [`HTTP_ONLY_EXPIRED_DISTRIBUTION_CERTIFICATE`]) describe a certificate whose own validity
//! has run out. They are declared here because they are the value set's, and they are not
//! reported: a managed certificate of this service is pending validation and then issued
//! ([`crate::state::StoredManagedCertificate`]) and never expires, and a certificate named by
//! ARN is another service's record, which this read holds no expiry of. [`NOT_EVALUATED`] is
//! likewise the value set's and not reported: every domain this service holds has its reason
//! evaluated on every read.

/// `StatusReasonCode` `https-tenant-certificate`.
pub const HTTPS_TENANT_CERTIFICATE: &str = "https-tenant-certificate";

/// `StatusReasonCode` `https-distribution-certificate`.
pub const HTTPS_DISTRIBUTION_CERTIFICATE: &str = "https-distribution-certificate";

/// `StatusReasonCode` `http-only-expired-tenant-certificate`.
pub const HTTP_ONLY_EXPIRED_TENANT_CERTIFICATE: &str = "http-only-expired-tenant-certificate";

/// `StatusReasonCode` `http-only-expired-distribution-certificate`.
pub const HTTP_ONLY_EXPIRED_DISTRIBUTION_CERTIFICATE: &str =
    "http-only-expired-distribution-certificate";

/// `StatusReasonCode` `http-only-no-covering-certificate`.
pub const HTTP_ONLY_NO_COVERING_CERTIFICATE: &str = "http-only-no-covering-certificate";

/// `StatusReasonCode` `domain-control-not-established`.
pub const DOMAIN_CONTROL_NOT_ESTABLISHED: &str = "domain-control-not-established";

/// `StatusReasonCode` `not-evaluated`.
pub const NOT_EVALUATED: &str = "not-evaluated";

/// The reason code a domain is reported under, from the status it stands at and the
/// certificates that serve it. The rule is this module's own documentation.
///
/// `active` is the domain's reported status
/// ([`crate::state::ComAmazonawsCloudfrontCloudfront20200531State::domain_is_active`]),
/// `tenant_certificate_covers` whether a certificate attached to the tenant covers the
/// domain, and `distribution_names_certificate` whether the multi-tenant distribution the
/// tenant sits under names a custom certificate of its own.
pub fn domain_status_reason_code(
    active: bool,
    tenant_certificate_covers: bool,
    distribution_names_certificate: bool,
) -> &'static str {
    if !active {
        return DOMAIN_CONTROL_NOT_ESTABLISHED;
    }
    if tenant_certificate_covers {
        return HTTPS_TENANT_CERTIFICATE;
    }
    if distribution_names_certificate {
        return HTTPS_DISTRIBUTION_CERTIFICATE;
    }
    HTTP_ONLY_NO_COVERING_CERTIFICATE
}

/// What `DomainResult$StatusReason` "explains the reason for the domain's status" with: the
/// sentences the model gives for the reported code, which is where this service's answer about
/// a code's meaning comes from rather than from any wording of its own
/// (`smithy_query(query="doc",shape="DomainResult",member="StatusReasonCode")`).
///
/// A code this service does not report has no sentence to state, so it resolves to `None` and
/// the member is left out, exactly as it is for a domain whose reason is unknown.
pub fn domain_status_reason(code: &str) -> Option<&'static str> {
    match code {
        HTTPS_TENANT_CERTIFICATE => Some(
            "The domain is active, and a valid certificate on the distribution tenant covers \
             it. CloudFront uses that certificate for HTTPS requests for the domain.",
        ),
        HTTPS_DISTRIBUTION_CERTIFICATE => Some(
            "The domain is active, and a valid certificate on the multi-tenant distribution \
             covers it. The distribution tenant doesn't have a valid certificate that covers \
             the domain. CloudFront uses the multi-tenant distribution's certificate for HTTPS \
             requests for the domain.",
        ),
        HTTP_ONLY_NO_COVERING_CERTIFICATE => Some(
            "The domain is active, but no certificate on the distribution tenant or the \
             multi-tenant distribution covers it. CloudFront serves the domain only over HTTP, \
             and only if the cache behaviors of the multi-tenant distribution allow HTTP.",
        ),
        DOMAIN_CONTROL_NOT_ESTABLISHED => Some(
            "The domain is inactive because CloudFront couldn't validate that you control it. \
             CloudFront doesn't respond to viewer requests for the domain.",
        ),
        _ => None,
    }
}
