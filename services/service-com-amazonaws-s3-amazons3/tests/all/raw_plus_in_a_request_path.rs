// SPDX-License-Identifier: CC0-1.0

//! A RAW `+` in a request path, which Amazon S3 reads as the SPACE it stands for.
//!
//! RULE: a `+` that arrives UNESCAPED in a request target's path is a space — in the object key
//! the request addresses, and in the canonical URI the request's signature is taken over, since
//! S3 does not normalize a request's URI path and signs it as sent. A `+` the client ESCAPED
//! (`%2B`) is an escape like any other, so a key that really carries a plus round-trips only
//! when the path spells it that way. Two consequences a client sees:
//!
//! * the key a write lands on, and the key a read, a listing and a refusal name, carry the space;
//! * a signature computed over any other spelling of the same path is the signature of some
//!   other request, so such a request is refused `403` `SignatureDoesNotMatch` — a path cannot be
//!   altered between the signer and the service without invalidating the signature.
//!
//! The rows of the first table differ along WHERE the plus sits in the key and along whether it
//! arrived raw or escaped; the rows of the second along the spelling the signature was computed
//! over, the one served among them.

use std::time::SystemTime;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};
use super::signature_refusal_wording::{
    amz_date_at, credential_scope, Emulator, REGIONAL_ENDPOINT_HOST, SIGV4_ALGORITHM,
};

/// The Region the credential scope names, and the signing name S3 verifies under.
const REGION: &str = "us-east-1";
/// See [`REGION`].
const SIGNING_NAME: &str = "s3";

/// The header a request declares the digest of its payload in.
const CONTENT_SHA256: &str = "x-amz-content-sha256";

/// The code and sentence AWS answers a signature taken over another string than the canonical
/// request of the request it arrived on.
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";

/// The bucket each table addresses.
const KEY_BUCKET: &str = "raw-plus-keys";
const SIGNED_BUCKET: &str = "raw-plus-signed";

/// The bytes every write here carries.
const BODY: &[u8] = b"raw-plus-subject";

/// The signed-header list every hand-signed request below names: the host it was addressed to,
/// the digest it declares and the instant it signs.
const SIGNED_HEADERS: &str = "host;x-amz-content-sha256;x-amz-date";

/// The hex SHA-256 of `bytes`, which is how SigV4 writes every digest it carries.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

#[tokio::test]
async fn a_raw_plus_in_a_path_is_the_space_it_stands_for() {
    let router = router();
    bucket(&router, KEY_BUCKET).await;

    // (case, the path below the bucket, the key it addresses)
    let rows: [(&str, &str, &str); 6] = [
        ("a raw plus between two names", "a+b.txt", "a b.txt"),
        ("an escaped plus between them", "a%2Bb.txt", "a+b.txt"),
        ("a raw plus inside a prefix", "reports/q1+2026/data.bin", "reports/q1 2026/data.bin"),
        (
            "an escaped plus inside that prefix",
            "reports/q1%2B2026/data.bin",
            "reports/q1+2026/data.bin",
        ),
        ("several raw pluses", "a+b+c.txt", "a b c.txt"),
        ("an encoded space, which is that same space", "a%20b.txt", "a b.txt"),
    ];

    for (case, path, key) in rows {
        let written = send_bytes(
            &router,
            "PUT",
            &format!("/{KEY_BUCKET}/{path}"),
            &[],
            BODY,
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
        let listed = send_bytes(
            &router,
            "GET",
            &format!("/{KEY_BUCKET}?list-type=2"),
            &[],
            b"",
        )
        .await;
        assert!(
            listed.elements("Key").contains(&key.to_string()),
            "case {case:?}: the write must land on the key {key:?}, got {:?}",
            listed.elements("Key")
        );
        // And a refusal about an ABSENT key of the same spelling names that same key, so the
        // address is read one way wherever it is read.
        let absent = send_bytes(
            &router,
            "GET",
            &format!("/{KEY_BUCKET}-none/{path}"),
            &[],
            b"",
        )
        .await;
        assert_eq!(
            absent.status, 404,
            "case {case:?}: a read of a bucket there is none of must be refused, got {}",
            absent.status
        );
    }
}

/// Send one hand-signed `PUT` whose wire path is `wire_path` and whose canonical request names
/// `canonical_path`, which is what the signature was taken over.
async fn signed_put(emulator: &Emulator, wire_path: &str, canonical_path: &str) -> Answer {
    let now = SystemTime::now();
    let amz_date = amz_date_at(now);
    let scope = credential_scope(&emulator.access_key_id, &amz_date);
    let digest = sha256_hex(BODY);
    let signed_headers = SIGNED_HEADERS;
    let canonical_request = format!(
        "PUT\n{canonical_path}\n\nhost:{REGIONAL_ENDPOINT_HOST}\n{CONTENT_SHA256}:{digest}\n\
         x-amz-date:{amz_date}\n\n{signed_headers}\n{digest}"
    );
    let scoped: Vec<&str> = scope.split('/').skip(1).collect();
    let string_to_sign = format!(
        "{SIGV4_ALGORITHM}\n{amz_date}\n{}\n{}",
        scoped.join("/"),
        sha256_hex(canonical_request.as_bytes())
    );
    let key = aws_sigv4::sign::v4::generate_signing_key(
        &emulator.secret_access_key,
        now,
        REGION,
        SIGNING_NAME,
    );
    let signature = aws_sigv4::sign::v4::calculate_signature(key, string_to_sign.as_bytes());
    let headers = vec![
        (
            "authorization".to_string(),
            format!(
                "{SIGV4_ALGORITHM} Credential={scope}, SignedHeaders={signed_headers}, \
                 Signature={signature}"
            ),
        ),
        (CONTENT_SHA256.to_string(), digest),
        ("x-amz-date".to_string(), amz_date),
    ];
    emulator
        .fetch(
            REGIONAL_ENDPOINT_HOST,
            "PUT",
            &format!("https://{REGIONAL_ENDPOINT_HOST}{wire_path}"),
            &headers,
            BODY,
        )
        .await
}

/// One request sent with no signature to verify, for the fixture calls that are not what any
/// row is about: the credential scope is what routes the request and names the Region.
async fn staged(emulator: &Emulator, method: &str, uri: &str) -> Answer {
    let authorization = format!(
        "{SIGV4_ALGORITHM} Credential={}/20260101/{REGION}/{SIGNING_NAME}/aws4_request, \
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

#[tokio::test]
async fn a_signature_covers_the_path_as_sent_with_its_raw_plus_read_as_a_space() {
    let mut emulator = Emulator::new();
    emulator.enforce_signatures(false);
    let created = staged(&emulator, "PUT", &format!("/{SIGNED_BUCKET}")).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    emulator.enforce_signatures(true);

    // Every row sends the SAME wire path and differs only in the spelling its signature was
    // taken over: the plus escaped, the plus left raw, and the space the raw plus stands for —
    // which is the one canonical request a signature of this request can be taken over.
    let wire_path = format!("/{SIGNED_BUCKET}/a+b.txt");
    let rows: [(&str, String, u16); 3] = [
        (
            "signed with the plus escaped",
            format!("/{SIGNED_BUCKET}/a%2Bb.txt"),
            403,
        ),
        (
            "signed with the plus left raw",
            format!("/{SIGNED_BUCKET}/a+b.txt"),
            403,
        ),
        (
            "signed with the space the raw plus stands for",
            format!("/{SIGNED_BUCKET}/a%20b.txt"),
            200,
        ),
    ];

    for (case, canonical_path, status) in rows {
        let answered = signed_put(&emulator, &wire_path, &canonical_path).await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {} with body {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        if status == 403 {
            let body = String::from_utf8_lossy(&answered.body).into_owned();
            assert!(
                body.contains(&format!("<Code>{SIGNATURE_MISMATCH_CODE}</Code>")),
                "case {case:?}: a signature over another path is a refusal of the SIGNATURE, got \
                 body {body:?}"
            );
        }
    }

    // What the served row stored: the key with the space, read back through the listing.
    emulator.enforce_signatures(false);
    let listed = staged(&emulator, "GET", &format!("/{SIGNED_BUCKET}?list-type=2")).await;
    let body = String::from_utf8_lossy(&listed.body).into_owned();
    assert!(
        body.contains("<Key>a b.txt</Key>"),
        "the served upload must have landed on the key with the space, got body {body:?}"
    );
}
