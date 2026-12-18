// SPDX-License-Identifier: CC0-1.0

//! The CLIENT CERTIFICATE one call arrived under, and what the invocation reports about it.
//!
//! A custom domain name configured with `MutualTlsAuthentication` ASKS the client for a
//! certificate and admits only one its truststore trusts
//! (`DomainName$MutualTlsAuthentication`: "if specified, API Gateway performs two-way
//! authentication between the client and the server. Clients must present a trusted
//! certificate to access your API"), so a call served through such a record arrived under a
//! certificate the front door observed. What was observed is reported to the integration —
//! the `clientCert` object of an HTTP api's request context, carrying the presented
//! certificate's `clientCertPem`, `subjectDN`, `issuerDN`, `serialNumber` and
//! `validity.notBefore`/`validity.notAfter`. A call that presented none — every call on an
//! api's own endpoint, and every call on a record enforcing no mutual TLS — reports no such
//! object at all, so a handler reading it finds nothing there rather than an empty value.
//!
//! # Where the values come from
//!
//! They are facts of the CONNECTION, not of the request: the handshake runs on the record's
//! own socket ([`crate::service::domain_name_socket`]), which is the only place in this
//! process that sees a client's certificate. That socket HOLDS the leaf it was presented for
//! as long as the connection lasts ([`presenting`]) and states only the TOKEN it is held
//! under on the hop it makes to this plane ([`PRESENTED_CLIENT_CERTIFICATE_HEADER`]),
//! dropping whatever the client itself wrote under that name. The token is DRAWN rather than
//! derived, so a request that did not arrive on that front door can state nothing this plane
//! resolves, and this plane takes the header off the request before anything of the api is
//! served ([`states_the_presented_certificate`]) — so no event, log record, mapping or
//! backend ever sees a header of this emulator's own.
//!
//! Every member is DERIVED from that leaf's own bytes: the distinguished names as the one
//! X.509 reader of this crate renders them (the rendering a truststore warning already names
//! a certificate authority by — [`crate::state::mutual_tls_truststore`]), the serial as the
//! decimal integer the certificate encodes, the validity bounds in the form a certificate's
//! own printer writes them, and the PEM as the container a certificate is encapsulated in.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use aws_smithy_runtime_api::http::Request as RtRequest;
use serde_json::{json, Value};

/// The X.509 reader's decoder, which is what reads the DER a connection presented as a
/// certificate.
use ::x509_cert::der::Decode as _;

/// The header the TOKEN of the certificate a client presented travels in, from the socket
/// that ran the handshake to this plane.
///
/// What travels is a token, never the certificate: the front door that ran the handshake
/// HOLDS the leaf for as long as the connection lasts ([`presenting`]) and states only the
/// token the leaf is held under, so a request that did NOT arrive on that front door can
/// state nothing this plane resolves — a token is drawn, not derived, and a client cannot
/// write one that names a certificate.
pub(crate) const PRESENTED_CLIENT_CERTIFICATE_HEADER: &str =
    "x-emulator-apigatewayv2-mtls-client-certificate";

/// Whether `name` is that header, compared case-insensitively as a header name is (RFC 9110
/// §5.1).
///
/// Read by both ends of the hop: the socket that states the token drops a client's own copy
/// of the name, and this plane leaves the header out of the request the backend, the event
/// and the access-log record are built from.
#[must_use]
pub(crate) fn states_the_presented_certificate(name: &str) -> bool {
    name.eq_ignore_ascii_case(PRESENTED_CLIENT_CERTIFICATE_HEADER)
}

/// The certificates the mutual-TLS front doors of this process are holding for the
/// connections they have OPEN, each under the token its forwarded requests state.
///
/// ONE register for the whole service: a caller chooses how many custom domain names exist,
/// and an entry per domain name would make the register's size a caller's choice. What
/// bounds it is the connections themselves — one entry per open mutual-TLS connection, held
/// by the guard the front door keeps ([`Presenting`]) and removed when that connection ends,
/// however it ends.
fn presented_certificates() -> &'static Mutex<BTreeMap<String, Vec<u8>>> {
    static PRESENTED: OnceLock<Mutex<BTreeMap<String, Vec<u8>>>> = OnceLock::new();
    PRESENTED.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The register, with a lock a panicking holder cannot take away: a poisoned register would
/// otherwise refuse every later connection its certificate.
fn held_certificates() -> MutexGuard<'static, BTreeMap<String, Vec<u8>>> {
    presented_certificates()
        .lock()
        .unwrap_or_else(::std::sync::PoisonError::into_inner)
}

/// The certificate ONE connection presented, held for as long as that connection is open.
///
/// Dropping it withdraws the certificate from the register, so a connection that ended — a
/// client that closed it, a handshake torn down, a panic contained on the connection's own
/// task — leaves nothing behind, and the token it stated resolves to nothing from then on.
pub(crate) struct Presenting {
    /// The token the connection's forwarded requests state, which is what the register holds
    /// the certificate under.
    token: String,
}

impl Presenting {
    /// The token to state on a request forwarded from this connection.
    pub(crate) fn token(&self) -> &str {
        &self.token
    }
}

impl ::std::fmt::Debug for Presenting {
    /// The type and nothing else: neither the token nor the certificate held under it is ever
    /// printed.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.debug_struct("Presenting").finish_non_exhaustive()
    }
}

impl Drop for Presenting {
    fn drop(&mut self) {
        held_certificates().remove(&self.token);
    }
}

/// HOLD `der` as the certificate one connection presented, answering the handle that keeps it
/// held and carries the token its requests state.
///
/// Called by the front door that ran the handshake, once per connection: the certificate is a
/// fact of the connection, so every request on it reports the same leaf. The token is a fresh
/// v4 UUID drawn from the tree's own generator (`::emulator_telemetry::BatchId::random`, the
/// draw this crate already mints an unguessable handle with), so nothing about the connection
/// can be read out of it and no client can write one.
pub(crate) fn presenting(der: &[u8]) -> Presenting {
    let token = ::emulator_telemetry::BatchId::random().as_str().to_string();
    held_certificates().insert(token.clone(), der.to_vec());
    Presenting { token }
}

/// The `clientCert` object the call `req` reports, or `None` when the connection presented no
/// certificate.
///
/// `None` also for a request that states a token no front door of this process is holding a
/// certificate under — which is every value a client could write — and for a statement that
/// is no certificate this emulator can read at all: a call reports what was observed about
/// its own connection or nothing, never a guess.
#[must_use]
pub(crate) fn presented_by(req: &RtRequest) -> Option<Value> {
    let stated = req.headers().get(PRESENTED_CLIENT_CERTIFICATE_HEADER)?;
    // The lock covers the lookup alone: the certificate is copied out and read off the lock,
    // so no request's parsing holds the register every front door shares.
    let held = held_certificates().get(stated).cloned()?;
    presented_object(&held)
}

/// The `clientCert` object the certificate `der` reports, or `None` when `der` is no
/// certificate.
///
/// The member names are the ones an HTTP api's request context carries for a call that
/// authenticated with mutual TLS, and each value is read out of the certificate's own bytes.
fn presented_object(der: &[u8]) -> Option<Value> {
    let certificate = ::x509_cert::Certificate::from_der(der).ok()?;
    let read = &certificate.tbs_certificate;
    let mut validity = ::serde_json::Map::new();
    // "validity.notBefore — the date before which the certificate is not valid" and
    // "validity.notAfter — the date after which the certificate is not valid", in the form a
    // certificate's own printer writes a validity bound in ([`certificate_time`]).
    if let Some(at) = certificate_time(read.validity.not_before.to_system_time()) {
        validity.insert("notBefore".to_string(), json!(at));
    }
    if let Some(at) = certificate_time(read.validity.not_after.to_system_time()) {
        validity.insert("notAfter".to_string(), json!(at));
    }
    Some(json!({
        // "clientCertPem — the PEM-encoded client certificate that the client presented": the
        // certificate's own bytes in the container a certificate is encapsulated in.
        "clientCertPem": certificate_pem(der),
        // "subjectDN — the distinguished name of the subject of the certificate that a client
        // presents" and "issuerDN — the distinguished name of the issuer of the certificate
        // that a client presents", each rendered by the one X.509 reader of this crate.
        "subjectDN": read.subject.to_string(),
        "issuerDN": read.issuer.to_string(),
        // "serialNumber — the serial number of the certificate": the integer the certificate
        // encodes, in decimal.
        "serialNumber": decimal_serial(read.serial_number.as_bytes()),
        "validity": Value::Object(validity),
    }))
}

/// The PEM label a certificate is encapsulated under, which is what makes the text open with
/// `-----BEGIN CERTIFICATE-----` and close with the matching end line.
const CERTIFICATE_PEM_TAG: &str = "CERTIFICATE";

/// `der` in that container, written by the maintained coder for the format with the line
/// ending a reported client certificate's PEM carries (`\n`).
fn certificate_pem(der: &[u8]) -> String {
    ::pem::encode_config(
        &::pem::Pem::new(CERTIFICATE_PEM_TAG, der.to_vec()),
        ::pem::EncodeConfig::new().set_line_ending(::pem::LineEnding::LF),
    )
}

/// The serial number `encoded` carries, in DECIMAL.
///
/// A certificate's serial is a DER integer of up to twenty octets — far past what a machine
/// integer holds — so the conversion is done by the maintained big-integer library rather
/// than by an accumulator of this module's own. The octets are read big-endian and unsigned,
/// which is what a serial is: RFC 5280 §4.1.2.2 requires a positive integer, and a leading
/// zero octet an encoder wrote to keep it positive changes nothing about the value.
fn decimal_serial(encoded: &[u8]) -> String {
    ::num_bigint::BigUint::from_bytes_be(encoded).to_str_radix(10)
}

/// The instant `at` in the form a certificate's own printer writes a validity bound in:
/// `Mon  d HH:MM:SS yyyy GMT`, with the day of the month space-padded to two characters.
///
/// Built from the one HTTP-date rendering this tree has, so there is no second calendar
/// here: the fields are the same, in the same units, and only their order and the day's
/// padding differ.
fn certificate_time(at: SystemTime) -> Option<String> {
    // The HTTP date is `Wed, 21 Oct 2015 07:28:00 GMT`.
    let http_date = ::aws_smithy_types::DateTime::from(at)
        .fmt(::aws_smithy_types::date_time::Format::HttpDate)
        .ok()?;
    let (_weekday, rest) = http_date.split_once(", ")?;
    let mut fields = rest.split(' ');
    let day = fields.next()?;
    let month = fields.next()?;
    let year = fields.next()?;
    let time = fields.next()?;
    // The day carries no leading zero in this form; it is padded with a space instead, so the
    // field stays two characters wide.
    let day = day.trim_start_matches('0');
    Some(format!("{month} {day:>2} {time} {year} GMT"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One certificate authority a case signs a client certificate with.
    struct Authority {
        certificate: ::rcgen::Certificate,
        key: ::rcgen::KeyPair,
    }

    /// A real CA certificate whose subject is the single common name `common_name`.
    fn authority(common_name: &str) -> Authority {
        let key = ::rcgen::KeyPair::generate().expect("a key pair");
        let mut params =
            ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
        params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
        let mut subject = ::rcgen::DistinguishedName::new();
        subject.push(::rcgen::DnType::CommonName, common_name);
        params.distinguished_name = subject;
        Authority {
            certificate: params.self_signed(&key).expect("a self-signed CA"),
            key,
        }
    }

    /// A real client certificate signed by `authority`, carrying `subject` as its
    /// distinguished name (in the order the attributes are pushed), `serial` as its serial
    /// number and the two days as its validity window.
    fn client_certificate(
        authority: &Authority,
        subject: &[(::rcgen::DnType, &str)],
        serial: Vec<u8>,
        not_before: (i32, u8, u8),
        not_after: (i32, u8, u8),
    ) -> Vec<u8> {
        let key = ::rcgen::KeyPair::generate().expect("a key pair");
        let mut params =
            ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
        let mut name = ::rcgen::DistinguishedName::new();
        for (kind, value) in subject {
            name.push(kind.clone(), *value);
        }
        params.distinguished_name = name;
        params.serial_number = Some(::rcgen::SerialNumber::from(serial));
        params.not_before = ::rcgen::date_time_ymd(not_before.0, not_before.1, not_before.2);
        params.not_after = ::rcgen::date_time_ymd(not_after.0, not_after.1, not_after.2);
        params
            .signed_by(&key, &authority.certificate, &authority.key)
            .expect("a signed client certificate")
            .der()
            .to_vec()
    }

    /// One row: the certificate a connection presented, and the members the call reports.
    struct Row {
        case: &'static str,
        subject: &'static [(::rcgen::DnType, &'static str)],
        serial: &'static [u8],
        not_before: (i32, u8, u8),
        not_after: (i32, u8, u8),
        /// The issuer's own common name, which is the whole of its distinguished name.
        issuer: &'static str,
        subject_dn: &'static str,
        issuer_dn: &'static str,
        serial_number: &'static str,
        not_before_reported: &'static str,
        not_after_reported: &'static str,
    }

    /// RULE: every member of the reported `clientCert` is read out of the PRESENTED
    /// certificate — the distinguished names as RFC 4514 renders them, the serial as the
    /// decimal integer the certificate encodes, and the validity bounds in the form a
    /// certificate's own printer writes them.
    ///
    /// The rows span what the rule generalises over: how many attributes the subject carries,
    /// how wide the serial is (one octet, one past what a machine integer holds, and one whose
    /// leading octet has its high bit set) and where in the month and the year each validity
    /// bound falls.
    #[test]
    fn every_reported_member_is_read_out_of_the_presented_certificate() {
        const ROWS: &[Row] = &[
            Row {
                case: "a single-attribute subject and a one-octet serial",
                subject: &[(::rcgen::DnType::CommonName, "solo.example.com")],
                serial: &[0x01],
                not_before: (2019, 5, 28),
                not_after: (2021, 8, 5),
                issuer: "single-ca.example.com",
                subject_dn: "CN=solo.example.com",
                issuer_dn: "CN=single-ca.example.com",
                serial_number: "1",
                // The day of the month is space-padded, so a day under ten carries two
                // spaces ahead of it.
                not_before_reported: "May 28 00:00:00 2019 GMT",
                not_after_reported: "Aug  5 00:00:00 2021 GMT",
            },
            Row {
                case: "an organization behind the common name, and a serial past a 64-bit \
                       integer",
                subject: &[
                    (::rcgen::DnType::CommonName, "ok.example.com"),
                    (::rcgen::DnType::OrganizationName, "Example Corp"),
                ],
                // 2^64, one octet past what a machine integer holds.
                serial: &[0x01, 0, 0, 0, 0, 0, 0, 0, 0],
                not_before: (2024, 1, 2),
                not_after: (2034, 12, 31),
                issuer: "trusted-ca.example.com",
                // RFC 4514 renders the attributes in the REVERSE of the order the certificate
                // encodes them, so the organization pushed last is written first.
                subject_dn: "O=Example Corp,CN=ok.example.com",
                issuer_dn: "CN=trusted-ca.example.com",
                serial_number: "18446744073709551616",
                not_before_reported: "Jan  2 00:00:00 2024 GMT",
                not_after_reported: "Dec 31 00:00:00 2034 GMT",
            },
            Row {
                case: "three attributes, and a serial whose leading octet has its high bit set",
                subject: &[
                    (::rcgen::DnType::CommonName, "deep.example.com"),
                    (::rcgen::DnType::OrganizationalUnitName, "Payments"),
                    (::rcgen::DnType::OrganizationName, "Example Corp"),
                ],
                serial: &[0xff, 0xff],
                not_before: (2020, 2, 29),
                not_after: (2030, 10, 9),
                issuer: "another-ca.example.net",
                subject_dn: "O=Example Corp,OU=Payments,CN=deep.example.com",
                issuer_dn: "CN=another-ca.example.net",
                serial_number: "65535",
                not_before_reported: "Feb 29 00:00:00 2020 GMT",
                not_after_reported: "Oct  9 00:00:00 2030 GMT",
            },
        ];

        for row in ROWS {
            let case = row.case;
            let signer = authority(row.issuer);
            let der = client_certificate(
                &signer,
                row.subject,
                row.serial.to_vec(),
                row.not_before,
                row.not_after,
            );
            let reported = presented_object(&der)
                .unwrap_or_else(|| panic!("case {case}: a real certificate has to be read"));
            let member = |path: &str| {
                reported
                    .pointer(path)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case}: no {path} in {reported}"))
                    .to_string()
            };
            for (path, expected) in [
                ("/subjectDN", row.subject_dn),
                ("/issuerDN", row.issuer_dn),
                ("/serialNumber", row.serial_number),
                ("/validity/notBefore", row.not_before_reported),
                ("/validity/notAfter", row.not_after_reported),
            ] {
                let got = member(path);
                assert_eq!(
                    got, expected,
                    "case {case}: expected {path} to be {expected:?}, got {got:?}"
                );
            }
            // The PEM is the certificate's own bytes in the container, so it reads back as
            // the very certificate that was presented.
            let pem = member("/clientCertPem");
            assert!(
                pem.starts_with("-----BEGIN CERTIFICATE-----\n")
                    && pem.ends_with("-----END CERTIFICATE-----\n"),
                "case {case}: expected a PEM certificate block, got {pem:?}"
            );
            let mut reader = ::std::io::BufReader::new(pem.as_bytes());
            let read: Vec<Vec<u8>> = ::rustls_pemfile::certs(&mut reader)
                .filter_map(Result::ok)
                .map(|block| block.as_ref().to_vec())
                .collect();
            assert_eq!(
                read,
                vec![der.clone()],
                "case {case}: expected the presented certificate's own bytes back out of the \
                 PEM"
            );
        }
    }

    /// RULE: a statement this plane cannot read as a certificate reports NOTHING — a call
    /// reports what was observed about its connection or no object at all, never a guess.
    #[test]
    fn a_statement_that_is_no_certificate_reports_nothing() {
        let cases: [(&str, &[u8]); 3] = [
            ("no bytes at all", b""),
            ("bytes that are no DER", b"not a certificate"),
            // A well-formed DER value that is not a certificate: an empty SEQUENCE.
            ("a DER value that is not a certificate", &[0x30, 0x00]),
        ];
        for (case, stated) in cases {
            assert!(
                presented_object(stated).is_none(),
                "case {case}: expected nothing reported for a statement that is no certificate"
            );
        }
    }

    /// RULE: the certificate a front door HOLDS is read back by the token it states and by no
    /// value a client could write, it is withdrawn when the connection that presented it ends,
    /// and the header name is matched however it is cased.
    #[test]
    fn only_the_token_a_front_door_holds_names_a_presented_certificate() {
        let signer = authority("round-trip-ca.example.com");
        let der = client_certificate(
            &signer,
            &[(::rcgen::DnType::CommonName, "round-trip.example.com")],
            vec![0x2a],
            (2024, 1, 1),
            (2034, 1, 1),
        );
        let holding = presenting(&der);
        let token = holding.token().to_string();
        assert_eq!(
            held_certificates().get(&token).cloned(),
            Some(der.clone()),
            "expected the front door's own handle to hold the presented certificate"
        );
        // A token nothing is held under — which is every value a client could write — names
        // no certificate.
        for forged in [String::new(), "0".repeat(token.len()), format!("{token}x")] {
            assert!(
                held_certificates().get(&forged).is_none(),
                "case {forged:?}: a token no front door holds names no certificate"
            );
        }
        // Dropping the handle withdraws it, which is what the end of a connection does.
        drop(holding);
        assert!(
            held_certificates().get(&token).is_none(),
            "expected the certificate to be withdrawn with the connection that presented it"
        );

        for spelling in [
            PRESENTED_CLIENT_CERTIFICATE_HEADER.to_string(),
            PRESENTED_CLIENT_CERTIFICATE_HEADER.to_uppercase(),
        ] {
            assert!(
                states_the_presented_certificate(&spelling),
                "case {spelling}: the header name is matched however it is cased"
            );
        }
        assert!(
            !states_the_presented_certificate("x-forwarded-for"),
            "another header of the request states nothing about the connection's certificate"
        );
    }
}
