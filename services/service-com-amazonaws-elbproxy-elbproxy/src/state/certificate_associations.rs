// SPDX-License-Identifier: CC0-1.0

//! WHICH certificates a proxy presents, as this service stores it.
//!
//! "An association between an ACM certificate and a proxy" (`CertificateAssociation`) is the
//! only thing this service holds about a certificate: the certificate itself is Certificate
//! Manager's resource and nothing about it is copied here — not its domain, its status or
//! its key material — so a record is the ARN the association was made against plus the
//! instants this service's own answers are read from.
//!
//! The association's own [`CertificateAssociationStatus`] is DERIVED on every read rather
//! than frozen when it was made: `AssociateCertificate` hands back an association that is
//! still being put in place (`associate-in-progress`, "the certificate is being associated
//! with the proxy"), and the clock owes it `active` ("the certificate is associated and
//! available to the proxy") [`super::PROXY_READY_AFTER`] later — whether or not anybody
//! calls again, exactly as a proxy's own status is owed `active`
//! ([`super::Proxy::status`]). The instant that move falls due is STORED
//! ([`CertificateAssociationRecord::active_at`]), so nothing sleeps for it.

use std::time::SystemTime;

use super::{as_timestamp, Proxy, PROXY_READY_AFTER};
use crate::ops::types::{CertificateAssociation, CertificateAssociationStatus};

/// The status code of an association that is still being put in place:
/// `CertificateAssociationStatusCode`'s `associate-in-progress`, "the certificate is being
/// associated with the proxy"
/// (`smithy_query(query="shape",shape="CertificateAssociationStatusCode")`).
pub const ASSOCIATION_IN_PROGRESS: &str = "associate-in-progress";

/// The status code of an association that is in place: `active`, "the certificate is
/// associated and available to the proxy".
pub const ASSOCIATION_ACTIVE: &str = "active";

/// The most certificates one proxy holds associations for.
///
/// The store grows one record per `AssociateCertificate` call, so without a ceiling a
/// caller could grow one proxy's record until the host ran out of memory. AWS publishes no
/// certificates-per-proxy quota for this service, so the bound is the one the SHARED
/// certificate-association directory already accounts a single resource's references under
/// ([`::service_common::acm_certificate_associations::MAX_CERTIFICATES_PER_RESOURCE`]) —
/// so nothing this store holds goes unaccounted for in the directory the service that owns
/// the certificates reads. Past it an association is refused with the modelled
/// `ServiceQuotaExceededException` rather than stored.
pub const MAX_CERTIFICATES_PER_PROXY: usize =
    ::service_common::acm_certificate_associations::MAX_CERTIFICATES_PER_RESOURCE;

/// The message a call naming a certificate Certificate Manager holds none of is refused
/// with.
///
/// Built from the request: the identifier it named is the only thing the caller can act on,
/// and it is reported verbatim — the fixed text is `Certificate not found: ` and the
/// identifier follows it, the way this service words the same refusal about a proxy
/// ([`super::proxy_not_found_message`]).
///
/// The ONE wording, shared by every operation that resolves a `certificateIdentifier`.
pub fn certificate_not_found_message(identifier: &str) -> String {
    format!("Certificate not found: {identifier}")
}

/// The message an association past [`MAX_CERTIFICATES_PER_PROXY`] is refused with, naming
/// the ceiling it would have to fit.
pub fn certificates_per_proxy_message(limit: usize) -> String {
    format!(
        "You have reached the maximum number of certificates ({limit}) that can be \
         associated with a proxy."
    )
}

/// One certificate's association with a proxy, as stored.
///
/// Both instants are the association's own: the one it was made at, which
/// `CertificateAssociation$createdAt` reports, and the one its `associate-in-progress` ->
/// `active` move falls due at, which its status is read against.
#[derive(Debug, Clone)]
pub struct CertificateAssociationRecord {
    /// The ARN of the ACM certificate this association was made against — the key the
    /// proxy's record holds it under and the value `certificateArn` reports.
    pub certificate_arn: String,
    /// When the association was made.
    pub associated_at: SystemTime,
    /// When this association's `associate-in-progress` -> `active` move falls due
    /// ([`PROXY_READY_AFTER`]).
    pub active_at: SystemTime,
}

impl CertificateAssociationRecord {
    /// The association of `certificate_arn` made at `now`, with the instant the clock owes
    /// it `active` recorded from here.
    pub fn associated(certificate_arn: String, now: SystemTime) -> Self {
        Self {
            certificate_arn,
            associated_at: now,
            active_at: now + PROXY_READY_AFTER,
        }
    }

    /// This association's status as of `now`.
    ///
    /// DERIVED, not stored, for the reason the module documents. `reasons` is `@required`
    /// and is empty for both codes: no reason applies to an association that is simply
    /// being put in place or simply serving.
    pub fn status(&self, now: SystemTime) -> CertificateAssociationStatus {
        let code = match now < self.active_at {
            true => ASSOCIATION_IN_PROGRESS,
            false => ASSOCIATION_ACTIVE,
        };
        CertificateAssociationStatus {
            code: code.to_string(),
            reasons: Vec::new(),
        }
    }

    /// The stored association as the `CertificateAssociation` every operation that reports
    /// one hands back.
    pub fn to_wire(&self, now: SystemTime) -> CertificateAssociation {
        CertificateAssociation {
            certificate_arn: self.certificate_arn.clone(),
            status: self.status(now),
            created_at: Some(as_timestamp(self.associated_at)),
        }
    }
}

impl Proxy {
    /// Every ACM certificate this proxy presents, in ARN order so two reads of one proxy
    /// report the same list.
    pub fn presented_certificate_arns(&self) -> Vec<String> {
        self.certificate_associations.keys().cloned().collect()
    }

    /// Associate `certificate_arn` with this proxy as of `now`, and answer the association
    /// the proxy now holds.
    ///
    /// `AssociateCertificate` is `@idempotent`, so a repeat of it names a certificate this
    /// proxy already presents: the record that call made is answered unchanged rather than
    /// re-dated, which is what makes the repeat report what the first call reported.
    pub fn associate_certificate(
        &mut self,
        certificate_arn: String,
        now: SystemTime,
    ) -> &CertificateAssociationRecord {
        self.certificate_associations
            .entry(certificate_arn.clone())
            .or_insert_with(|| CertificateAssociationRecord::associated(certificate_arn, now))
    }

    /// Whether associating `certificate_arn` would take this proxy past
    /// [`MAX_CERTIFICATES_PER_PROXY`].
    ///
    /// A certificate the proxy already presents never does: a repeat of an `@idempotent`
    /// call stores nothing new, so it is answered from the record rather than refused for
    /// want of room.
    pub fn certificate_ceiling_reached(&self, certificate_arn: &str) -> bool {
        !self.certificate_associations.contains_key(certificate_arn)
            && self.certificate_associations.len() >= MAX_CERTIFICATES_PER_PROXY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A proxy holding no association, to associate certificates with.
    fn proxy(now: SystemTime) -> Proxy {
        Proxy {
            arn: super::super::proxy_arn("us-west-2", "px", "0123456789abcdef"),
            name: "px".to_string(),
            proxy_type: "envoy".to_string(),
            proxy_version: "1.27".to_string(),
            role_arn: "arn:aws:iam::123456789012:role/elb-proxy".to_string(),
            network_configuration: crate::ops::types::ProxyNetworkConfiguration::default(),
            created_at: now,
            ready_at: now + PROXY_READY_AFTER,
            customer_kms_key_arn: None,
            config_file: None,
            config_archive: None,
            updates: ::std::collections::BTreeMap::new(),
            attributes: ::std::collections::BTreeMap::new(),
            tags: ::std::collections::BTreeMap::new(),
            certificate_associations: ::std::collections::BTreeMap::new(),
            client_token: None,
        }
    }

    /// An ACM certificate ARN of the form `CertificateIdentifier`'s pattern requires,
    /// numbered.
    fn certificate(index: usize) -> String {
        format!("arn:aws:acm:us-west-2:123456789012:certificate/cert-{index:06}")
    }

    /// RULE: an association is handed back still being put in place and the clock owes it
    /// `active` one span later, whatever instant it is read at.
    #[test]
    fn an_associations_status_is_read_against_the_clock() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let record = CertificateAssociationRecord::associated(certificate(1), made_at);
        // The rows span the span the move falls due over: the instant it was made, inside
        // the span, the instant it falls due, and well past it.
        let rows: &[(&str, SystemTime, &str)] = &[
            ("the instant it was made", made_at, ASSOCIATION_IN_PROGRESS),
            (
                "inside the span",
                made_at + PROXY_READY_AFTER / 2,
                ASSOCIATION_IN_PROGRESS,
            ),
            (
                "the instant it falls due",
                made_at + PROXY_READY_AFTER,
                ASSOCIATION_ACTIVE,
            ),
            (
                "well past it",
                made_at + PROXY_READY_AFTER + Duration::from_secs(3_600),
                ASSOCIATION_ACTIVE,
            ),
        ];
        for (case, read_at, expected) in rows {
            let status = record.status(*read_at);
            assert_eq!(
                status.code, *expected,
                "case {case:?}: expected status {expected}, got {status:?}"
            );
            assert!(
                status.reasons.is_empty(),
                "case {case:?}: expected no status reason, got {:?}",
                status.reasons
            );
        }
        assert_eq!(
            record.to_wire(made_at).created_at.map(|at| at.secs()),
            Some(as_timestamp(made_at).secs()),
            "case \"the reported association\": expected the instant it was made, got {:?}",
            record.to_wire(made_at).created_at
        );
    }

    /// RULE: a repeat of the `@idempotent` association answers the record the first call
    /// made, and the proxy holds one record per certificate however often it is called.
    #[test]
    fn re_associating_a_held_certificate_answers_the_record_it_already_made() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        let first = held.associate_certificate(certificate(1), made_at).clone();

        // The rows span what a repeat can differ in: the instant it arrives at, and
        // whether the association's own move has fallen due in between.
        let rows: &[(&str, Duration)] = &[
            ("the same instant", Duration::ZERO),
            ("inside the span", PROXY_READY_AFTER / 2),
            ("past the span", PROXY_READY_AFTER + Duration::from_secs(60)),
        ];
        for (case, later) in rows {
            let repeated = held
                .associate_certificate(certificate(1), made_at + *later)
                .clone();
            assert_eq!(
                (repeated.associated_at, repeated.active_at),
                (first.associated_at, first.active_at),
                "case {case:?}: expected the record the first call made, got {repeated:?}"
            );
            assert_eq!(
                held.presented_certificate_arns(),
                vec![certificate(1)],
                "case {case:?}: expected one association on the proxy, got {:?}",
                held.presented_certificate_arns()
            );
        }
    }

    /// RULE: a proxy holds at most [`MAX_CERTIFICATES_PER_PROXY`] associations — past the
    /// ceiling a certificate it does not already present is refused, while one it does is
    /// still answered.
    #[test]
    fn a_proxys_associations_are_bounded() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        for index in 0..MAX_CERTIFICATES_PER_PROXY {
            assert!(
                !held.certificate_ceiling_reached(&certificate(index)),
                "case \"filling to the ceiling\": expected room for certificate {index}, got \
                 {} association(s)",
                held.presented_certificate_arns().len()
            );
            held.associate_certificate(certificate(index), made_at);
        }
        assert!(
            held.certificate_ceiling_reached(&certificate(MAX_CERTIFICATES_PER_PROXY)),
            "case \"one past the ceiling\": expected a fresh certificate to be refused, got \
             {} association(s)",
            held.presented_certificate_arns().len()
        );
        assert!(
            !held.certificate_ceiling_reached(&certificate(0)),
            "case \"a certificate already presented\": expected the repeat to be answered at \
             the ceiling"
        );
    }
}
