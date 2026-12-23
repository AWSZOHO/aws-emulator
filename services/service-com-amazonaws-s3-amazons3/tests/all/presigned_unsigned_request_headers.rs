// SPDX-License-Identifier: CC0-1.0

//! Which headers a PRESIGNED request's signature covers, and what Amazon S3 answers a request
//! that carries a header it does not.
//!
//! A presigned URL names the headers its signature covers in `X-Amz-SignedHeaders`, and a URL
//! built for a browser names only `host` — the one header a browser lets a page choose. The
//! rules under test, each asserted over a SET of requests rather than over one call:
//!
//! 1. A header the signed-header list does NOT name is a header the signature says nothing
//!    about, and Amazon S3 serves the request: the ordinary fields a browser, a proxy or an
//!    HTTP client adds for itself (`Referer`, `User-Agent`, `Accept`, `Accept-Language`,
//!    `Accept-Encoding`, `Cache-Control`) are not part of the canonical request and cannot
//!    change what it hashes to. Without that, every browser upload through a presigned URL
//!    fails. (A request stating an `Origin` of another site is refused by this emulator's own
//!    front door before any service sees it, which is a property of the emulator rather than
//!    of S3, so no row here states one.)
//! 2. One class of unsigned header is refused instead: an `x-amz-` header, which ASKS the
//!    write for something (metadata, a storage class, an ACL, an encryption) that the
//!    signature then covers nothing of. Such a request is refused `403` `AccessDenied` with
//!    AWS's sentence for that condition and the `<HeadersNotSigned>` element naming the
//!    offending header — the only place the refusal says WHICH header to sign or drop.
//! 3. A TAMPERED signature is still refused, and refused as a SIGNATURE: `SignatureDoesNotMatch`
//!    and not a statement about the access key, which does resolve. The two codes mean opposite
//!    things to a client — one says the credential is dead, the other that the request was
//!    altered — so a request whose signature was changed must not be reported as an unknown
//!    key.
//!
//! Every assertion drives a real HTTP request through a router with request authentication ON,
//! as the emulator runs it, so what is pinned is the wire behaviour a browser sees.

use std::time::{Duration, SystemTime};

use super::bucket_lifecycle::Answer;
use super::signature_refusal_wording::{Emulator, REGIONAL_ENDPOINT_HOST};

/// The Region every URL here is signed for, and the signing name S3 verifies under.
const REGION: &str = "us-east-1";
const SIGNING_NAME: &str = "s3";

/// That endpoint as a URL, which is what the presigner is handed.
const ENDPOINT: &str = "https://s3.us-east-1.amazonaws.com";

/// The bucket every row of this suite addresses.
const BUCKET: &str = "presigned-browser-headers";

/// The bytes every presigned upload here carries.
const BODY: &[u8] = b"browser-upload-payload";

/// How long each URL is valid for — generous, so no row can turn on how fast the host runs.
const WINDOW: Duration = Duration::from_secs(900);

/// The code and sentence AWS refuses an unsigned `x-amz-` header with.
const UNSIGNED_HEADERS_CODE: &str = "AccessDenied";
/// See [`UNSIGNED_HEADERS_CODE`].
const UNSIGNED_HEADERS_MESSAGE: &str =
    "There were headers present in the request which were not signed";

/// The code AWS refuses a signature that does not verify under a credential that DOES resolve
/// with, and the sentence that code carries.
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";
/// See [`SIGNATURE_MISMATCH_CODE`].
const SIGNATURE_MISMATCH_MESSAGE: &str =
    "The request signature we calculated does not match the signature you provided. Check your \
     key and signing method.";

/// Stage one fixture call, unsigned: the bucket the uploads below land in.
async fn staged(emulator: &Emulator, method: &str, uri: &str) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/20260101/{REGION}/{SIGNING_NAME}/aws4_request, \
         SignedHeaders=host, Signature=not-verified",
        emulator.access_key_id
    );
    emulator
        .send_body(
            method,
            uri,
            &[("authorization".to_string(), authorization)],
            b"",
        )
        .await
}

/// The presigned URL for a `PUT` of `key`, signed for `host` only — the URL a page is handed,
/// whose `X-Amz-SignedHeaders` names nothing a browser cannot set.
///
/// Signed through the emulator's OWN presigner, so what this suite drives is a URL a client's
/// signer and this emulator both compute the same signature for.
fn presigned_put(emulator: &Emulator, key: &str) -> String {
    let path = format!("/{BUCKET}/{key}");
    let target = emulator_server::request_authentication::PresignTarget {
        endpoint: ENDPOINT,
        method: "PUT",
        signing_name: SIGNING_NAME,
        region: REGION,
        path: &path,
        query: &[],
        headers: &[],
    };
    emulator_server::request_authentication::presign_url(
        &target,
        &emulator.access_key_id,
        &emulator.secret_access_key,
        SystemTime::now(),
        WINDOW.as_secs(),
    )
    .expect("the target must be signable")
}

/// Send one presigned `PUT` with `headers` beside the `host` the URL was signed for.
async fn put_with(emulator: &Emulator, url: &str, headers: &[(&str, &str)]) -> Answer {
    let carried: Vec<(String, String)> = headers
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    emulator
        .fetch(REGIONAL_ENDPOINT_HOST, "PUT", url, &carried, BODY)
        .await
}

/// The first `<name>` element of a refusal document, when it carries one.
fn element(body: &[u8], name: &str) -> Option<String> {
    let body = String::from_utf8_lossy(body).into_owned();
    body.split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(text, _)| text.to_string())
}

#[tokio::test]
async fn a_presigned_upload_is_served_whatever_unsigned_browser_headers_it_carries() {
    let mut emulator = Emulator::new();
    emulator.enforce_signatures(false);
    let created = staged(&emulator, "PUT", &format!("/{BUCKET}")).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    emulator.enforce_signatures(true);

    // The rows differ along WHICH unsigned fields the request adds and how many: one field, a
    // field naming the page's own origin, the whole set a browser sends, and none at all —
    // every one of them outside the `host` the URL signed.
    let rows: [(&str, &[(&str, &str)]); 6] = [
        ("no header beside the signed host", &[]),
        (
            "the page that linked the upload",
            &[("referer", "https://example.test/upload")],
        ),
        (
            "the client's own name",
            &[("user-agent", "Mozilla/5.0 (X11; Linux x86_64)")],
        ),
        (
            "what the client will accept back",
            &[("accept", "*/*"), ("accept-language", "en-GB,en;q=0.9")],
        ),
        (
            "the whole set a browser sends",
            &[
                ("referer", "https://example.test/upload"),
                ("user-agent", "Mozilla/5.0 (X11; Linux x86_64)"),
                ("accept", "*/*"),
                ("accept-language", "en-GB,en;q=0.9"),
                ("accept-encoding", "gzip, deflate, br"),
                ("cache-control", "no-cache"),
            ],
        ),
        (
            "a field a proxy adds on the way",
            &[
                ("via", "1.1 proxy.example.test"),
                ("x-forwarded-for", "203.0.113.7"),
            ],
        ),
    ];

    for (index, (case, headers)) in rows.into_iter().enumerate() {
        let key = format!("uploads/row-{index}.bin");
        let url = presigned_put(&emulator, &key);
        let answered = put_with(&emulator, &url, headers).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: an unsigned header the signature says nothing about must not \
             change the answer, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );

        // And the object really landed, read back through the implemented reader.
        emulator.enforce_signatures(false);
        let read = staged(&emulator, "GET", &format!("/{BUCKET}/{key}")).await;
        emulator.enforce_signatures(true);
        assert_eq!(
            read.status, 200,
            "case {case:?}: the upload must be readable back, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.body.as_ref(),
            BODY,
            "case {case:?}: the stored bytes must be the ones the upload carried, got {:?}",
            String::from_utf8_lossy(&read.body)
        );
    }
}

#[tokio::test]
async fn an_unsigned_amz_header_is_refused_naming_the_header_it_rejected() {
    let mut emulator = Emulator::new();
    emulator.enforce_signatures(false);
    let created = staged(&emulator, "PUT", &format!("/{BUCKET}-amz")).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    emulator.enforce_signatures(true);

    // The rows differ along WHICH `x-amz-` header the request added — each one asking the
    // write for something the signature would otherwise not cover: user metadata, the storage
    // class, a canned ACL, an encryption method, and a redirect the object would answer with.
    // Each is a member the model binds on `PutObject`
    // (`smithy_query(query="operation",operation="PutObject")` reports `Metadata`
    // `{httpPrefixHeaders: "x-amz-meta-"}`, `StorageClass`
    // `{httpHeader: "x-amz-storage-class"}`, `ACL` `{httpHeader: "x-amz-acl"}`,
    // `ServerSideEncryption` `{httpHeader: "x-amz-server-side-encryption"}` and
    // `WebsiteRedirectLocation` `{httpHeader: "x-amz-website-redirect-location"}`).
    let rows: [(&str, &str, &str); 5] = [
        ("a metadata field", "x-amz-meta-note", "added in flight"),
        ("the storage class", "x-amz-storage-class", "GLACIER"),
        ("a canned ACL", "x-amz-acl", "public-read"),
        (
            "an encryption method",
            "x-amz-server-side-encryption",
            "AES256",
        ),
        (
            "a redirect the object would answer",
            "x-amz-website-redirect-location",
            "/elsewhere",
        ),
    ];

    for (index, (case, header, value)) in rows.into_iter().enumerate() {
        let key = format!("refused/row-{index}.bin");
        let url = presigned_put(&emulator, &key);
        // The offending header beside fields the signature equally does not cover, so what
        // decides the refusal is the `x-amz-` class and not the presence of unsigned headers.
        let answered = put_with(
            &emulator,
            &url,
            &[("user-agent", "Mozilla/5.0"), (header, value)],
        )
        .await;
        assert_eq!(
            answered.status, 403,
            "case {case:?}: expected HTTP 403, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            element(&answered.body, "Code").as_deref(),
            Some(UNSIGNED_HEADERS_CODE),
            "case {case:?}: expected the {UNSIGNED_HEADERS_CODE:?} code, got body {:?}",
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            element(&answered.body, "Message").as_deref(),
            Some(UNSIGNED_HEADERS_MESSAGE),
            "case {case:?}: expected AWS's sentence for that condition, got body {:?}",
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            element(&answered.body, "HeadersNotSigned").as_deref(),
            Some(header),
            "case {case:?}: expected the refusal to name {header:?}, got body {:?}",
            String::from_utf8_lossy(&answered.body)
        );

        // And nothing was stored: a refused upload leaves the key absent.
        emulator.enforce_signatures(false);
        let read = staged(&emulator, "GET", &format!("/{BUCKET}-amz/{key}")).await;
        emulator.enforce_signatures(true);
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused upload must store nothing, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

#[tokio::test]
async fn a_tampered_presigned_signature_is_refused_as_a_signature() {
    let mut emulator = Emulator::new();
    emulator.enforce_signatures(false);
    let created = staged(&emulator, "PUT", &format!("/{BUCKET}-tampered")).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    emulator.enforce_signatures(true);

    let url = presigned_put(&emulator, "tampered.bin");
    let (before, carried) = url
        .rsplit_once("X-Amz-Signature=")
        .expect("a presigned URL carries its signature last");

    // The rows differ along HOW the signature was altered — one character changed, the whole
    // value replaced by another well-formed one, and the value truncated — so what the rule is
    // asserted over is the comparison rather than one edit.
    let flipped = {
        let mut characters: Vec<char> = carried.chars().collect();
        characters[0] = match characters[0] {
            '0' => '1',
            _ => '0',
        };
        characters.into_iter().collect::<String>()
    };
    let rows: [(&str, String); 3] = [
        ("one character changed", flipped),
        (
            "another well-formed signature",
            "0".repeat(carried.len()),
        ),
        (
            "a truncated signature",
            carried[..carried.len() / 2].to_string(),
        ),
    ];

    for (case, signature) in rows {
        let tampered = format!("{before}X-Amz-Signature={signature}");
        let answered = put_with(&emulator, &tampered, &[("user-agent", "Mozilla/5.0")]).await;
        assert_eq!(
            answered.status, 403,
            "case {case:?}: expected HTTP 403, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            element(&answered.body, "Code").as_deref(),
            Some(SIGNATURE_MISMATCH_CODE),
            "case {case:?}: an altered signature is a refusal of the SIGNATURE, not of the \
             access key, got body {:?}",
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            element(&answered.body, "Message").as_deref(),
            Some(SIGNATURE_MISMATCH_MESSAGE),
            "case {case:?}: expected AWS's signature-mismatch sentence, got body {:?}",
            String::from_utf8_lossy(&answered.body)
        );
    }
}
