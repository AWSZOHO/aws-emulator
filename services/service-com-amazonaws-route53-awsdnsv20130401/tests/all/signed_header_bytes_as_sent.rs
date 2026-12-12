// SPDX-License-Identifier: CC0-1.0

//! What a SigV4 signature covers on this endpoint: the request AS IT ARRIVED, byte for byte.
//!
//! The canonical request a signature is taken over names each header the request's
//! `SignedHeaders` element lists and states the value that header carried, "trimmed of excess
//! white space before and after, with sequential spaces converted into a single space" (AWS
//! General Reference, *Create a canonical request*). A header field value is a BYTE string
//! ("words of \*TEXT MAY contain characters from character sets other than ISO-8859-1 only when
//! encoded", RFC 2616, *Message Headers*), so the rule under test follows from those two
//! sentences:
//!
//! > A correctly signed request is served whatever bytes its signed header values carry. Only
//! > the WHITE SPACE around and inside a value is folded — an interior run of spaces or tabs
//! > becoming one space; every other byte of it, a byte outside ASCII included, is signed
//! > exactly as the request put it on the wire, and in whichever of SigV4's two presentations
//! > the credential travels.
//!
//! The boundary is pinned beside it, because the rule is about WHICH string the signature is
//! taken over and not about waving a caller through: a signature taken over any other reading
//! of such a value, a forged signature value, and a credential this emulator never issued are
//! each still refused 403 in this service's own envelope.
//!
//! Every row drives a real request through a router with request authentication ON — the
//! configuration the emulator serves traffic in — carrying a signature computed here from the
//! published derivation, so what is pinned is the wire behaviour a client signing such a
//! request sees.
//!
//! Why it matters: a client that sends any header whose value is not plain ASCII (a note, a
//! description, a filename spelled in ISO-8859-1) signs exactly such a request, so an endpoint
//! that recomputes the signature over anything but the bytes that arrived refuses a caller
//! entitled to read the zone — and no retry or credential refresh fixes it.

use std::time::SystemTime;

use emulator_server::request_authentication::SigV4Authenticator;
use service_common::authentication_refusal::SIGNATURE_MISMATCH_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use super::hosted_zone_records::create_zone_body;

/// The signing name this endpoint verifies a signature for, and the Region a Route 53 call is
/// signed in — the one its endpoint rules resolve for this global service.
const SIGNING_NAME: &str = "route53";
const REGION: &str = "us-east-1";

/// This service's endpoint host, which the signature covers.
const SERVICE_HOST: &str = "route53.amazonaws.com";

/// The one algorithm an AWS4 signature names.
const SIGV4_ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// The class this endpoint answers a credential that resolves whose signature does not verify,
/// and the one it answers a key id it never issued (`src/service/authentication_refusal.rs`).
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";
const UNRESOLVED_CREDENTIAL_CODE: &str = "InvalidClientTokenId";

/// An access key id of the issued form that this emulator never minted.
const NEVER_ISSUED_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// A `Content-Disposition`-style value naming a file whose name is written in ISO-8859-1 — the
/// bytes `résumé.txt` is spelled in by a client whose filesystem is in that encoding, which are
/// no UTF-8 at all.
const ISO_8859_1_TEXT: &[u8] = b"attachment; filename=\"r\xe9sum\xe9.txt\"";

/// Bytes that spell no text in any encoding.
const NON_TEXT: &[u8] = b"\xff\xfe";

/// The credential a request presents.
#[derive(Clone, Debug)]
struct Credential {
    access_key_id: String,
    secret_access_key: String,
}

/// A router with just this service mounted on a fresh shared engine and request authentication
/// ON, beside the account's own published credential.
fn authenticating_emulator() -> (MultiServiceRouter, Credential) {
    let engine: std::sync::Arc<engine::InMemoryEngine> = std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(engine),
    );
    let published = SigV4Authenticator::minted_credentials()
        .expect("turning request authentication on publishes this process's keys");
    let account = Credential {
        access_key_id: published.access_key_id.clone(),
        secret_access_key: published.secret_access_key.clone(),
    };
    (router, account)
}

/// How the row's signer read each signed header value into the canonical request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    /// SigV4's own: trimmed, with interior runs of the white space a field value may carry
    /// folded into one space, every other byte as sent.
    Canonical,
    /// The same fold, with the value's bytes read as the ISO-8859-1 characters they are and
    /// written back as UTF-8 — what a sender holding its header values as text signs. The
    /// request sent the bytes, so this is not its canonical form.
    AsText,
}

/// Where the credential travels: the two presentations SigV4 has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presentation {
    /// The `Authorization` header a signing client writes.
    Header,
    /// The query string a presigned URL carries.
    Presigned,
}

/// `value` as `reading` states it.
fn read(value: &[u8], reading: Reading) -> Vec<u8> {
    let folded = folded(value);
    match reading {
        Reading::Canonical => folded,
        Reading::AsText => as_text(&folded),
    }
}

/// `value` trimmed, with its interior runs of white space folded into one space.
fn folded(value: &[u8]) -> Vec<u8> {
    let start = value
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |last| last + 1);
    let mut folded: Vec<u8> = Vec::with_capacity(end - start);
    for byte in value[start..end].iter().copied() {
        match byte.is_ascii_whitespace() {
            true if folded.last() == Some(&b' ') => continue,
            true => folded.push(b' '),
            false => folded.push(byte),
        }
    }
    folded
}

/// `value`'s bytes as the UTF-8 spelling of the ISO-8859-1 characters they are.
fn as_text(value: &[u8]) -> Vec<u8> {
    let mut text = Vec::with_capacity(value.len());
    for byte in value.iter().copied() {
        match byte.is_ascii() {
            true => text.push(byte),
            false => {
                let mut encoded = [0u8; 4];
                text.extend_from_slice(char::from(byte).encode_utf8(&mut encoded).as_bytes());
            }
        }
    }
    text
}

/// The hex SHA-256 of `bytes`, which is how SigV4 writes every digest it carries.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// `instant` as a SigV4 stamp, `YYYYMMDDTHHMMSSZ`.
fn amz_stamp(instant: SystemTime) -> String {
    let instant = aws_smithy_types::DateTime::from(instant);
    aws_smithy_types::DateTime::from_secs(instant.secs())
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("the signing instant must render")
        .replace(['-', ':'], "")
}

/// One request this suite signs and sends.
struct Signed<'a> {
    method: &'a str,
    path: &'a str,
    /// The headers the signature covers beside `host` and the signing instant, each with the
    /// bytes the request puts on the wire.
    signs: &'a [(&'a str, Vec<u8>)],
    body: &'a [u8],
    presentation: Presentation,
    reading: Reading,
    /// The credential the signature is made with.
    credential: Credential,
    /// Whether the signature VALUE the request presents is one its signer never computed.
    forged: bool,
}

/// What one exchange answered.
struct Answer {
    status: u16,
    body: String,
}

/// The text of the first `<name>…</name>` element of a document.
fn element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// `text` percent-encoded the way SigV4 encodes a query parameter: only the unreserved
/// characters stay.
fn query_encoded(text: &str) -> String {
    const SET: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(text, SET).to_string()
}

/// Sign `signed` and send it to `router`, answering what the endpoint replied.
async fn send(router: &MultiServiceRouter, signed: &Signed<'_>) -> Answer {
    let now = SystemTime::now();
    let stamp = amz_stamp(now);
    let date = stamp[..8].to_string();
    let scope = format!(
        "{}/{date}/{REGION}/{SIGNING_NAME}/aws4_request",
        signed.credential.access_key_id
    );
    let digest = sha256_hex(signed.body);

    // The headers the signature covers: the host the request is addressed to, the instant a
    // header-signed request states in a header of its own, and whatever else the row signs.
    let mut covered: Vec<(String, Vec<u8>)> =
        vec![("host".to_string(), SERVICE_HOST.as_bytes().to_vec())];
    if signed.presentation == Presentation::Header {
        covered.push(("x-amz-date".to_string(), stamp.clone().into_bytes()));
    }
    covered.extend(
        signed
            .signs
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.clone())),
    );
    let mut names: Vec<String> = covered.iter().map(|(name, _)| name.clone()).collect();
    names.sort();
    let signed_headers = names.join(";");

    // The query a presigned request states its authorization in, which its canonical query
    // string is built from (the signature itself is added after signing).
    let presigned_query = [
        ("X-Amz-Algorithm".to_string(), SIGV4_ALGORITHM.to_string()),
        ("X-Amz-Credential".to_string(), scope.clone()),
        ("X-Amz-Date".to_string(), stamp.clone()),
        ("X-Amz-Expires".to_string(), "300".to_string()),
        ("X-Amz-SignedHeaders".to_string(), signed_headers.clone()),
    ];
    let canonical_query = match signed.presentation {
        Presentation::Header => String::new(),
        Presentation::Presigned => presigned_query
            .iter()
            .map(|(name, value)| format!("{}={}", query_encoded(name), query_encoded(value)))
            .collect::<Vec<String>>()
            .join("&"),
    };

    // The canonical request, with each covered value read the way this row's signer reads it.
    // Built as bytes: a value outside UTF-8 is no String.
    let mut lines: Vec<Vec<u8>> = covered
        .iter()
        .map(|(name, value)| {
            let mut line = name.clone().into_bytes();
            line.push(b':');
            line.extend_from_slice(&read(value, signed.reading));
            line.push(b'\n');
            line
        })
        .collect();
    lines.sort();
    let mut canonical_request: Vec<u8> = Vec::new();
    canonical_request.extend_from_slice(signed.method.as_bytes());
    canonical_request.push(b'\n');
    canonical_request.extend_from_slice(signed.path.as_bytes());
    canonical_request.push(b'\n');
    canonical_request.extend_from_slice(canonical_query.as_bytes());
    canonical_request.push(b'\n');
    for line in &lines {
        canonical_request.extend_from_slice(line);
    }
    canonical_request.push(b'\n');
    canonical_request.extend_from_slice(signed_headers.as_bytes());
    canonical_request.push(b'\n');
    canonical_request.extend_from_slice(digest.as_bytes());

    // The string to sign: the algorithm, the signing instant, the credential scope with its key
    // id dropped, and the hash of the canonical request.
    let scoped: Vec<&str> = scope.split('/').skip(1).collect();
    let string_to_sign = format!(
        "{SIGV4_ALGORITHM}\n{stamp}\n{}\n{}",
        scoped.join("/"),
        sha256_hex(&canonical_request)
    );
    let key = aws_sigv4::sign::v4::generate_signing_key(
        &signed.credential.secret_access_key,
        now,
        REGION,
        SIGNING_NAME,
    );
    let computed = aws_sigv4::sign::v4::calculate_signature(key, string_to_sign.as_bytes());
    let signature = match signed.forged {
        false => computed,
        // A value of the right shape its signer never computed: one hex digit changed.
        true => {
            let mut digits: Vec<char> = computed.chars().collect();
            let middle = digits.len() / 2;
            digits[middle] = if digits[middle] == '0' { '1' } else { '0' };
            digits.into_iter().collect()
        }
    };

    // The request as it goes on the wire: every covered header but `host`, which the dispatch
    // carries itself, and the presentation this row's credential travels in.
    let uri = match signed.presentation {
        Presentation::Header => format!("https://{SERVICE_HOST}{}", signed.path),
        Presentation::Presigned => format!(
            "https://{SERVICE_HOST}{}?{canonical_query}&X-Amz-Signature={signature}",
            signed.path
        ),
    };
    let mut builder = http::Request::builder()
        .method(signed.method)
        .uri(uri)
        .header("host", SERVICE_HOST)
        .header("content-type", "application/xml");
    if signed.presentation == Presentation::Header {
        builder = builder.header(
            "authorization",
            format!(
                "{SIGV4_ALGORITHM} Credential={scope}, SignedHeaders={signed_headers}, \
                 Signature={signature}"
            ),
        );
    }
    for (name, value) in covered.iter().filter(|(name, _)| name != "host") {
        builder = builder.header(
            name.as_str(),
            http::HeaderValue::from_bytes(value).expect("the row must state a header value"),
        );
    }
    let request = builder
        .body(bytes::Bytes::copy_from_slice(signed.body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// Create one hosted zone with the account's own credential and answer the id it was given.
async fn given_zone(router: &MultiServiceRouter, account: &Credential, name: &str) -> String {
    let body = create_zone_body(name, "signed-header-bytes", "");
    let answer = send(
        router,
        &Signed {
            method: "POST",
            path: "/2013-04-01/hostedzone",
            signs: &[],
            body: body.as_bytes(),
            presentation: Presentation::Header,
            reading: Reading::Canonical,
            credential: account.clone(),
            forged: false,
        },
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "setup: CreateHostedZone must be served, got {} with {}",
        answer.status, answer.body
    );
    let id = element(&answer.body, "Id").expect("the created zone names its id");
    id.rsplit('/')
        .next()
        .expect("a zone id has a last segment")
        .to_string()
}

/// What one row owes.
#[derive(Clone, Debug)]
enum Owed {
    /// Served, reporting this element of the zone document.
    Served(&'static str),
    /// Refused 403 with this class and AWS's fixed sentence for it.
    Refused(&'static str),
}

/// One row of the table below: the case, the method and path addressed, the headers the request
/// signs, the body it sends, the presentation its credential travels in, the reading its signer
/// took, the credential it signs with, whether its signature value is its signer's, and what it
/// owes.
type Row<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Vec<(&'a str, Vec<u8>)>,
    Vec<u8>,
    Presentation,
    Reading,
    Credential,
    bool,
    Owed,
);

/// RULE: a correctly signed request is served whatever bytes its signed header values carry —
/// only the white space around and inside a value is folded, every other byte is signed as the
/// request sent it, and either SigV4 presentation carries the credential; a signature over any
/// other reading of those values, a forged signature and a credential this emulator never
/// issued are refused.
///
/// The rows differ along what the rule generalises over: what the signed value carries (plain
/// ASCII, ISO-8859-1 octets, bytes outside UTF-8, UTF-8 of a character outside ASCII, an
/// interior tab, a run of spaces, leading and trailing space), how many such headers travel at
/// once, which PRESENTATION the credential travels in, the OPERATION and method addressed (a
/// zone read, its `rrset` sub-resource, a create with a body), and — for the boundary — which
/// reading the signature was taken over, whether the signature value is its signer's, and
/// whether the credential is one this emulator issued.
#[tokio::test]
async fn a_signed_request_is_verified_against_the_bytes_its_headers_sent() {
    let (router, account) = authenticating_emulator();
    let zone = given_zone(&router, &account, "signed-bytes.example.com.").await;
    let zone_read = format!("/2013-04-01/hostedzone/{zone}");
    let record_listing = format!("/2013-04-01/hostedzone/{zone}/rrset");

    let rows: Vec<Row<'_>> = vec![
        (
            "a signed header of plain text",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", b"plain ascii".to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            "a signed value written in iso-8859-1",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            "a signed value of bytes outside utf-8",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", NON_TEXT.to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            "a signed value of utf-8 outside ascii",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", "café".as_bytes().to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            "an interior tab, which the fold does change",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", b"left\tright".to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            "a run of spaces and iso-8859-1 octets at once",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", b"  caf\xe9   noir  ".to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            "three such headers at once, beside one of text",
            "GET",
            zone_read.as_str(),
            vec![
                ("x-sim-note", ISO_8859_1_TEXT.to_vec()),
                ("x-sim-raw", NON_TEXT.to_vec()),
                ("x-sim-text", b"plain ascii".to_vec()),
            ],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            // Another operation of the same URI space: the rule is the endpoint's, not one
            // read's.
            "such a value on the record-set listing",
            "GET",
            record_listing.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("ResourceRecordSets"),
        ),
        (
            // A write, whose signature also covers the hash of its body.
            "such a value on a create, which signs a body",
            "POST",
            "/2013-04-01/hostedzone",
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            create_zone_body("signed-bytes-create.example.com.", "signed-bytes-create", "")
                .into_bytes(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("CallerReference"),
        ),
        (
            // The other presentation SigV4 has, carrying the same value.
            "such a value on a presigned read",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Presigned,
            Reading::Canonical,
            account.clone(),
            false,
            Owed::Served("Name"),
        ),
        (
            // The boundary: the same request, signed over the value's bytes re-encoded as the
            // text they spell, which is not the string this request's signature is taken of.
            "a signature over the value's bytes read as text",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::AsText,
            account.clone(),
            false,
            Owed::Refused(SIGNATURE_MISMATCH_CODE),
        ),
        (
            "a presigned signature over the value read as text",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Presigned,
            Reading::AsText,
            account.clone(),
            false,
            Owed::Refused(SIGNATURE_MISMATCH_CODE),
        ),
        (
            "a signature value its signer never computed",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            account.clone(),
            true,
            Owed::Refused(SIGNATURE_MISMATCH_CODE),
        ),
        (
            "such a value signed with a key this emulator never issued",
            "GET",
            zone_read.as_str(),
            vec![("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            Vec::new(),
            Presentation::Header,
            Reading::Canonical,
            Credential {
                access_key_id: NEVER_ISSUED_KEY_ID.to_string(),
                secret_access_key: account.secret_access_key.clone(),
            },
            false,
            Owed::Refused(UNRESOLVED_CREDENTIAL_CODE),
        ),
    ];

    for (case, method, path, signs, body, presentation, reading, credential, forged, owed) in rows {
        let answer = send(
            &router,
            &Signed {
                method,
                path,
                signs: &signs,
                body: &body,
                presentation,
                reading,
                credential,
                forged,
            },
        )
        .await;
        match owed {
            Owed::Served(reported) => {
                assert!(
                    answer.status == 200 || answer.status == 201,
                    "case {case:?}: a correctly signed request must be served, got {} with {}",
                    answer.status,
                    answer.body
                );
                assert!(
                    answer.body.contains(&format!("<{reported}")),
                    "case {case:?}: expected the served document to report {reported}, got {}",
                    answer.body
                );
            }
            Owed::Refused(code) => {
                assert_eq!(
                    answer.status, 403,
                    "case {case:?}: an authentication failure is HTTP 403, got {} with {}",
                    answer.status, answer.body
                );
                let answered = element(&answer.body, "Code").unwrap_or_default();
                assert_eq!(
                    answered, code,
                    "case {case:?}: expected the envelope to state {code}, got {}",
                    answer.body
                );
                assert!(
                    !answer.body.contains("<GetHostedZoneResponse"),
                    "case {case:?}: a refused request must carry no zone document, got {}",
                    answer.body
                );
            }
        }
    }
    // The sentence the signature class carries is the tree's own, so a refusal of the class
    // under test is worded exactly as every other one is.
    let refused = send(
        &router,
        &Signed {
            method: "GET",
            path: zone_read.as_str(),
            signs: &[("x-sim-note", ISO_8859_1_TEXT.to_vec())],
            body: &[],
            presentation: Presentation::Header,
            reading: Reading::AsText,
            credential: account.clone(),
            forged: false,
        },
    )
    .await;
    assert_eq!(
        element(&refused.body, "Message").unwrap_or_default(),
        SIGNATURE_MISMATCH_MESSAGE,
        "a signature refusal states AWS's own wording, got {}",
        refused.body
    );
}

/// RULE, pinned against a canonical request written out BY HAND rather than built by this
/// suite's own reader of the rule: the string a signature of such a request is taken over is the
/// method, the canonical URI, the canonical query, one `<name>:<value>` line per signed header
/// with the value's white space folded and its other bytes as sent, the signed-header list and
/// the payload hash — so a request signed over exactly that literal is served.
///
/// This is what keeps the table above from passing on a fold both sides got wrong: the value
/// travels with leading, trailing and interior white space around ISO-8859-1 octets, and the
/// canonical request below states the one folded form of it, byte for byte.
#[tokio::test]
async fn a_signature_over_a_canonical_request_written_by_hand_is_served() {
    let (router, account) = authenticating_emulator();
    let zone = given_zone(&router, &account, "canonical-by-hand.example.com.").await;
    let path = format!("/2013-04-01/hostedzone/{zone}");
    let now = SystemTime::now();
    let stamp = amz_stamp(now);
    let scope = format!(
        "{}/{}/{REGION}/{SIGNING_NAME}/aws4_request",
        account.access_key_id,
        &stamp[..8]
    );
    // The value as the request SENDS it, and the one folded form the canonical request states.
    let sent: &[u8] = b"  caf\xe9 \t  noir  ";
    let folded: &[u8] = b"caf\xe9 noir";

    // The canonical request, written out: the six lines SigV4 fixes, as bytes.
    let mut canonical_request: Vec<u8> = Vec::new();
    canonical_request.extend_from_slice(b"GET\n");
    canonical_request.extend_from_slice(path.as_bytes());
    canonical_request.extend_from_slice(b"\n\nhost:");
    canonical_request.extend_from_slice(SERVICE_HOST.as_bytes());
    canonical_request.extend_from_slice(b"\nx-amz-date:");
    canonical_request.extend_from_slice(stamp.as_bytes());
    canonical_request.extend_from_slice(b"\nx-sim-note:");
    canonical_request.extend_from_slice(folded);
    canonical_request.extend_from_slice(b"\n\nhost;x-amz-date;x-sim-note\n");
    canonical_request.extend_from_slice(sha256_hex(b"").as_bytes());

    let scoped: Vec<&str> = scope.split('/').skip(1).collect();
    let string_to_sign = format!(
        "{SIGV4_ALGORITHM}\n{stamp}\n{}\n{}",
        scoped.join("/"),
        sha256_hex(&canonical_request)
    );
    let key = aws_sigv4::sign::v4::generate_signing_key(
        &account.secret_access_key,
        now,
        REGION,
        SIGNING_NAME,
    );
    let signature = aws_sigv4::sign::v4::calculate_signature(key, string_to_sign.as_bytes());

    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{SERVICE_HOST}{path}"))
        .header("host", SERVICE_HOST)
        .header("x-amz-date", stamp.as_str())
        .header(
            "x-sim-note",
            http::HeaderValue::from_bytes(sent).expect("the value must build a header"),
        )
        .header(
            "authorization",
            format!(
                "{SIGV4_ALGORITHM} Credential={scope}, \
                 SignedHeaders=host;x-amz-date;x-sim-note, Signature={signature}"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "a request signed over the canonical request SigV4 fixes must be served, got {status} \
         with {body}"
    );
    assert!(
        body.contains("<Name"),
        "expected the served zone document, got {body}"
    );
}

/// RULE: the verdict this endpoint takes about one request's signature belongs to THAT request
/// only — a request whose signature verifies over the bytes it sent is served, and one whose
/// signature does not is refused, however many of each are being served at once.
///
/// Driven on a MULTI-THREADED runtime with the requests dispatched concurrently, because the
/// seams that state how a request is authenticated are handed no request and read the verdict
/// the dispatch recorded: a verdict that could be read by another request would show here as a
/// refusal served or a served request refused. The rows alternate between the two answers so no
/// run is all of one kind.
#[test]
fn concurrent_requests_each_get_their_own_verdict() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("the test runtime must build");
    runtime.block_on(async {
        let (router, account) = authenticating_emulator();
        let zone = given_zone(&router, &account, "concurrent-verdicts.example.com.").await;
        let zone_read = format!("/2013-04-01/hostedzone/{zone}");
        let router = std::sync::Arc::new(router);
        // 24 requests at once, alternating between one that verifies over the bytes it sent and
        // one whose signature was taken over another reading of the same value.
        let mut running = Vec::new();
        for index in 0..24usize {
            let router = std::sync::Arc::clone(&router);
            let credential = account.clone();
            let path = zone_read.clone();
            let verifies = index % 2 == 0;
            running.push(tokio::spawn(async move {
                let answer = send(
                    &router,
                    &Signed {
                        method: "GET",
                        path: path.as_str(),
                        signs: &[("x-sim-note", ISO_8859_1_TEXT.to_vec())],
                        body: &[],
                        presentation: Presentation::Header,
                        reading: match verifies {
                            true => Reading::Canonical,
                            false => Reading::AsText,
                        },
                        credential,
                        forged: false,
                    },
                )
                .await;
                (index, verifies, answer.status, answer.body)
            }));
        }
        for running in running {
            let (index, verifies, status, body) = running.await.expect("the dispatch must finish");
            let expected = match verifies {
                true => 200,
                false => 403,
            };
            assert_eq!(
                status, expected,
                "case {index} (signature verifies over the bytes it sent == {verifies}): \
                 expected {expected}, got {status} with {body}"
            );
            if !verifies {
                assert!(
                    !body.contains("<GetHostedZoneResponse"),
                    "case {index}: a refused request must carry no zone document, got {body}"
                );
            }
        }
    });
}
