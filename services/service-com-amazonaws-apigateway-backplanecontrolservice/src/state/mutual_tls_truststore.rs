// SPDX-License-Identifier: CC0-1.0

//! The mutual-TLS TRUSTSTORE of a custom domain name: WHERE the object is, and what API
//! Gateway reports about the certificate authorities in it.
//!
//! `mutualTlsAuthentication.truststoreUri` is "an Amazon S3 URL that specifies the truststore
//! for mutual TLS authentication, for example `s3://bucket-name/key-name`", optionally at
//! "the version of the S3 object that contains your truststore"
//! (`truststoreVersion`) — so one address is read out of a record here
//! ([`truststore_location`]) and both the front door that ENFORCES the truststore
//! (`crate::service::custom_domain_socket`) and the control plane that REPORTS on it read
//! that one reading.
//!
//! `truststoreWarnings` is "a list of warnings that API Gateway returns while processing your
//! truststore. Invalid certificates produce warnings. Mutual TLS is still enabled, but some
//! clients might not be able to access your API": the member is the service's own report on
//! the bundle a caller staged, so it is PROCESSED when a create or an update configures the
//! truststore — the object is read through the emulator's own Amazon S3, every certificate in
//! it is checked against the clock, and one warning per certificate that is not valid is what
//! the record carries from then on ([`truststore_warnings`]). A bundle whose every authority
//! is valid produces no warning at all, which is a record reporting no `truststoreWarnings`
//! member rather than an empty list.
//!
//! Processing a truststore is a READ of the object store: it changes nothing a later caller
//! of Amazon S3 sees, and the object's own bytes are never logged.

use ::std::time::SystemTime;

use ::smithy_server_runtime::EmbeddedEmulator;
use ::x509_cert::der::Decode as _;

use super::DomainNameEntry;

/// The most truststore bytes this service reads into the process for one truststore.
///
/// CHOSEN by this emulator rather than read off a published quota: a CA bundle is on the
/// order of a kilobyte per certificate, and the read is RANGED to this, so a larger object is
/// read as a truststore nothing could be read from rather than buffered whole.
pub const MAX_TRUSTSTORE_BYTES: usize = 1_048_576;

/// What separates the certificate a truststore warning is about from the reason it is
/// warned about: the warning reads `<subject distinguished name>-><reason>`.
const WARNING_SEPARATOR: &str = "->";

/// The reason reported for a certificate whose validity period has already passed.
pub const CERTIFICATE_HAS_EXPIRED: &str = "Certificate has expired";

/// The reason reported for a certificate whose validity period has not begun yet — the
/// other way an authority's validity period can exclude the clock, named by the standard
/// phrase for that path-validation failure.
pub const CERTIFICATE_IS_NOT_YET_VALID: &str = "Certificate is not yet valid";

/// The address of a mutual-TLS truststore object, as `mutualTlsAuthentication` names it.
#[derive(Debug, Clone)]
pub struct TruststoreLocation {
    /// The bucket of the `s3://bucket/key` URL.
    pub bucket: String,
    /// The object key under it.
    pub key: String,
    /// `truststoreVersion`, for a record that names one.
    pub version: Option<String>,
}

/// Where the mutual-TLS truststore of `record` is, or `None` for a record that enforces no
/// mutual TLS.
pub fn truststore_location(record: &DomainNameEntry) -> Option<TruststoreLocation> {
    let authentication = record.mutual_tls_authentication.as_ref()?;
    configured_location(
        authentication.truststore_uri.as_deref(),
        authentication.truststore_version.as_deref(),
    )
}

/// Where the truststore `truststore_uri` names is, at `truststore_version`, or `None` when
/// the pair names no object.
///
/// `truststoreUri` is "an Amazon S3 URL that specifies the truststore for mutual TLS
/// authentication, for example `s3://bucket-name/key-name`", so the bucket is the host of
/// that URL and the key is the path under it; anything that is not such a URL addresses no
/// object and enforces nothing. Taken as the two values rather than as a structure, because
/// the configuration a request CARRIES and the one a record REPORTS are two modelled shapes
/// (`MutualTlsAuthenticationInput` and `MutualTlsAuthentication`) naming one truststore.
pub fn configured_location(
    truststore_uri: Option<&str>,
    truststore_version: Option<&str>,
) -> Option<TruststoreLocation> {
    let uri = truststore_uri?.trim();
    let (bucket, key) = uri.strip_prefix("s3://")?.split_once('/')?;
    if bucket.is_empty() || key.is_empty() {
        return None;
    }
    Some(TruststoreLocation {
        bucket: bucket.to_string(),
        key: key.to_string(),
        version: truststore_version
            .map(|version| version.trim().to_string())
            .filter(|version| !version.is_empty()),
    })
}

/// PROCESS the truststore `truststore_uri` names, answering the `truststoreWarnings` the
/// record carries from now on: one warning per certificate in the bundle that is not valid,
/// and `None` when there is nothing to warn about — a configuration naming no truststore
/// object, a bundle whose every certificate is valid, and an object nothing could be read
/// from at all (one the store holds nothing for at that address or under that version, one no
/// read is permitted of, and one larger than [`MAX_TRUSTSTORE_BYTES`]), about whose
/// certificates nothing is known.
///
/// Read at the version the record names (`truststoreVersion`) and at the object's current
/// version when it names none, through the emulator's own Amazon S3 — the very object the
/// front door enforces the truststore from.
pub async fn truststore_warnings(
    callback: &EmbeddedEmulator,
    region: &str,
    truststore_uri: Option<&str>,
    truststore_version: Option<&str>,
) -> Option<Vec<String>> {
    let location = configured_location(truststore_uri, truststore_version)?;
    let read = ::service_common::s3_object_read::read_object(
        callback,
        region,
        &location.bucket,
        &location.key,
        location.version.as_deref(),
        MAX_TRUSTSTORE_BYTES,
    )
    .await;
    let bundle = match read {
        ::service_common::s3_object_read::ObjectRead::Served(bundle) => bundle,
        _unreadable => {
            ::tracing::debug!(
                versioned = location.version.is_some(),
                "a custom domain name's mutual-TLS truststore could not be read, so nothing \
                 is known about the certificates in it"
            );
            return None;
        }
    };
    let warnings = warnings_in(&bundle, SystemTime::now());
    (!warnings.is_empty()).then_some(warnings)
}

/// One warning per certificate of the truststore `bundle` that is not valid as of `now`, in
/// the order the bundle holds them.
///
/// The PEM framing is read by `rustls-pemfile`, the reader this tree reads a certificate
/// bundle's blocks with, and each block by the X.509 reader this tree parses a certificate
/// with: a block that is not a certificate, and a certificate block that does not parse as
/// one, is no certificate authority of the bundle and nothing is reported about it.
pub fn warnings_in(bundle: &[u8], now: SystemTime) -> Vec<String> {
    let mut reader = ::std::io::BufReader::new(bundle);
    ::rustls_pemfile::certs(&mut reader)
        .filter_map(Result::ok)
        .filter_map(|der| warning_for(der.as_ref(), now))
        .collect()
}

/// What API Gateway reports about the certificate `der` of a truststore, or `None` for one it
/// accepts.
///
/// A certificate is a trust anchor only while the clock is inside its validity period, so one
/// the clock has left ([`CERTIFICATE_HAS_EXPIRED`]) or has not reached yet
/// ([`CERTIFICATE_IS_NOT_YET_VALID`]) is an invalid certificate of the bundle. The warning
/// NAMES it by its own subject distinguished name, read out of the certificate, so a bundle
/// holding several says which of them a client should look at.
fn warning_for(der: &[u8], now: SystemTime) -> Option<String> {
    let certificate = ::x509_cert::Certificate::from_der(der).ok()?;
    let validity = &certificate.tbs_certificate.validity;
    let reason = if now > validity.not_after.to_system_time() {
        CERTIFICATE_HAS_EXPIRED
    } else if now < validity.not_before.to_system_time() {
        CERTIFICATE_IS_NOT_YET_VALID
    } else {
        return None;
    };
    let subject = certificate.tbs_certificate.subject.to_string();
    Some(format!("{subject}{WARNING_SEPARATOR}{reason}"))
}

#[cfg(test)]
mod tests;
