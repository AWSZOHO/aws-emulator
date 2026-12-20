// SPDX-License-Identifier: CC0-1.0

//! What a PART of a multipart upload may ask for, and what a PAGE of a finished object's parts
//! reports.
//!
//! The encryption a part is written under is the one the upload's INITIATION chose ("the
//! encryption configuration is specified by the CreateMultipartUpload request"), so neither
//! `UploadPart` nor `UploadPartCopy` binds any of the four server-side-encryption headers a
//! write names its configuration in — the model carries `ServerSideEncryption` on their OUTPUT
//! alone (`smithy_query(query="operation",operation="UploadPart,UploadPartCopy")`). A part write
//! that CARRIES one asks the service to encrypt something it is not choosing the encryption of,
//! and S3 refuses it for the header: 400 `InvalidArgument` stating that the header is not
//! supported for this operation, with the `<ArgumentName>` / `<ArgumentValue>` pair naming the
//! header and echoing the value as sent — the same refusal a READ of an object carrying one
//! earns.
//!
//! A page of the parts a finished object was assembled from reports where the listing stands:
//! "this element specifies the last part in the list, as well as the value to use for the
//! PartNumberMarker request parameter in a subsequent request"
//! (`GetObjectAttributesParts$NextPartNumberMarker`). A page that listed NO part has no such
//! part, so nothing resumes after it and the marker is `0`, the position a listing of the
//! collection starts from — never the position the page began at, which would send a client
//! that read it back to the page it already holds.
//!
//! The rows generalise over WHICH encryption header a part write carries, WHICH of the two part
//! writes carries it, and — for the page — the bound and the marker the read states.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::multipart_part_checksums::digest;
use super::multipart_part_copy::upload_part_copy;
use super::multipart_upload_completion::{
    checksummed_completion_payload, complete, initiate, upload_part, NamedPart,
};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// Every header a WRITE names the S3-managed encryption of the object it stores from, in the
/// order S3's own documentation lists them — none of which a part write binds — each with a
/// value that header really carries.
const WRITE_ONLY_ENCRYPTION_HEADERS: [(&str, &str); 4] = [
    ("x-amz-server-side-encryption", "AES256"),
    (
        "x-amz-server-side-encryption-aws-kms-key-id",
        "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000",
    ),
    ("x-amz-server-side-encryption-context", "e30="),
    (
        "x-amz-server-side-encryption-bucket-key-enabled",
        "true",
    ),
];

/// The code S3 answers such a header with, and the sentence it carries for it.
const INVALID_ARGUMENT_CODE: &str = "InvalidArgument";

/// The smallest a part of a multipart upload may be, except the last ("Part size: 5 MiB to
/// 5 GiB", Amazon S3 User Guide, *Multipart upload limits*).
const MIN_MULTIPART_PART_BYTES: usize = 5 * 1024 * 1024;

/// One row of the page table: the case, the pagination headers the read states, and the
/// `PartNumberMarker`, `NextPartNumberMarker` and `IsTruncated` the container must report.
type PageRow<'a> = (
    &'a str,
    &'a [(&'a str, &'a str)],
    &'a str,
    &'a str,
    &'a str,
);

/// The sentence naming `header`, which is the one thing about the refusal that varies.
fn unsupported_header_message(header: &str) -> String {
    format!("{header} header is not supported for this operation.")
}

#[tokio::test]
async fn a_part_write_may_not_name_the_encryption_of_the_object_it_writes_into() {
    let router = router();
    let name = "part-write-encryption-headers";
    bucket(&router, name).await;
    let source = "sources/held.txt";
    let stored = put_object(&router, name, source, b"the source bytes", &[]).await;
    assert_eq!(
        stored.status, 200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    for (header, value) in WRITE_ONLY_ENCRYPTION_HEADERS {
        let key = "uploads/part.bin";
        let upload_id = initiate(&router, name, key).await;

        // (the operation, the answer it gave) — both part writes are judged by the one rule.
        let uploaded = send_bytes(
            &router,
            "PUT",
            &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
            &[(header, value)],
            b"the part bytes",
        )
        .await;
        let copied = upload_part_copy(
            &router,
            name,
            key,
            &upload_id,
            2,
            &format!("{name}/{source}"),
            &[(header, value)],
        )
        .await;

        for (operation, answer) in [("UploadPart", uploaded), ("UploadPartCopy", copied)] {
            let case = format!("{header}/{operation}");
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with body {:?}",
                answer.status,
                text(&answer)
            );
            assert_eq!(
                answer.error_code(),
                INVALID_ARGUMENT_CODE,
                "case {case:?}: expected the code {INVALID_ARGUMENT_CODE}, got {:?} in body {:?}",
                answer.error_code(),
                text(&answer)
            );
            assert_eq!(
                answer.error_message(),
                unsupported_header_message(header),
                "case {case:?}: expected the sentence naming the header, got {:?}",
                answer.error_message()
            );
            assert_eq!(
                answer.element("ArgumentName").as_deref(),
                Some(header),
                "case {case:?}: the refusal must name the header, got {:?} in body {:?}",
                answer.element("ArgumentName"),
                text(&answer)
            );
            assert_eq!(
                answer.element("ArgumentValue").as_deref(),
                Some(value),
                "case {case:?}: the refusal must echo the value as sent, got {:?} in body {:?}",
                answer.element("ArgumentValue"),
                text(&answer)
            );
        }
    }

    // And a part write carrying NONE of them is served, so every row above was refused for the
    // header it carried rather than for being a part write at all.
    let key = "uploads/served.bin";
    let upload_id = initiate(&router, name, key).await;
    let served = send_bytes(
        &router,
        "PUT",
        &format!("/{name}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        b"the part bytes",
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case \"a part write naming no encryption\": expected HTTP 200, got {} with body {:?}",
        served.status,
        text(&served)
    );
    let copied = upload_part_copy(
        &router,
        name,
        key,
        &upload_id,
        2,
        &format!("{name}/{source}"),
        &[],
    )
    .await;
    assert_eq!(
        copied.status, 200,
        "case \"a part copy naming no encryption\": expected HTTP 200, got {} with body {:?}",
        copied.status,
        text(&copied)
    );
}

#[tokio::test]
async fn a_page_of_an_object_s_parts_states_where_the_listing_stands() {
    let router = router();
    let name = "object-parts-page-markers";
    bucket(&router, name).await;
    let key = "assembled/object.bin";

    // A two-part upload under a checksum algorithm, so each part carries a checksum of its own
    // and the page reports the parts themselves. Every part but the last carries at least the
    // published minimum ("Part size: 5 MiB to 5 GiB. There is no minimum size limit on the last
    // part of your multipart upload").
    let upload_id = super::multipart_part_checksums::initiate(
        &router,
        name,
        key,
        &[("x-amz-checksum-algorithm", "SHA256")],
    )
    .await;
    let bodies: [Vec<u8>; 2] = [
        vec![b'p'; MIN_MULTIPART_PART_BYTES],
        b"the tail of it".to_vec(),
    ];
    let mut named: Vec<NamedPart> = Vec::new();
    for (index, body) in bodies.iter().enumerate() {
        let number = i32::try_from(index + 1).expect("a part number fits an integer");
        let etag = upload_part(&router, name, key, &upload_id, number, body).await;
        named.push((
            number,
            etag,
            Some((String::from("ChecksumSHA256"), digest("SHA256", body))),
        ));
    }
    let completed = complete(
        &router,
        name,
        key,
        &upload_id,
        &checksummed_completion_payload(&named),
        &[],
    )
    .await;
    assert_eq!(
        completed.status, 200,
        "the upload must complete first, got {} with body {:?}",
        completed.status,
        text(&completed)
    );

    // (case, the pagination headers the read states, the markers and truncation it must report)
    // — the rows differ along the BOUND the read sets and the POSITION it begins at.
    let rows: [PageRow<'_>; 4] = [
        (
            "a page carrying every part",
            &[],
            "0",
            "2",
            "false",
        ),
        (
            "a page bounded to the first part",
            &[("x-amz-max-parts", "1")],
            "0",
            "1",
            "true",
        ),
        (
            "a page beginning after the first part",
            &[("x-amz-part-number-marker", "1")],
            "1",
            "2",
            "false",
        ),
        (
            // Nothing is above the object's last part, so this page lists none and there is
            // nothing for a next read to resume after.
            "a page beginning after the last part",
            &[("x-amz-part-number-marker", "2")],
            "2",
            "0",
            "false",
        ),
    ];

    for (case, headers, marker, next_marker, truncated) in rows {
        let read = read_object_parts(&router, name, key, headers).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read must be served, got {} with body {:?}",
            read.status,
            text(&read)
        );
        for (element, expected) in [
            ("PartNumberMarker", marker),
            ("NextPartNumberMarker", next_marker),
            ("IsTruncated", truncated),
        ] {
            assert_eq!(
                read.element(element).as_deref(),
                Some(expected),
                "case {case:?}: expected {element} {expected:?}, got {:?} in body {:?}",
                read.element(element),
                text(&read)
            );
        }
        assert_eq!(
            read.element("PartsCount").as_deref(),
            Some("2"),
            "case {case:?}: every page states how many parts the object has, got {:?}",
            read.element("PartsCount")
        );
    }

    // A bound that is no count at all states no maximum: the read is served and the container
    // states the bound it was given back.
    for bound in ["-1", "0"] {
        let read = read_object_parts(&router, name, key, &[("x-amz-max-parts", bound)]).await;
        assert_eq!(
            read.status, 200,
            "case \"a bound of {bound}\": the read must be served, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.element("MaxParts").as_deref(),
            Some(bound),
            "case \"a bound of {bound}\": the container states the bound it was given, got {:?} \
             in body {:?}",
            read.element("MaxParts"),
            text(&read)
        );
    }
}

/// `GET /<bucket>/<key>?attributes` asking for `ObjectParts` alone, with the pagination headers
/// a row states.
async fn read_object_parts(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let mut all: Vec<(&str, &str)> = vec![("x-amz-object-attributes", "ObjectParts")];
    all.extend_from_slice(headers);
    send_bytes(
        router,
        "GET",
        &format!("/{name}/{key}?attributes"),
        &all,
        b"",
    )
    .await
}
