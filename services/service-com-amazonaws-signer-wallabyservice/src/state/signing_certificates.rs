// SPDX-License-Identifier: CC0-1.0

//! The CERTIFICATE a signing profile signs with, and the identifier a revocation
//! check names that certificate by.
//!
//! `GetRevocationStatus` asks about three kinds of entity at once — the signing
//! profile version, the signing job and the certificates — and reports "zero or
//! more of the signing profile ARN, signing job ARN, and certificate hashes
//! supplied as input to the API" (`smithy_query(query="doc",
//! shape="GetRevocationStatusResponse", member="revokedEntities")`). The first two
//! are resolved against the records this store holds ([`super`]); this module is
//! what resolves the third.
//!
//! A certificate hash is not an identifier this service mints: it is computed from
//! the certificate's own bytes, by the recipe the member documents
//! (`smithy_query(query="doc", shape="GetRevocationStatusRequest",
//! member="certificateHashes")`) — "a subject certificate TBS hash (signed by the
//! parent CA) combined with a parent CA TBS hash", each the SHA-384 of that
//! certificate's `TBSCertificate` as lowercase hexadecimal, one after the other,
//! and "Root certificates are defined as their own CA", so a certificate sent with
//! no chain is its own parent. A holder of the certificate therefore computes the
//! same value with the published OpenSSL commands, without this service publishing
//! anything.
//!
//! WHICH certificate a signing profile signs with is the one the profile's
//! `signingMaterial` names — "The Amazon Resource Name (ARN) of the certificates
//! that is used to sign your code" — and that certificate belongs to AWS
//! Certificate Manager, not here. So the material is read from the ONE directory
//! the service that holds a certificate writes and the service that presents it
//! reads ([`::service_common::acm_certificate_key_material`]): the identifier is
//! derived from the certificate the account actually holds, and a profile naming a
//! certificate no material is held for resolves to no certificate at all — exactly
//! as a profile on a platform AWS Signer issues the certificate for itself names
//! none to begin with.
//!
//! LOCK ORDER: a reader takes [`super::service_state`] first and this directory
//! second, and nothing holds this one while taking another store, so the order
//! cannot invert.

use ::service_common::acm_certificate_key_material::{
    CertificateKeyMaterial, CertificateKeyMaterialDirectory,
};
use ::sha2::Digest as _;
use ::x509_cert::der::Encode as _;

/// The certificates a revocation check resolves a `certificateHashes` entry
/// against: the material the account holds for the certificate a signing profile
/// signs with, reached when a hash has to be resolved and not before.
///
/// Built from the engine by the handler that answers the read and handed to the one
/// reading of the records ([`super::ComAmazonawsSignerWallabyserviceState::revoked_entities`]),
/// so both endpoints of the `/revocations` route resolve a hash the same way.
pub struct SigningCertificates {
    /// The shared directory of certificate material, or `None` on an engine
    /// carrying none — on which the account holds no certificate material at all,
    /// so no hash resolves to a certificate.
    directory: Option<::engine::ServiceState<CertificateKeyMaterialDirectory>>,
}

/// Reports WHETHER certificate material can be reached, never any of it: the
/// material carries a private key, and a formatted record must not be a way to
/// read one.
impl ::std::fmt::Debug for SigningCertificates {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("SigningCertificates")
            .field("directory", &self.directory.is_some())
            .finish()
    }
}

impl SigningCertificates {
    /// The certificates reachable on `engine` — call it with a handler's
    /// `&*self.engine`.
    pub fn of_engine<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
        engine: &Eng,
    ) -> Self {
        Self {
            directory: certificate_key_material_directory(engine),
        }
    }

    /// The identifier of the certificate `certificate_arn` names, as a
    /// `certificateHashes` entry carries it ([`certificate_identifier`]).
    ///
    /// `None` for a certificate the account holds no material for — one of another
    /// account, one nothing ever brought material in for, one whose material the
    /// directory's ceiling dropped — and for material no X.509 reader accepts.
    /// Such a certificate is one nothing is known about, so no hash resolves to
    /// it.
    #[must_use]
    pub fn identifier(&self, certificate_arn: &str) -> Option<String> {
        let directory = self.directory.as_ref()?;
        // The guard is held only to take the material off the directory, which is
        // behind an `Arc`: the certificate is read after it is released.
        let material = directory.lock().material(certificate_arn)?;
        certificate_identifier(&material)
    }
}

/// The shared directory of certificate material: the ONE place the service that
/// HOLDS a certificate records its material and every service that has to read that
/// certificate reads it from. The engine keys state by TYPE, so a copy of its own in
/// this service's state would be invisible to the writer.
///
/// `None` on an engine carrying no directory.
pub fn certificate_key_material_directory<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<CertificateKeyMaterialDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<CertificateKeyMaterialDirectory>)
}

/// The identifier of the certificate `material` holds, as a `certificateHashes`
/// entry carries it: the SHA-384 of the subject certificate's `TBSCertificate`
/// followed by the SHA-384 of its parent CA's, both lowercase hexadecimal.
///
/// The parent is the first certificate of the chain the material carries, and the
/// certificate ITSELF when it carries none: "Root certificates are defined as their
/// own CA".
///
/// `None` when the material holds no certificate an X.509 reader accepts, or when
/// the certificate's own `TBSCertificate` cannot be written back out — in each case
/// there is no certificate here to identify.
#[must_use]
pub fn certificate_identifier(material: &CertificateKeyMaterial) -> Option<String> {
    let subject = certificates_in(&material.certificate_pem).into_iter().next()?;
    let parent = material
        .certificate_chain_pem
        .as_deref()
        .and_then(|chain| certificates_in(chain).into_iter().next())
        .unwrap_or_else(|| subject.clone());
    Some(format!("{}{}", tbs_digest(&subject)?, tbs_digest(&parent)?))
}

/// The certificates PEM text `material` carries, in the order it carries them, as
/// the X.509 reader decodes them — nothing here reads the text itself.
///
/// Empty for text carrying no certificate at all, and for a bundle one of whose
/// blocks is not a certificate: a reader that stopped part-way would leave which
/// certificate is the subject's parent to a guess. Text with nothing in it is
/// answered without asking the reader, which states no chain for an empty input.
fn certificates_in(material: &str) -> Vec<::x509_cert::Certificate> {
    let material = material.trim();
    if material.is_empty() {
        return Vec::new();
    }
    ::x509_cert::Certificate::load_pem_chain(material.as_bytes()).unwrap_or_default()
}

/// The SHA-384 of `certificate`'s `TBSCertificate`, lowercase hexadecimal — the
/// half of a certificate identifier one certificate contributes.
///
/// The digested bytes are the certificate's own: the first element inside its outer
/// DER sequence, which is what the published recipe's `openssl asn1parse -strparse
/// 4` writes out, stated back by the X.509 reader that decoded them.
fn tbs_digest(certificate: &::x509_cert::Certificate) -> Option<String> {
    let tbs = certificate.tbs_certificate.to_der().ok()?;
    Some(::hex::encode(::sha2::Sha384::digest(&tbs)))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use ::service_common::acm_certificate_key_material::CertificateKeyMaterial;
    use ::x509_cert::der::{Decode as _, DecodePem as _, Header, Reader as _, SliceReader};

    use super::{certificate_identifier, certificate_key_material_directory, SigningCertificates};
    use crate::state::{
        certificate_hashes_refusal, profile_key, ComAmazonawsSignerWallabyserviceState,
        SigningProfileRecord, PROFILE_STATUS_ACTIVE,
    };

    /// The region the records below belong to.
    const REGION: &str = "us-east-1";

    /// A region whose endpoint holds none of them.
    const OTHER_REGION: &str = "eu-west-1";

    /// The instant the rows below hang their offsets off.
    fn effective_instant() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// `effective_instant()` shifted by `millis`, which may be negative.
    fn at_offset_millis(millis: i64) -> ::aws_smithy_types::DateTime {
        let magnitude = Duration::from_millis(millis.unsigned_abs());
        let at = if millis < 0 {
            effective_instant() - magnitude
        } else {
            effective_instant() + magnitude
        };
        ::aws_smithy_types::DateTime::from(at)
    }

    /// A certificate authority, and a leaf it issued, as `rcgen` built them — so
    /// every certificate below is real material built by something other than the
    /// code under test.
    struct Authority {
        certificate: ::rcgen::Certificate,
        key: ::rcgen::KeyPair,
    }

    impl Authority {
        /// A root authority named `common_name`, self-signed.
        fn root(common_name: &str) -> Self {
            let key = ::rcgen::KeyPair::generate().expect("a key pair");
            let mut params =
                ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("parameters");
            params.distinguished_name = subject(common_name);
            params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
            let certificate = params.self_signed(&key).expect("a root authority");
            Self { certificate, key }
        }

        /// A leaf this authority issued, named `common_name`, as PEM.
        fn issues(&self, common_name: &str) -> String {
            let key = ::rcgen::KeyPair::generate().expect("a key pair");
            let mut params =
                ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("parameters");
            params.distinguished_name = subject(common_name);
            params.is_ca = ::rcgen::IsCa::ExplicitNoCa;
            params
                .signed_by(&key, &self.certificate, &self.key)
                .expect("a leaf certificate")
                .pem()
        }

        /// This authority's own certificate, as a chain body carries it.
        fn pem(&self) -> String {
            self.certificate.pem()
        }
    }

    /// The distinguished name `common_name` names: one CommonName.
    fn subject(common_name: &str) -> ::rcgen::DistinguishedName {
        let mut name = ::rcgen::DistinguishedName::new();
        name.push(::rcgen::DnType::CommonName, common_name);
        name
    }

    /// Material holding `certificate_pem`, with `chain_pem` as its chain.
    ///
    /// The private key is not read by anything under test here, so the rows carry a
    /// placeholder rather than a real one.
    fn material(certificate_pem: &str, chain_pem: Option<&str>) -> CertificateKeyMaterial {
        CertificateKeyMaterial {
            certificate_pem: certificate_pem.to_string(),
            certificate_chain_pem: chain_pem.map(str::to_string),
            private_key_pem: String::new(),
            domain_names: Vec::new(),
        }
    }

    /// The SHA-384 of the `TBSCertificate` of the certificate `pem` carries, as the
    /// member's published recipe computes it: `openssl asn1parse -strparse 4` writes
    /// out the first element INSIDE the certificate's outer DER sequence, and `xxd
    /// -p` renders the digest as lowercase hexadecimal.
    ///
    /// Taken by reading the DER structure here rather than by the reader the code
    /// under test uses, so an identifier that is not the digest of the bytes on the
    /// wire cannot pass.
    fn published_tbs_digest(pem: &str) -> String {
        use ::sha2::Digest as _;
        let certificate = ::x509_cert::Certificate::from_pem(pem.trim().as_bytes())
            .expect("the row's certificate parses");
        let der = {
            use ::x509_cert::der::Encode as _;
            certificate.to_der().expect("the certificate re-encodes")
        };
        let mut reader = SliceReader::new(&der).expect("the certificate's DER is readable");
        Header::decode(&mut reader).expect("the outer sequence header");
        let tbs = reader.tlv_bytes().expect("the TBSCertificate element");
        ::hex::encode(::sha2::Sha384::digest(tbs))
    }

    /// The identifier the recipe gives the certificate `pem` carries under `parent`,
    /// which is the certificate itself when it has no parent of its own.
    fn published_identifier(pem: &str, parent: Option<&str>) -> String {
        format!(
            "{}{}",
            published_tbs_digest(pem),
            published_tbs_digest(parent.unwrap_or(pem))
        )
    }

    /// RULE: a certificate's identifier is the SHA-384 of its own `TBSCertificate`
    /// followed by the SHA-384 of its parent CA's, in lowercase hexadecimal, and a
    /// certificate with no chain is its own CA.
    ///
    /// The rows span what the rule generalises over: a leaf under an authority, two
    /// leaves under the SAME authority (so the parent half is shared and the subject
    /// half is not), an authority presented on its own, a leaf presented without its
    /// chain, and material no X.509 reader accepts.
    #[test]
    fn a_certificate_identifier_is_the_subject_and_parent_tbs_digests() {
        let authority = Authority::root("signer-identity-probe-ca.example.net");
        let other_authority = Authority::root("signer-identity-probe-ca-2.example.net");
        let leaf = authority.issues("code.example.net");
        let sibling = authority.issues("other-code.example.net");
        let foreign = other_authority.issues("code.example.net");

        // (case, the material, the identifier the published recipe gives it)
        let rows: Vec<(&str, CertificateKeyMaterial, Option<String>)> = vec![
            (
                "a leaf sent with its issuing authority",
                material(&leaf, Some(&authority.pem())),
                Some(published_identifier(&leaf, Some(&authority.pem()))),
            ),
            (
                "a sibling leaf of the same authority",
                material(&sibling, Some(&authority.pem())),
                Some(published_identifier(&sibling, Some(&authority.pem()))),
            ),
            (
                "a leaf of another authority",
                material(&foreign, Some(&other_authority.pem())),
                Some(published_identifier(&foreign, Some(&other_authority.pem()))),
            ),
            (
                "the authority's own certificate, its own CA",
                material(&authority.pem(), None),
                Some(published_identifier(&authority.pem(), None)),
            ),
            (
                "a leaf sent with no chain at all",
                material(&leaf, None),
                Some(published_identifier(&leaf, None)),
            ),
            (
                "a leaf sent with a chain that holds no certificate",
                material(&leaf, Some("-----BEGIN CERTIFICATE-----\nzz\n-----END CERTIFICATE-----")),
                Some(published_identifier(&leaf, None)),
            ),
            ("material that is no certificate", material("not a certificate", None), None),
            ("material that is empty", material("", None), None),
        ];

        for (case, held, expected) in rows {
            let identifier = certificate_identifier(&held);
            assert_eq!(
                identifier, expected,
                "case {case:?}: expected {expected:?}, got {identifier:?}"
            );
            if let Some(identifier) = identifier {
                assert_eq!(
                    identifier.len(),
                    192,
                    "case {case:?}: expected two hex SHA-384 digests end to end, got {identifier}"
                );
                assert!(
                    identifier.chars().all(|digit| digit.is_ascii_hexdigit()
                        && !digit.is_ascii_uppercase()),
                    "case {case:?}: expected lowercase hexadecimal, got {identifier}"
                );
                // An identifier this service computes is a value the route's own
                // rule for an entry admits, so a holder of the certificate can ask
                // about it.
                let refusal = certificate_hashes_refusal(::std::slice::from_ref(&identifier));
                assert!(
                    refusal.is_none(),
                    "case {case:?}: the route must admit {identifier}, got {refusal:?}"
                );
            }
        }

        // Two leaves of one authority share the parent half and differ in the
        // subject half: the identifier states both certificates, not one.
        let first = published_identifier(&leaf, Some(&authority.pem()));
        let second = published_identifier(&sibling, Some(&authority.pem()));
        assert_eq!(
            (first[..96] == second[..96], first[96..] == second[96..]),
            (false, true),
            "case \"two leaves of one authority\": expected a shared parent half and \
             differing subject halves, got {first} and {second}"
        );
    }

    /// A signing profile of `profile_name` in `region` on `platform_id`, signing with
    /// the certificate `certificate_arn` names when it names one.
    fn profile_record(
        region: &str,
        profile_name: &str,
        platform_id: &str,
        certificate_arn: Option<&str>,
    ) -> SigningProfileRecord {
        let arn = crate::state::profile_arn(profile_name, region);
        let profile_version = "0000000001".to_string();
        SigningProfileRecord {
            profile_name: profile_name.to_string(),
            profile_version_arn: format!("{arn}/{profile_version}"),
            profile_version,
            arn,
            profile_token: format!("token-{profile_name}"),
            platform_id: platform_id.to_string(),
            platform_display_name: None,
            signing_material: certificate_arn.map(|certificate_arn| {
                crate::ops::types::SigningMaterial {
                    certificate_arn: certificate_arn.to_string(),
                }
            }),
            signature_validity_period: None,
            overrides: None,
            signing_parameters: ::std::collections::BTreeMap::new(),
            status: PROFILE_STATUS_ACTIVE.to_string(),
            status_reason: None,
            revocation_record: None,
            tags: ::std::collections::BTreeMap::new(),
            created_at: effective_instant(),
            payload_signing_key: None,
        }
    }

    /// RULE: of the certificate hashes a read supplies, the answer reports each one
    /// identifying a certificate this store's records revoke — the signing material
    /// of a profile version whose revocation leaves a signature made at the read's
    /// instant untrusted — reported as the request spelled it.
    ///
    /// The rows span what the rule generalises over: whose certificate the hash
    /// names, where the signature's instant falls relative to the revocation, how
    /// the hash is spelled, how many hashes one read carries, and which region's
    /// endpoint is answering.
    #[test]
    fn a_certificate_hash_is_reported_when_the_records_revoke_that_certificate() {
        let authority = Authority::root("signer-revocation-probe-ca.example.net");
        let revoked_leaf = authority.issues("revoked-code.example.net");
        let live_leaf = authority.issues("live-code.example.net");
        let unheld_leaf = authority.issues("unheld-code.example.net");

        let revoked_arn = format!("arn:aws:acm:{REGION}:000000000000:certificate/revoked");
        let live_arn = format!("arn:aws:acm:{REGION}:000000000000:certificate/live");
        let unheld_arn = format!("arn:aws:acm:{REGION}:000000000000:certificate/unheld");

        // The certificate material the ACCOUNT holds, in the one directory the
        // service that holds a certificate records it in. The third certificate is
        // deliberately left out of it: a profile may name a certificate the account
        // holds no material for.
        let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
        let directory =
            certificate_key_material_directory(&*engine).expect("the shared directory");
        {
            let mut directory = directory.lock();
            directory.record(&revoked_arn, material(&revoked_leaf, Some(&authority.pem())));
            directory.record(&live_arn, material(&live_leaf, Some(&authority.pem())));
        }
        let certificates = SigningCertificates::of_engine(&*engine);

        // Three profiles: one revoked that signs with the revoked certificate, one
        // active that signs with another, and one revoked that names a certificate
        // the account holds no material for.
        let mut store = ComAmazonawsSignerWallabyserviceState::default();
        for (profile_name, certificate_arn, revoke) in [
            ("Revoked_Profile", Some(revoked_arn.as_str()), true),
            ("Live_Profile", Some(live_arn.as_str()), false),
            ("Unheld_Profile", Some(unheld_arn.as_str()), true),
        ] {
            let mut record =
                profile_record(REGION, profile_name, "AWSLambda-SHA384-ECDSA", certificate_arn);
            if revoke {
                record.revoke(
                    "the certificate is no longer trusted",
                    ::aws_smithy_types::DateTime::from(effective_instant()),
                    None,
                    effective_instant(),
                );
            }
            store.insert_profile(REGION, record);
        }
        // The revoked profile of ANOTHER region, which this region's endpoint holds
        // nothing of.
        let mut elsewhere = profile_record(
            OTHER_REGION,
            "Revoked_Profile",
            "AWSLambda-SHA384-ECDSA",
            Some(&revoked_arn),
        );
        elsewhere.revoke(
            "the certificate is no longer trusted",
            ::aws_smithy_types::DateTime::from(effective_instant()),
            None,
            effective_instant(),
        );
        store.insert_profile(OTHER_REGION, elsewhere);

        let revoked_hash = published_identifier(&revoked_leaf, Some(&authority.pem()));
        let live_hash = published_identifier(&live_leaf, Some(&authority.pem()));
        let unheld_hash = published_identifier(&unheld_leaf, Some(&authority.pem()));

        // (case, the region answering, the signature's instant, the hashes supplied,
        //  what the answer must report)
        type Row<'a> = (
            &'a str,
            &'a str,
            ::aws_smithy_types::DateTime,
            Vec<String>,
            Vec<String>,
        );
        let rows: Vec<Row<'_>> = vec![
            (
                "the revoked certificate, at the instant the revocation became effective",
                REGION,
                at_offset_millis(0),
                vec![revoked_hash.clone()],
                vec![revoked_hash.clone()],
            ),
            (
                "the revoked certificate, a day after",
                REGION,
                at_offset_millis(86_400_000),
                vec![revoked_hash.clone()],
                vec![revoked_hash.clone()],
            ),
            (
                "the revoked certificate, one millisecond before",
                REGION,
                at_offset_millis(-1),
                vec![revoked_hash.clone()],
                Vec::new(),
            ),
            (
                "the certificate of a profile nothing revoked",
                REGION,
                at_offset_millis(0),
                vec![live_hash.clone()],
                Vec::new(),
            ),
            (
                "a revoked profile's certificate the account holds no material for",
                REGION,
                at_offset_millis(0),
                vec![unheld_hash.clone()],
                Vec::new(),
            ),
            (
                "the revoked certificate spelled in upper case",
                REGION,
                at_offset_millis(0),
                vec![revoked_hash.to_uppercase()],
                vec![revoked_hash.to_uppercase()],
            ),
            (
                "three hashes, one of them revoked",
                REGION,
                at_offset_millis(0),
                vec![live_hash.clone(), revoked_hash.clone(), unheld_hash.clone()],
                vec![revoked_hash.clone()],
            ),
            (
                "the revoked certificate asked about twice",
                REGION,
                at_offset_millis(0),
                vec![revoked_hash.clone(), revoked_hash.clone()],
                vec![revoked_hash.clone()],
            ),
            (
                "the revoked certificate asked about in both spellings",
                REGION,
                at_offset_millis(0),
                vec![revoked_hash.clone(), revoked_hash.to_uppercase()],
                vec![revoked_hash.clone()],
            ),
            (
                "the revoked certificate asked about in both spellings, upper case first",
                REGION,
                at_offset_millis(0),
                vec![revoked_hash.to_uppercase(), revoked_hash.clone()],
                vec![revoked_hash.to_uppercase()],
            ),
            (
                "the revoked certificate, at the endpoint of another region",
                "ap-south-1",
                at_offset_millis(0),
                vec![revoked_hash.clone()],
                Vec::new(),
            ),
        ];

        for (case, region, signature_timestamp, hashes, expected) in rows {
            // The two resource members name nothing either region holds, so the
            // answer is the certificate half alone.
            let reported = store.revoked_entities(
                region,
                &signature_timestamp,
                &crate::state::profile_arn("Nothing_Named", region),
                &format!("arn:aws:signer:{region}:000000000000:/signing-jobs/none"),
                &hashes,
                &certificates,
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }

        // The profile of the other region IS reported at its own endpoint: the rows
        // above are scoped out by the region, not by the records being missing.
        let elsewhere_reported = store.revoked_entities(
            OTHER_REGION,
            &at_offset_millis(0),
            &crate::state::profile_arn("Nothing_Named", OTHER_REGION),
            &format!("arn:aws:signer:{OTHER_REGION}:000000000000:/signing-jobs/none"),
            ::std::slice::from_ref(&revoked_hash),
            &certificates,
        );
        assert_eq!(
            elsewhere_reported,
            vec![revoked_hash.clone()],
            "case \"the revoked certificate at its own region's endpoint\": expected the \
             hash reported, got {elsewhere_reported:?}"
        );

        // A store that holds the revocation but an engine that holds no certificate
        // material resolves no hash: the certificate is one nothing is known about.
        let nothing_held = SigningCertificates { directory: None };
        let unresolved = store.revoked_entities(
            REGION,
            &at_offset_millis(0),
            &crate::state::profile_arn("Nothing_Named", REGION),
            &format!("arn:aws:signer:{REGION}:000000000000:/signing-jobs/none"),
            ::std::slice::from_ref(&revoked_hash),
            &nothing_held,
        );
        assert!(
            unresolved.is_empty(),
            "case \"no certificate material reachable\": expected nothing resolved, got \
             {unresolved:?}"
        );

        // Nothing above wrote to the store: the profile keys it holds are the four
        // seeded ones.
        assert_eq!(
            store.profiles.len(),
            4,
            "case \"a read changes nothing\": expected the seeded profiles only, got {}",
            store.profiles.len()
        );
        assert!(
            store.profiles.contains_key(&profile_key(REGION, "Revoked_Profile")),
            "case \"a read changes nothing\": expected the revoked profile still held"
        );
    }
}
