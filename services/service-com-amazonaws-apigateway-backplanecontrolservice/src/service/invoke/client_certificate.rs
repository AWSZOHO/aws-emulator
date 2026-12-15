// SPDX-License-Identifier: CC0-1.0

//! The CLIENT CERTIFICATE one call arrived under, and the `$context.identity.clientCert`
//! members the call reports it by.
//!
//! A custom domain name configured with `mutualTlsAuthentication` ASKS the client for a
//! certificate and admits only one its truststore trusts, so a call served through such a
//! record arrived under a certificate the front door observed — and API Gateway publishes what
//! it observed to the call: `$context.identity.clientCert.clientCertPem`, `.subjectDN`,
//! `.issuerDN`, `.serialNumber` and `.validity.notBefore` / `.validity.notAfter` are "available
//! when a client authenticates with mutual TLS", which a mapping template renders, a stage's
//! access log records and a proxy integration's event carries under `requestContext.identity`.
//! A call that presented no certificate — every call on the api's own endpoint, and every call
//! on a record enforcing no mutual TLS — carries none of those members at all, so a reference
//! to one renders as nothing, exactly as a reference to any other member the call has no value
//! for does.
//!
//! # Where the values come from
//!
//! They are facts of the CONNECTION, not of the request: the handshake runs on the record's own
//! socket ([`crate::service::custom_domain_socket`]), which is the only place in this process
//! that sees a client's certificate at all. That socket HOLDS the leaf it was presented for as
//! long as the connection lasts ([`presenting`]) and states only the TOKEN it is held under on
//! the hop it makes to this plane ([`PRESENTED_CLIENT_CERTIFICATE_HEADER`]), dropping whatever
//! the client wrote under that name. A token is drawn rather than derived, so a request that
//! did not arrive on that front door can state nothing this plane resolves, and this plane
//! takes the header off the request ([`states_the_presented_certificate`]) so no template,
//! event, log record or backend ever sees a header of this emulator's own.
//!
//! Every member is then DERIVED from that leaf's own bytes: the distinguished names as the one
//! X.509 reader of this tree renders them (the rendering `truststoreWarnings` already names a
//! certificate authority by — `crate::state::mutual_tls_truststore`), the serial as the decimal
//! integer the certificate encodes, the validity bounds in the form a certificate's own printer
//! writes them, and the PEM as the container the certificate is encapsulated in.

use super::*;

/// The X.509 reader's decoder, which is what reads the DER a connection presented as a
/// certificate.
use ::x509_cert::der::Decode as _;

/// The header the TOKEN of the certificate a client presented travels in, from the socket
/// that ran the handshake to this plane.
///
/// What travels is a token, never the certificate: the front door that ran the handshake
/// HOLDS the leaf for as long as the connection lasts ([`presenting`]) and states only the
/// token the leaf is held under, so a request that did NOT arrive on that front door can state
/// nothing this plane resolves — a token is drawn, not derived, and a client cannot write one
/// that names a certificate. The socket also drops whatever the client sent under this name,
/// and this plane takes the header off the request before anything of the api is served, so no
/// template, event, log record or backend sees a header of this emulator's own.
pub const PRESENTED_CLIENT_CERTIFICATE_HEADER: &str =
    "x-emulator-apigateway-mtls-client-certificate";

/// Whether `name` is that header, compared case-insensitively as a header name is.
///
/// Read by both ends: the socket skips a client's own copy when it builds the forwarded
/// request, and this plane leaves the header out of every map a template, an event, a log
/// record or a passed-through request is built from.
#[must_use]
pub(crate) fn states_the_presented_certificate(name: &str) -> bool {
    name.eq_ignore_ascii_case(PRESENTED_CLIENT_CERTIFICATE_HEADER)
}

/// How wide the token a presented certificate is held under is: thirty-two characters, each
/// drawn independently by the one draw this service mints opaque handles with
/// ([`crate::state::identifier::drawn_id`]).
///
/// Wide enough that a client cannot arrive at one by writing values: the token is the whole of
/// what makes the statement the front door makes unforgeable, so it is drawn far wider than the
/// identifiers this service hands out for records.
const PRESENTED_TOKEN_WIDTH: usize = 32;

/// The certificates the mutual-TLS front doors of this process are holding for the connections
/// they have OPEN, each under the token its forwarded requests state.
///
/// One register for the whole service, as the front doors' own in-flight cap is: a caller
/// chooses how many custom domain names exist, and an entry per custom domain name would make
/// the register's size a caller's choice. What bounds it is the connections themselves — one
/// entry per open mutual-TLS connection, held by the guard the front door keeps
/// ([`Presenting`]) and removed when that connection ends, however it ends.
fn presented_certificates() -> &'static ::std::sync::Mutex<BTreeMap<String, Vec<u8>>> {
    static PRESENTED: ::std::sync::OnceLock<::std::sync::Mutex<BTreeMap<String, Vec<u8>>>> =
        ::std::sync::OnceLock::new();
    PRESENTED.get_or_init(|| ::std::sync::Mutex::new(BTreeMap::new()))
}

/// The register, with a lock a panicking holder cannot take away: a poisoned register would
/// otherwise refuse every later connection its certificate.
fn held_certificates() -> ::std::sync::MutexGuard<'static, BTreeMap<String, Vec<u8>>> {
    presented_certificates()
        .lock()
        .unwrap_or_else(::std::sync::PoisonError::into_inner)
}

/// The certificate ONE connection presented, held for as long as that connection is open.
///
/// Dropping it withdraws the certificate from the register, so a connection that ended — a
/// client that closed it, a handshake torn down, a panic contained on the connection's own task
/// — leaves nothing behind, and the token it stated resolves to nothing from then on.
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
    /// The token and nothing else: the certificate held under it is never printed.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("Presenting")
            .finish_non_exhaustive()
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
/// fact of the connection, so every request on it reports the same leaf.
pub(crate) fn presenting(der: &[u8]) -> Presenting {
    let token = crate::state::identifier::drawn_id(PRESENTED_TOKEN_WIDTH);
    held_certificates().insert(token.clone(), der.to_vec());
    Presenting { token }
}

/// The `$context.identity.clientCert` members of the call `req` is, keyed by the member path a
/// reference reads each by.
///
/// EMPTY when the connection presented no certificate — which includes every request that
/// states a token no front door of this process is holding a certificate under, so a header a
/// client wrote reports nothing — and when what is held is not a certificate this emulator can
/// read at all: a call reports what was observed about its own connection or nothing, never a
/// guess.
#[must_use]
pub(crate) fn presented_by(req: &RtRequest) -> BTreeMap<String, String> {
    let Some(stated) = req.headers().get(PRESENTED_CLIENT_CERTIFICATE_HEADER) else {
        return BTreeMap::new();
    };
    // The lock covers the lookup alone: the certificate is copied out and read off the lock, so
    // no request's parsing holds the register every front door shares.
    let held = held_certificates().get(stated).cloned();
    held.as_deref()
        .and_then(presented_members)
        .unwrap_or_default()
}

/// The member path `name` is read by: `identity.clientCert.<name>`, under the
/// [`IDENTITY_MEMBER_PREFIX`] every value naming WHO called sits under.
fn member(name: &str) -> String {
    format!("{IDENTITY_MEMBER_PREFIX}clientCert.{name}")
}

/// Every member the certificate `der` reports, or `None` when `der` is no certificate.
fn presented_members(der: &[u8]) -> Option<BTreeMap<String, String>> {
    let certificate = ::x509_cert::Certificate::from_der(der).ok()?;
    let read = &certificate.tbs_certificate;
    let mut members = BTreeMap::new();
    // "clientCertPem — The PEM-encoded client certificate that the client presented": the
    // certificate's own bytes in the container a certificate is encapsulated in.
    members.insert(member("clientCertPem"), certificate_pem(der));
    // "subjectDN — The distinguished name of the subject of the certificate that a client
    // presents" and "issuerDN — The distinguished name of the issuer of the certificate that a
    // client presents", each rendered by the one X.509 reader of this tree, which is the
    // rendering a truststore warning already names an authority by.
    members.insert(member("subjectDN"), read.subject.to_string());
    members.insert(member("issuerDN"), read.issuer.to_string());
    // "serialNumber — The serial number of the certificate": the integer the certificate
    // encodes, in decimal.
    members.insert(
        member("serialNumber"),
        decimal_serial(read.serial_number.as_bytes()),
    );
    // "validity.notBefore — The date before which the certificate is not valid" and
    // "validity.notAfter — The date after which the certificate is not valid", in the form a
    // certificate's own printer writes a validity bound in ([`certificate_time`]).
    if let Some(at) = certificate_time(read.validity.not_before.to_system_time()) {
        members.insert(member("validity.notBefore"), at);
    }
    if let Some(at) = certificate_time(read.validity.not_after.to_system_time()) {
        members.insert(member("validity.notAfter"), at);
    }
    Some(members)
}

/// The PEM label a certificate is encapsulated under, which is what makes the text open with
/// `-----BEGIN CERTIFICATE-----` and close with the matching end line.
const CERTIFICATE_PEM_TAG: &str = "CERTIFICATE";

/// `der` in that container, written by the maintained coder for the format with the line
/// ending a reported client certificate's PEM carries (`\n`, the ending a payload's
/// `clientCertPem` is written with).
fn certificate_pem(der: &[u8]) -> String {
    ::pem::encode_config(
        &::pem::Pem::new(CERTIFICATE_PEM_TAG, der.to_vec()),
        ::pem::EncodeConfig::new().set_line_ending(::pem::LineEnding::LF),
    )
}

/// The serial number `encoded` carries, in DECIMAL.
///
/// A certificate's serial is a DER integer of up to twenty octets — far past what a machine
/// integer holds — so the conversion is done by the maintained big-integer library rather than
/// by an accumulator of this module's own. The octets are read big-endian and unsigned, which
/// is what a serial is: RFC 5280 requires a positive integer, and a leading zero octet an
/// encoder wrote to keep it positive changes nothing about the value.
fn decimal_serial(encoded: &[u8]) -> String {
    ::num_bigint::BigUint::from_bytes_be(encoded).to_str_radix(10)
}

/// The instant `at` in the form a certificate's own printer writes a validity bound in:
/// `Mon  d HH:MM:SS yyyy GMT`, with the day of the month space-padded to two characters.
///
/// Built from the one HTTP-date rendering this tree has, so there is no second calendar here:
/// the fields are the same, in the same units, and only their order and the day's padding
/// differ.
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
mod tests;
