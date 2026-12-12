// SPDX-License-Identifier: CC0-1.0

//! How a write that REFERENCES imported certificates resolves those references.
//!
//! A `CertificateIds` entry is not a value the caller invents: it is a reference to a
//! certificate `ImportCertificate` minted and [`Certificate`] records, and the record it
//! names is what an AS2 exchange later signs and encrypts with. So a write carrying one
//! RESOLVES it against the certificate map before it stores anything, exactly as an
//! agreement write resolves the server and the profiles it references
//! ([`ComAmazonawsTransferTransferserviceState::profiles`]): an id the store holds no
//! certificate for is refused with the modelled not-found, and the resource the write
//! addressed keeps the attachments it already had.
//!
//! The reference is resolved against STATE and never against the id's form: the modelled
//! `CertificateId` pattern is enforced before a handler runs, so an id reaching here is
//! well formed, and a certificate that WAS imported and has since been deleted no longer
//! resolves either.
//!
//! The wording is this condition's own ([`unresolved_certificate`]) rather than the fixed
//! text a request that ADDRESSES a missing certificate is refused with
//! ([`unknown_certificate`]): the service states an unresolvable reference by naming the
//! id in the sentence, so the text is a template whose one variable part is read off the
//! REQUEST — the same exception this module's parent header records for the one other
//! condition AWS words that way.

use super::*;

/// The not-found payload for a certificate id a write REFERENCES that the store holds no
/// imported certificate for — never imported, or already deleted.
///
/// `Resource`/`ResourceType` carry the id and the resource kind like every other
/// not-found of this service; the `Message` is the service's sentence for this condition,
/// `Unknown certificate ` followed by the unresolvable id as the request spelled it.
pub fn unresolved_certificate(certificate_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("{} {certificate_id}", NOT_FOUND_CERTIFICATE.message),
        resource: certificate_id.to_string(),
        resource_type: NOT_FOUND_CERTIFICATE.resource_type.to_string(),
    }
}

impl ComAmazonawsTransferTransferserviceState {
    /// The FIRST entry of `certificate_ids` this store holds no imported certificate
    /// for, in the order the request carried them — `None` when every entry resolves,
    /// which includes a write that names no entry at all.
    ///
    /// The first one is what the refusal reports: a caller fixing its request reaches
    /// that entry before any later one, and reporting one unresolvable reference per
    /// refusal keeps the error the same shape whichever list was sent.
    pub fn unresolved_certificate_id<'a>(
        &self,
        certificate_ids: impl IntoIterator<Item = &'a str>,
    ) -> Option<&'a str> {
        certificate_ids
            .into_iter()
            .find(|certificate_id| !self.certificates.contains_key(*certificate_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store holding one imported certificate under `certificate_id`.
    fn store_holding(certificate_id: &str) -> ComAmazonawsTransferTransferserviceState {
        let mut state = ComAmazonawsTransferTransferserviceState::default();
        state.certificates.insert(
            certificate_id.to_string(),
            Certificate {
                certificate_id: certificate_id.to_string(),
                arn: certificate_arn(DEFAULT_REGION, certificate_id),
                usage: "SIGNING".to_string(),
                certificate_type: CERTIFICATE_TYPE_CERTIFICATE.to_string(),
                ..Certificate::default()
            },
        );
        state
    }

    /// RULE: the resolution answers the first entry the store holds no certificate for,
    /// whatever the list's length and wherever the unresolvable entry sits in it.
    #[test]
    fn the_first_unresolvable_reference_is_the_one_reported() {
        // `CertificateId`s (`len 22..22`, `^cert-([0-9a-f]{17})$`) the store never
        // minted, beside the one it holds.
        const HELD: &str = "cert-0123456789abcdef0";
        const GHOSTS: [&str; 2] = ["cert-00000000000000000", "cert-fffffffffffffffff"];
        let state = store_holding(HELD);

        // (what the row varies, the list the write carries, the entry the rule reports)
        let rows: [(&str, Vec<&str>, Option<&str>); 7] = [
            ("no entry at all", Vec::new(), None),
            ("the held id alone", vec![HELD], None),
            ("the held id twice", vec![HELD, HELD], None),
            ("an unresolvable entry alone", vec![GHOSTS[0]], Some(GHOSTS[0])),
            (
                "an unresolvable entry after the held one",
                vec![HELD, GHOSTS[1]],
                Some(GHOSTS[1]),
            ),
            (
                "an unresolvable entry before the held one",
                vec![GHOSTS[1], HELD],
                Some(GHOSTS[1]),
            ),
            (
                "two unresolvable entries",
                vec![GHOSTS[1], GHOSTS[0]],
                Some(GHOSTS[1]),
            ),
        ];

        for (case, carried, expected) in rows {
            let reported = state.unresolved_certificate_id(carried.iter().copied());
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: the reference is resolved against STATE, so a certificate the store no
    /// longer holds stops resolving.
    #[test]
    fn a_reference_stops_resolving_once_the_certificate_is_gone() {
        const HELD: &str = "cert-0a1b2c3d4e5f60718";
        let mut state = store_holding(HELD);
        assert_eq!(
            state.unresolved_certificate_id([HELD]),
            None,
            "case \"the imported certificate\": expected it to resolve"
        );

        state.certificates.remove(HELD);
        assert_eq!(
            state.unresolved_certificate_id([HELD]),
            Some(HELD),
            "case \"the deleted certificate\": expected the id to stop resolving"
        );
    }

    /// RULE (wording): the refusal names the unresolvable id in the sentence and carries
    /// it in `Resource`, under the certificate resource kind.
    #[test]
    fn the_refusal_names_the_unresolvable_certificate_id() {
        for certificate_id in ["cert-00000000000000000", "cert-fffffffffffffffff"] {
            let error = unresolved_certificate(certificate_id);
            assert_eq!(
                error.message,
                format!("Unknown certificate {certificate_id}"),
                "case {certificate_id:?}: unexpected Message {:?}",
                error.message
            );
            assert_eq!(
                error.resource, certificate_id,
                "case {certificate_id:?}: expected the id in Resource, got {:?}",
                error.resource
            );
            assert_eq!(
                error.resource_type, "Certificate",
                "case {certificate_id:?}: unexpected ResourceType {:?}",
                error.resource_type
            );
        }
    }
}
