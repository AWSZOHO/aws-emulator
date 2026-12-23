// SPDX-License-Identifier: CC0-1.0

//! Object keys made only of path SEPARATORS, which address an OBJECT and never the bucket.
//!
//! RULE: in path style, everything below the bucket segment IS the object's key — "a sequence
//! of Unicode characters whose UTF-8 encoding is at most 1,024 bytes long"
//! (`smithy_query(query="doc",shape="ObjectKey")`), `/` among them — so a request whose key is
//! nothing but slashes addresses the object of that name and never the bucket-level operation
//! bound to the same method and the bare path. A write of such a key stores it, a read of it
//! answers its bytes, a metadata read of an absent one is a missing KEY, and a delete of one
//! deletes the object and leaves the bucket and everything else in it exactly as it was.
//!
//! The rows differ along what the rule generalises over: how many separators the key is made
//! of, and whether anything is stored under it — the two things that decide which operation the
//! request would otherwise fall back to.

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "separator-only-keys";

/// A "folder" object stored beside the slash-only keys, so a delete that reached the BUCKET
/// rather than the object would be refused for a bucket that is not empty — and so the suite
/// can show it survived.
const FOLDER_KEY: &str = "folder/";

/// The bytes every object here holds.
const BODY: &[u8] = b"separator-only-subject";

/// `GET /<bucket>?list-type=2` — what the bucket really holds after each row, which is what
/// makes "the bucket is untouched" more than a claim.
async fn listed_keys(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let listing = send_bytes(router, "GET", &format!("/{BUCKET}?list-type=2"), &[], b"").await;
    assert_eq!(
        listing.status, 200,
        "the listing must be served, got {} with body {:?}",
        listing.status,
        text(&listing)
    );
    listing.elements("Key")
}

/// One request against the key `path` spells, under the bucket.
async fn call(
    router: &smithy_server_runtime::MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> Answer {
    send_bytes(router, method, &format!("/{BUCKET}{path}"), &[], body).await
}

#[tokio::test]
async fn a_key_made_only_of_separators_addresses_an_object_and_not_the_bucket() {
    let router = router();
    bucket(&router, BUCKET).await;
    let folder = call(&router, "PUT", &format!("/{FOLDER_KEY}"), BODY).await;
    assert_eq!(
        folder.status, 200,
        "the folder object must be stored first, got {} with body {:?}",
        folder.status,
        text(&folder)
    );

    // (case, the path below the bucket, the key it addresses)
    let rows: [(&str, &str, &str); 3] = [
        ("one separator", "//", "/"),
        ("two separators", "///", "//"),
        ("three separators", "////", "///"),
    ];

    for (case, path, key) in rows {
        // A metadata read of a key nothing is stored under is a MISSING KEY — not a served
        // answer about the bucket, which is what a request resolved to `HeadBucket` would be.
        let absent = call(&router, "HEAD", path, b"").await;
        assert_eq!(
            absent.status, 404,
            "case {case:?}: a metadata read of an absent slash-only key must be refused, got {} \
             with headers {:?}",
            absent.status,
            absent.headers
        );
        assert_eq!(
            absent.header("x-amz-bucket-arn"),
            None,
            "case {case:?}: the answer must say nothing about the BUCKET, got {:?}",
            absent.header("x-amz-bucket-arn")
        );

        // The write, and the round trip through the readers.
        let written = call(&router, "PUT", path, BODY).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
        let head = call(&router, "HEAD", path, b"").await;
        assert_eq!(
            head.status, 200,
            "case {case:?}: the stored key must be readable back, got {} with headers {:?}",
            head.status,
            head.headers
        );
        let read = call(&router, "GET", path, b"").await;
        assert_eq!(
            read.body.as_ref(),
            BODY,
            "case {case:?}: the read must serve the bytes the write carried, got {:?}",
            text(&read)
        );
        let keys = listed_keys(&router).await;
        assert!(
            keys.contains(&key.to_string()),
            "case {case:?}: the listing must report the key {key:?}, got {keys:?}"
        );

        // And the delete reaches the OBJECT: the key goes, the bucket and the folder stay.
        let deleted = call(&router, "DELETE", path, b"").await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: the delete must be served, got {} with body {:?}",
            deleted.status,
            text(&deleted)
        );
        let keys = listed_keys(&router).await;
        assert_eq!(
            keys,
            vec![FOLDER_KEY.to_string()],
            "case {case:?}: the delete must leave the bucket holding only the folder, got {keys:?}"
        );
        let still_there = send_bytes(&router, "HEAD", &format!("/{BUCKET}"), &[], b"").await;
        assert_eq!(
            still_there.status, 200,
            "case {case:?}: the bucket itself must be untouched, got {}",
            still_there.status
        );
    }

    // A delete of a slash-only key the bucket does not hold is the delete of an absent OBJECT,
    // which S3 answers as done — never the delete of the bucket, which would be refused for a
    // bucket that is not empty.
    let again = call(&router, "DELETE", "//", b"").await;
    assert_eq!(
        again.status, 204,
        "case \"a delete of an absent slash-only key\": expected HTTP 204, got {} with body {:?}",
        again.status,
        text(&again)
    );
    let keys = listed_keys(&router).await;
    assert_eq!(
        keys,
        vec![FOLDER_KEY.to_string()],
        "case \"a delete of an absent slash-only key\": the bucket must still hold its folder, \
         got {keys:?}"
    );
}
