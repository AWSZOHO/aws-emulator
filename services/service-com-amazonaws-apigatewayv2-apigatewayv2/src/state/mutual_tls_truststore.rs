// SPDX-License-Identifier: CC0-1.0

//! The mutual-TLS TRUSTSTORE of a custom domain name: the bundle the caller staged in
//! Amazon S3, and the report this service owes on the certificates in it that it will not
//! trust.
//!
//! `MutualTlsAuthentication$TruststoreUri` is "an Amazon S3 URL that specifies the truststore
//! for mutual TLS authentication", and `$TruststoreWarnings` is "a list of warnings that API
//! Gateway returns while processing your truststore. Invalid certificates produce warnings.
//! Mutual TLS is still enabled, but some clients might not be able to access your API". So
//! the warnings are a property of the BUNDLE'S BYTES, not of the request: a call that
//! configures a truststore can only answer them by READING the object the URI names and
//! weighing every certificate in it — which is why the report is resolved here, by the write
//! that configures the truststore, and then held on the record so every reader of the domain
//! name echoes the same report.
//!
//! The object itself is fetched over the one shared read of an Amazon S3 object
//! ([`::service_common::s3_object_read`]), so the bundle processed is the object a caller
//! staged with `PutObject` in this emulator's own object store, and nothing leaves this
//! process. The PEM framing and the certificate inside a block are each read by the crate
//! that owns the format — `rustls-pemfile` for the blocks, `x509-cert` for the DER in one —
//! so what is weighed is certificates a parser produced rather than occurrences of a marker
//! in the text.
//!
//! What produces a warning is a certificate API Gateway cannot use as a trust anchor, and a
//! warning is that certificate's own identity — its subject — followed by the condition that
//! makes it unusable:
//!
//! * a `CERTIFICATE` block whose contents are no X.509 certificate at all, which can anchor
//!   nothing;
//! * a certificate whose validity window does not cover the instant the truststore is
//!   processed — expired, or not yet in force — since a client chain it signs cannot be
//!   verified.
//!
//! Everything else in the bundle is trusted, and the domain name still comes up either way:
//! these are WARNINGS, not refusals, and a truststore that produced none reports no warnings
//! member at all. An object nothing could be fetched from produces no certificate-level
//! warning — no certificate was processed to report on — and is logged instead.
//!
//! Of the three conditions, [`CERTIFICATE_HAS_EXPIRED`] is API Gateway's own wording for a
//! closed validity window; [`CERTIFICATE_NOT_YET_VALID`] and [`UNREADABLE_CERTIFICATE`] are
//! this emulator's wording in the same form, for the other two conditions it weighs.

use std::time::SystemTime;

use crate::ops::types as wire;

/// The most truststore bytes this emulator reads into the process.
///
/// CHOSEN by this emulator rather than read off a published quota: it bounds what one
/// control-plane call buffers, and it is far above any plausible truststore (a PEM
/// certificate is on the order of a kilobyte). The read is RANGED to it, so a larger object
/// is left unread rather than buffered whole.
pub const MAX_TRUSTSTORE_BYTES: usize = 1_048_576;

/// A custom domain name's mutual-TLS configuration as this service HOLDS it: the truststore
/// the caller named, and the warnings reading that truststore produced.
///
/// The two travel together because the wire shape reports them together
/// (`MutualTlsAuthentication` carries `TruststoreUri`, `TruststoreVersion` and
/// `TruststoreWarnings`), and because the report belongs to the truststore it was read from:
/// a later write that names another truststore replaces both.
#[derive(Debug, Clone)]
pub struct MutualTlsTruststore {
    /// The configuration the caller sent, held as the modelled INPUT shape.
    pub configuration: wire::MutualTlsAuthenticationInput,
    /// One warning per certificate of the truststore this service will not trust, in the
    /// order the bundle frames them. Empty for a truststore whose every certificate is
    /// usable, and for one nothing could be read from.
    pub warnings: Vec<String>,
}

impl MutualTlsTruststore {
    /// Project the held truststore onto the modelled `MutualTlsAuthentication` shape.
    ///
    /// A truststore that produced NO warning carries no `TruststoreWarnings` member at all:
    /// the member's presence is what tells an operator that part of the truststore was not
    /// taken, so a truststore the service accepted whole answers the question by not
    /// answering it — exactly as API Gateway reports such a domain name.
    pub fn to_wire(&self) -> wire::MutualTlsAuthentication {
        wire::MutualTlsAuthentication {
            truststore_uri: self.configuration.truststore_uri.clone(),
            truststore_version: self.configuration.truststore_version.clone(),
            truststore_warnings: (!self.warnings.is_empty()).then(|| self.warnings.clone()),
        }
    }
}

/// Process the truststore `configuration` names and hold it with the warnings that produced.
///
/// `now` is the instant the truststore is processed at, which the validity window of each
/// certificate is weighed against. The read is made over this emulator's own Amazon S3 in
/// `region` — the Region the call was signed for, since the member carries none.
pub async fn resolve_truststore(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: wire::MutualTlsAuthenticationInput,
    now: SystemTime,
) -> MutualTlsTruststore {
    let warnings = match bundle_bytes(ctx, region, &configuration).await {
        Some(bundle) => truststore_warnings(&bundle, now),
        ::std::option::Option::None => Vec::new(),
    };
    MutualTlsTruststore {
        configuration,
        warnings,
    }
}

/// The bytes of the truststore object `configuration` names, or `None` when there are none to
/// weigh: the member names no object, or the object store did not serve one.
///
/// A truststore that could not be read is logged at `warn` rather than reported as a
/// certificate warning: nothing was processed, so there is no certificate to name, and a
/// deployment where a staged truststore cannot be fetched is worth seeing.
async fn bundle_bytes(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: &wire::MutualTlsAuthenticationInput,
) -> Option<Vec<u8>> {
    let uri = configuration.truststore_uri.as_deref()?.trim();
    let (bucket, key) = ::service_common::s3_uri::object_address(uri)?;
    let read = ::service_common::s3_object_read::read_object(
        ctx.callback(),
        region,
        &bucket,
        &key,
        configuration.truststore_version.as_deref(),
        MAX_TRUSTSTORE_BYTES,
    )
    .await;
    match read {
        ::service_common::s3_object_read::ObjectRead::Served(bundle) => Some(bundle),
        unserved => {
            ::tracing::warn!(
                truststore = %uri,
                outcome = ?unserved,
                "a custom domain name's mutual-TLS truststore could not be read, so no \
                 certificate of it was weighed"
            );
            ::std::option::Option::None
        }
    }
}

/// One warning per certificate of the PEM bundle `body` this service will not trust, in the
/// order the bundle frames them, weighed as of `now`.
///
/// The blocks are unwrapped by `rustls-pemfile` and the DER in one is decoded by `x509-cert`,
/// so a block that only LOOKS like a certificate is reported as one no certificate could be
/// read from, and the validity window weighed is the certificate's OWN. Bytes that frame no
/// certificate block at all hold nothing to warn about.
pub fn truststore_warnings(body: &[u8], now: SystemTime) -> Vec<String> {
    let mut reader = ::std::io::BufReader::new(body);
    let mut warnings = Vec::new();
    for (index, block) in ::rustls_pemfile::certs(&mut reader).enumerate() {
        let read = block.ok().and_then(|der| {
            <::x509_cert::Certificate as ::x509_cert::der::Decode>::from_der(&der).ok()
        });
        let Some(certificate) = read else {
            warnings.push(warning(&positioned(index), UNREADABLE_CERTIFICATE));
            continue;
        };
        let validity = &certificate.tbs_certificate.validity;
        let subject = certificate.tbs_certificate.subject.to_string();
        let named = if subject.trim().is_empty() {
            positioned(index)
        } else {
            subject
        };
        if now < validity.not_before.to_system_time() {
            warnings.push(warning(&named, CERTIFICATE_NOT_YET_VALID));
        } else if now > validity.not_after.to_system_time() {
            warnings.push(warning(&named, CERTIFICATE_HAS_EXPIRED));
        }
    }
    warnings
}

/// What a warning says about a certificate whose validity window has CLOSED.
///
/// Fixed text: a warning is the offending certificate's identity, then this condition, and
/// nothing of the request or of this run is interpolated into it.
const CERTIFICATE_HAS_EXPIRED: &str = "Certificate has expired";

/// What a warning says about a certificate whose validity window has not OPENED yet — the
/// other side of the same window, worded the same way.
const CERTIFICATE_NOT_YET_VALID: &str = "Certificate is not yet valid";

/// What a warning says about a `CERTIFICATE` block no certificate could be read from at all.
const UNREADABLE_CERTIFICATE: &str = "Unable to parse certificate";

/// One warning: the certificate it is about, then the condition that makes it unusable.
///
/// The two are joined by [`WARNING_SEPARATOR`], which is how API Gateway words a truststore
/// warning — `<certificate>-><condition>`.
fn warning(named: &str, condition: &str) -> String {
    format!("{named}{WARNING_SEPARATOR}{condition}")
}

/// What separates the certificate a warning is about from the condition it reports.
const WARNING_SEPARATOR: &str = "->";

/// How a warning names a certificate it could read no subject off: by its POSITION in the
/// bundle, which is all that identifies it.
fn positioned(index: usize) -> String {
    format!("Certificate at index {index}")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// The instant every case below processes its truststore at: a fixed point in time, so
    /// the window each generated certificate carries is weighed against a known moment
    /// rather than against the host's clock.
    const PROCESSED_AT: Duration = Duration::from_secs(1_800_000_000);

    /// One self-signed certificate authority for `common_name`, valid from the first day of
    /// `from_year` until the first day of `to_year`, PEM encoded as a caller stages it.
    /// GENERATED by something other than the code under test, so what the warnings report is
    /// read off real certificate material.
    fn authority(common_name: &str, from_year: i32, to_year: i32) -> String {
        let key = ::rcgen::KeyPair::generate().expect("a key pair");
        let mut params = ::rcgen::CertificateParams::new(vec![common_name.to_string()])
            .expect("certificate parameters");
        params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
        params.distinguished_name = {
            let mut name = ::rcgen::DistinguishedName::new();
            name.push(::rcgen::DnType::CommonName, common_name);
            name
        };
        params.not_before = ::rcgen::date_time_ymd(from_year, 1, 1);
        params.not_after = ::rcgen::date_time_ymd(to_year, 1, 1);
        params
            .self_signed(&key)
            .expect("a self-signed certificate")
            .pem()
    }

    /// RULE: processing a truststore produces one warning per certificate the service will
    /// not trust — a block no certificate can be read from, and a certificate whose validity
    /// window does not cover the moment it is processed — and none for the rest, whatever
    /// else the bundle holds.
    #[test]
    fn every_unusable_certificate_of_a_bundle_is_named_and_no_other() {
        // `PROCESSED_AT` falls in 2027, so these windows are one around it, one closed
        // before it and one that opens after it.
        let now = SystemTime::UNIX_EPOCH + PROCESSED_AT;
        let valid = || authority("valid-ca.example.com", 2020, 2100);
        let expired = || authority("expired-ca.example.com", 2020, 2021);
        let future = || authority("future-ca.example.com", 2090, 2100);
        let unreadable =
            "-----BEGIN CERTIFICATE-----\nMTIzNDU2Nzg5MA==\n-----END CERTIFICATE-----\n";

        // (case, the bundle's bytes, the subjects or indexes the warnings must name)
        let rows: Vec<(&str, String, Vec<&str>)> = vec![
            ("bytes that frame no certificate", "not a truststore".to_string(), vec![]),
            ("one usable certificate authority", valid(), vec![]),
            (
                "two usable certificate authorities",
                format!("{}{}", valid(), valid()),
                vec![],
            ),
            (
                "one expired certificate authority",
                expired(),
                vec!["expired-ca.example.com"],
            ),
            (
                "a usable authority beside an expired one",
                format!("{}{}", valid(), expired()),
                vec!["expired-ca.example.com"],
            ),
            (
                "an expired authority ahead of a usable one",
                format!("{}{}", expired(), valid()),
                vec!["expired-ca.example.com"],
            ),
            (
                "an authority whose window has not opened yet",
                future(),
                vec!["future-ca.example.com"],
            ),
            (
                "an expired and a not-yet-valid authority beside a usable one",
                format!("{}{}{}", expired(), valid(), future()),
                vec!["expired-ca.example.com", "future-ca.example.com"],
            ),
            (
                "a block no certificate can be read from",
                unreadable.to_string(),
                vec!["index 0"],
            ),
            (
                "a usable authority beside such a block",
                format!("{}{unreadable}", valid()),
                vec!["index 1"],
            ),
            (
                "a certificate beside prose",
                format!("Issued by the example CA\n{}", expired()),
                vec!["expired-ca.example.com"],
            ),
        ];

        for (case, bundle, expected) in rows {
            let warnings = truststore_warnings(bundle.as_bytes(), now);
            assert_eq!(
                warnings.len(),
                expected.len(),
                "case {case:?}: expected {} warning(s), got {warnings:?}",
                expected.len()
            );
            for (named, warning) in expected.iter().zip(&warnings) {
                assert!(
                    warning.contains(named),
                    "case {case:?}: expected a warning naming {named:?}, got {warning:?}"
                );
            }
        }
    }

    /// RULE: a warning is the offending certificate's own identity, then the condition that
    /// makes it unusable, joined by the separator API Gateway words a truststore warning
    /// with — `<subject DN>->Certificate has expired` for a certificate whose window has
    /// closed, and the same form for the other conditions.
    #[test]
    fn a_warning_is_the_certificates_identity_and_its_condition() {
        let now = SystemTime::UNIX_EPOCH + PROCESSED_AT;
        // (case, the bundle, the whole warning it owes)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "an expired authority",
                authority("closed.example.com", 2020, 2021),
                format!("CN=closed.example.com{WARNING_SEPARATOR}{CERTIFICATE_HAS_EXPIRED}"),
            ),
            (
                "an authority not yet in force",
                authority("unopened.example.com", 2090, 2100),
                format!(
                    "CN=unopened.example.com{WARNING_SEPARATOR}{CERTIFICATE_NOT_YET_VALID}"
                ),
            ),
            (
                "a block no certificate can be read from",
                "-----BEGIN CERTIFICATE-----\nMTIzNDU2Nzg5MA==\n-----END CERTIFICATE-----\n"
                    .to_string(),
                format!(
                    "{}{WARNING_SEPARATOR}{UNREADABLE_CERTIFICATE}",
                    positioned(0)
                ),
            ),
        ];
        for (case, bundle, owed) in rows {
            let warnings = truststore_warnings(bundle.as_bytes(), now);
            assert_eq!(
                warnings,
                vec![owed.clone()],
                "case {case:?}: expected the one warning {owed:?}, got {warnings:?}"
            );
        }
    }

    /// One row of the table below: the case, the truststore uri and version the
    /// configuration carries, and the warnings held beside it.
    type ReportRow = (&'static str, Option<&'static str>, Option<&'static str>, Vec<&'static str>);

    /// RULE: the warnings a truststore produced are what the modelled shape reports, and a
    /// truststore that produced none reports no warnings member at all.
    #[test]
    fn the_wire_shape_reports_the_configuration_and_its_warnings() {
        let rows: Vec<ReportRow> = vec![
            ("a truststore with no warning", Some("s3://bundles/clients.pem"), None, vec![]),
            (
                "a versioned truststore with one warning",
                Some("s3://bundles/clients.pem"),
                Some("v7"),
                vec!["CN=ca.example.com->Certificate has expired"],
            ),
            ("a configuration naming no truststore", None, None, vec![]),
        ];
        for (case, uri, version, warnings) in rows {
            let held = MutualTlsTruststore {
                configuration: wire::MutualTlsAuthenticationInput {
                    truststore_uri: uri.map(str::to_string),
                    truststore_version: version.map(str::to_string),
                },
                warnings: warnings.iter().map(|held| (*held).to_string()).collect(),
            };
            let reported = held.to_wire();
            assert_eq!(
                reported.truststore_uri.as_deref(),
                uri,
                "case {case:?}: expected the truststore uri {uri:?}, got {reported:?}"
            );
            assert_eq!(
                reported.truststore_version.as_deref(),
                version,
                "case {case:?}: expected the version {version:?}, got {reported:?}"
            );
            let expected: Option<Vec<String>> = (!warnings.is_empty())
                .then(|| warnings.iter().map(|held| (*held).to_string()).collect());
            assert_eq!(
                reported.truststore_warnings, expected,
                "case {case:?}: expected the warnings {expected:?}, got {reported:?}"
            );
        }
    }
}
