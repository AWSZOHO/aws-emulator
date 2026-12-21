// SPDX-License-Identifier: CC0-1.0

//! The SIGNATURE on every document URL this service announces, and the reading of the one
//! a fetch presents.
//!
//! `GetReport`, `GetTermForReport` and `ExportComplianceInquiry` each answer with a
//! `documentPresignedUrl` — "Presigned S3 url to access the report content"
//! (`smithy_query(query="operation",operation="GetReport")`) — so what they hand out is a
//! SigV4 QUERY-PRESIGNED address: the six query-string fields SigV4's query-string
//! authentication states a request's authorization in
//! ([`QUERY_AUTH_FIELDS`]), computed over the address announced. That is what makes the
//! address followable by a client holding no credential of its own, what bounds it to the
//! window it states, and what makes rewriting any part of it detectable: the window and the
//! address are both SIGNED, so neither is a client's to change.
//!
//! The computation is the one the emulator's own front door mints and verifies a presigned
//! request with (`emulator_server::request_authentication::presign_url`), so nothing of
//! SigV4 is written out here: this module decides only WHAT is signed (the address and the
//! receipt it carries) and under WHICH key.
//!
//! The key is this plane's OWN, drawn once per process ([`document_signing_key`]): it is
//! not a credential of any account and not the emulator's own, nothing returns it, nothing
//! else accepts it, and it is gone when the process is — so a URL one run announced is not
//! followable against another. The framework's request verifier is deliberately not the
//! verifier here, because it checks a CALLER's SigV4 against the credentials the emulator
//! minted and holds in its credential store, which this key is not one of.
//!
//! The credential scope names THIS service rather than the object store a real Artifact
//! download is served from: the URL is served by this emulator, so the scope has to name
//! the service a fetch of it is routed to.

use super::*;

/// The method a document URL is signed for: a document is READ, and the address is signed
/// for that read, so a `HEAD` of it — which reports what a `GET` of the same address would
/// answer about that document — is judged against the same signature.
const DOCUMENT_READ_METHOD: &str = "GET";

/// The signing name a document URL's credential scope carries: this service's own, because
/// this emulator is what serves the document the URL names.
///
/// The scope is also what the router resolves a presigned fetch BY (the fourth field of
/// `X-Amz-Credential`), so naming the object store a real Artifact download is served from
/// would route a fetch of this address to the emulated object store instead — two claimants
/// for one address, and no document served at the end of it.
const DOCUMENT_SIGNING_NAME: &str = "artifact";

/// The query field a presigned address carries its credential SCOPE in, beside the five
/// [`service_common::sigv4_presentation`] already names (AWS General Reference,
/// *Authenticating requests: using query parameters*).
const CREDENTIAL_FIELD: &str = "X-Amz-Credential";

/// The six query fields SigV4's query-string authentication version 4 states a request's
/// authorization in. A presigned address carries all six, and an address missing any one of
/// them has stated an incomplete authorization rather than another kind of one
/// ([`DocumentUrlSignature::Incomplete`]).
pub const QUERY_AUTH_FIELDS: [&str; 6] = [
    ::service_common::sigv4_presentation::PRESIGNED_ALGORITHM,
    CREDENTIAL_FIELD,
    ::service_common::sigv4_presentation::PRESIGNED_DATE,
    ::service_common::sigv4_presentation::PRESIGNED_EXPIRES,
    ::service_common::sigv4_presentation::PRESIGNED_SIGNED_HEADERS,
    ::service_common::sigv4_presentation::PRESIGNED_SIGNATURE,
];

/// How long a document URL this service announces stays valid: the 899-second window AWS
/// Artifact states in the query-string authorization of every document address it issues.
///
/// The member's own documentation says only that it is a presigned URL, so the window is
/// not a modelled value — it is a fixed property of the ADDRESS the service hands out, the
/// same integer on every call and for every kind of document, and well inside the longest a
/// query-string authorization may state (`MAX_PRESIGNED_WINDOW_SECONDS`). It is SIGNED into
/// the address ([`presigned_document_url`]), so it is not a field the holder of a URL may
/// raise or lower: an address stating any other window is one this service did not mint.
pub const DOCUMENT_URL_TTL: Duration = Duration::from_secs(899);

/// The most query fields a document fetch may carry.
///
/// A URL this service mints carries the six signing fields and the one receipt, so this is
/// those plus a little room: refusing a longer query on its COUNT alone keeps what a
/// verification costs independent of how many fields a caller sends.
const MAX_DOCUMENT_QUERY_FIELDS: usize = 10;

/// One document URL this service announces: `host` (the endpoint the caller reached this
/// emulator on — see [`document_url_host`]) and `path` (the path the document is published
/// at), carrying `query` (the receipt that authorises the fetch, decoded) and the
/// query-string signature over the whole of it.
///
/// `signed_at` and `lifetime` are parameters rather than read from the clock here, so that
/// one computation both MINTS an address and VERIFIES one: a fetch is judged by re-signing
/// at the instant and for the window the presented address itself states
/// ([`document_url_signature`]).
///
/// An address the signer cannot be built for is announced UNSIGNED, and the document plane
/// then refuses it rather than serving a document from an address whose signature nothing
/// computed.
pub fn presigned_document_url(
    host: &str,
    path: &str,
    query: &[(&str, &str)],
    signed_at: SystemTime,
    lifetime: Duration,
) -> String {
    presign_document(host, path, query, signed_at, lifetime).unwrap_or_else(|| {
        ::tracing::warn!(%path, "a document URL could not be signed");
        format!("https://{host}{path}")
    })
}

/// What the query-string authorization a document fetch presents IS: the verdict
/// `crate::service`'s document planes serve or refuse on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentUrlSignature {
    /// Signed by this service, over this address, and inside the window it states.
    Honoured,
    /// No field of a query-string authorization at all: an anonymous fetch of a document
    /// only a presigned address reaches.
    Absent,
    /// Some fields of one but not all six: the authorization the address states is
    /// incomplete, which is its own refusal class.
    Incomplete,
    /// Signed by this service, but the window the address states has closed.
    Expired,
    /// A signature that does not verify over the address it was presented on: a field was
    /// rewritten, the address was, or it was signed by something else.
    Invalid,
}

/// Whether the address a document fetch presents is one this service signed and still
/// honours.
///
/// `target` is the request target as it arrived (path and query) and `host` the endpoint it
/// arrived on — the two halves of the address the signature covers. The address is honoured
/// when it is FIELD FOR FIELD the one this service would mint over that target, at the
/// instant and for the window the address itself states: the signing fields are stripped,
/// everything else in the query travels into the address being re-signed, and what comes
/// back is compared with what was presented. So a rewritten algorithm, scope, timestamp,
/// window, signed-header list or signature, a field of a client's own, another endpoint host
/// and another document's address are each an address this service did not mint. A window
/// longer than [`DOCUMENT_URL_TTL`] is not one it ever mints either.
///
/// The path and the carried fields are read DECODED, so a percent-encoded spelling of a
/// segment verifies exactly as the character it escapes does (RFC 3986 §2.1, the rule
/// [`decoded_path_segments`] resolves a path under): a client, SDK or proxy that re-spells
/// the address on the way is still following the address this service announced.
pub fn document_url_signature(
    host: &str,
    target: &str,
    now: SystemTime,
) -> DocumentUrlSignature {
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, query),
        None => (target, ""),
    };
    let presented = query_fields(query);
    let stated = |name: &str| {
        presented
            .iter()
            .find_map(|(field, value)| (*field == name).then_some(*value))
    };
    // WHICH refusal class an incomplete authorization is, before anything is computed: an
    // address stating none of the fields presents no query-string authorization at all,
    // and one stating some of them has presented an incomplete one.
    let fields_stated = QUERY_AUTH_FIELDS
        .iter()
        .filter(|field| stated(field).is_some_and(|value| !value.is_empty()))
        .count();
    if fields_stated == 0 {
        return DocumentUrlSignature::Absent;
    }
    if fields_stated < QUERY_AUTH_FIELDS.len() {
        return DocumentUrlSignature::Incomplete;
    }
    // The field count is the one part of this check a CALLER chooses, so it is capped
    // before the address is re-signed.
    if presented.len() > MAX_DOCUMENT_QUERY_FIELDS {
        return DocumentUrlSignature::Invalid;
    }
    let (Some(signed_at), Some(expires)) = (
        stated(::service_common::sigv4_presentation::PRESIGNED_DATE)
            .and_then(::service_common::sigv4_presentation::presigned_signing_instant),
        stated(::service_common::sigv4_presentation::PRESIGNED_EXPIRES)
            .and_then(|expires| expires.parse::<u64>().ok()),
    ) else {
        return DocumentUrlSignature::Invalid;
    };
    let lifetime = Duration::from_secs(expires);
    if lifetime > DOCUMENT_URL_TTL {
        return DocumentUrlSignature::Invalid;
    }
    let Some(expires_at) = signed_at.checked_add(lifetime) else {
        return DocumentUrlSignature::Invalid;
    };
    // Every field the signing adds is dropped and everything else is part of the address
    // the signature covers, so a field a client appended of its own travels into it.
    let path = ::smithy_server_runtime::percent_decode(path);
    let carried: Vec<(String, String)> = presented
        .iter()
        .filter(|(field, _value)| !QUERY_AUTH_FIELDS.contains(field))
        .map(|(field, value)| {
            (
                ::smithy_server_runtime::percent_decode(field),
                ::smithy_server_runtime::percent_decode(value),
            )
        })
        .collect();
    let carried: Vec<(&str, &str)> = carried
        .iter()
        .map(|(field, value)| (field.as_str(), value.as_str()))
        .collect();
    let minted = presign_document(host, &path, &carried, signed_at, lifetime);
    let Some((_address, minted_query)) = minted
        .as_deref()
        .and_then(|minted| minted.split_once('?'))
    else {
        return DocumentUrlSignature::Invalid;
    };
    let minted = query_fields(minted_query);
    let signs_alike = QUERY_AUTH_FIELDS.iter().all(|field| {
        let minted = minted
            .iter()
            .find_map(|(name, value)| (name == field).then_some(*value));
        match (minted, stated(field)) {
            // The signature is the field derived from this plane's own key, so how long
            // its comparison takes must not depend on how much of a presented one was
            // right.
            (Some(minted), Some(presented))
                if *field == ::service_common::sigv4_presentation::PRESIGNED_SIGNATURE =>
            {
                same_signature(minted, presented)
            }
            (Some(minted), Some(presented)) => minted == presented,
            _ => false,
        }
    });
    if !signs_alike {
        return DocumentUrlSignature::Invalid;
    }
    // The window is answered only for an address that IS this service's: one it never
    // minted is not expired, it is invalid.
    if now >= expires_at {
        DocumentUrlSignature::Expired
    } else {
        DocumentUrlSignature::Honoured
    }
}

/// The signing of one document address, shared by the mint and the verification so there is
/// one computation and no second statement of what a signature covers.
///
/// `path` and the names and values of `query` are DECODED; the signer encodes each the way
/// it reads them back. `None` when the address cannot be signed at all (a path that does
/// not start with `/`, or a window the signer does not take).
fn presign_document(
    host: &str,
    path: &str,
    query: &[(&str, &str)],
    signed_at: SystemTime,
    lifetime: Duration,
) -> Option<String> {
    let endpoint = format!("https://{host}");
    let target = ::emulator_server::request_authentication::PresignTarget {
        endpoint: &endpoint,
        method: DOCUMENT_READ_METHOD,
        signing_name: DOCUMENT_SIGNING_NAME,
        region: service_region(),
        path,
        query,
        headers: &[],
    };
    ::emulator_server::request_authentication::presign_url(
        &target,
        document_signing_key_id(),
        document_signing_key(),
        signed_at,
        lifetime.as_secs(),
    )
}

/// The query fields of `query`, in the order they arrived, as (name, value) pairs. The
/// values stay exactly as they arrived, because what was signed is the address as it was
/// WRITTEN.
fn query_fields(query: &str) -> Vec<(&str, &str)> {
    query
        .split('&')
        .filter(|field| !field.is_empty())
        .map(|field| field.split_once('=').unwrap_or((field, "")))
        .collect()
}

/// `expected == presented`, without stopping at the first byte that differs.
fn same_signature(expected: &str, presented: &str) -> bool {
    let (expected, presented) = (expected.as_bytes(), presented.as_bytes());
    expected.len() == presented.len()
        && expected
            .iter()
            .zip(presented)
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            })
            == 0
}

/// The key this service's document planes sign a published URL with.
///
/// Drawn once per process from the randomness a v4 UUID is drawn from — the same source the
/// download receipts of this store are minted from — and never reported: it is the planes'
/// own signing key, not a credential of any account and not the emulator's own.
fn document_signing_key() -> &'static str {
    static KEY: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        format!(
            "{}{}",
            ::uuid::Uuid::new_v4().simple(),
            ::uuid::Uuid::new_v4().simple()
        )
    })
    .as_str()
}

/// The id of that key, as a published URL's `X-Amz-Credential` names the signer: the
/// 20-character shape of a temporary access key id, so the scope has the form a reader of
/// one expects without revealing the key.
fn document_signing_key_id() -> &'static str {
    static KEY_ID: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    KEY_ID
        .get_or_init(|| {
            let drawn: String = ::uuid::Uuid::new_v4()
                .simple()
                .to_string()
                .chars()
                .take(16)
                .collect();
            format!("ASIA{}", drawn.to_ascii_uppercase())
        })
        .as_str()
}
