// SPDX-License-Identifier: CC0-1.0

//! Assembling a LARGE object out of repeated server-side part copies: the documented way to
//! grow, move or re-key an object without the bytes travelling through the client.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle, object and multipart suites in this crate already own), so what is
//! pinned is the wire behaviour a client doing this sees: the status and the `CopyPartResult`
//! of each copy, the completion, and what the assembled object then reports and serves.
//!
//! The rule under test, asserted over a SET of inputs rather than one request:
//!
//! > `UploadPartCopy` "uploads a part by copying data from an existing object as data source"
//! > — the bytes never traverse the client and the copy holds the SOURCE's own bytes, so a
//! > part copy of bytes this emulator already holds costs it no storage at all. It is
//! > therefore answered HTTP 200 with a `CopyPartResult` carrying the part's entity tag
//! > however many parts of one upload copy the same bytes, and the upload completes into an
//! > object whose reported size is the parts' sizes summed — a size far past anything the
//! > memory those shared bytes occupy.
//!
//! Its sources: `UploadPartCopy` models no error at all and answers HTTP 200 with a
//! `CopyPartResult` httpPayload
//! (`smithy_query(query="operation",operation="UploadPartCopy")` reports `errors: []`); "to
//! copy an object greater than 5 GB, you must use the multipart upload Upload Part - Copy
//! (UploadPartCopy) API" (`CopyObject`'s own documentation), which is what makes repeated part
//! copies the way such an object is built; and "upon receiving this request, Amazon S3
//! concatenates all the parts in ascending order by part number to create a new object"
//! (`CompleteMultipartUpload`'s own documentation), which is what the assembled size is.
//!
//! The rows differ along what the rule generalises over: how many parts one upload is
//! assembled from, whether each part copies the whole source or a RANGE of it, how large the
//! source is, and whether a part number is written once or copied over again. Each row is its
//! own test, so a row is judged on what IT wrote. Every row assembles past
//! [`MAX_RETAINED_BYTES_TOTAL`] — the ceiling on the memory this emulator's whole object store
//! holds — because that is the figure a copy that shared nothing would have to be refused at.

use service_com_amazonaws_s3_amazons3::state::{
    MAX_RETAINED_BYTES_TOTAL, MIN_MULTIPART_PART_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::multipart_part_copy::upload_part_copy;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_partial_reads::seeded_payload;

/// How many bytes the source object a row copies from carries.
///
/// The published fewest bytes a part of a completed upload may carry ("Part size: 5 MiB to 5
/// GiB. There is no minimum size limit on the last part of your multipart upload", Amazon S3
/// User Guide, *Amazon S3 multipart upload limits*), times eight — so a row copying the whole
/// source records parts well above that floor, and a row copying a RANGE of it still has 5 MiB
/// to take.
const SOURCE_BYTES: usize = 8 * MIN_MULTIPART_PART_BYTES;

/// Which bytes of the source one row's part copies name.
#[derive(Debug, Clone, Copy)]
enum Copied {
    /// The whole source object, named by no `x-amz-copy-source-range` at all.
    Whole,
    /// The first `bytes` of it, named as the inclusive zero-based offsets
    /// `x-amz-copy-source-range` takes.
    Range(usize),
}

impl Copied {
    /// How many bytes of the source each part holds.
    fn len(self) -> usize {
        match self {
            Self::Whole => SOURCE_BYTES,
            Self::Range(bytes) => bytes,
        }
    }

    /// The headers a copy of these bytes carries beside `x-amz-copy-source`.
    fn range_header(self) -> Option<String> {
        match self {
            Self::Whole => None,
            Self::Range(bytes) => Some(format!("bytes=0-{}", bytes - 1)),
        }
    }
}

/// One row: the case, which bytes each part copies, how many parts the upload is assembled
/// from, and how many times each part number is copied into (a number copied again overwrites
/// what it held — "if you upload a new part using the same part number that was used with a
/// previous part, the previously uploaded part is overwritten", `UploadPart`'s own
/// documentation).
struct Row {
    case: &'static str,
    copied: Copied,
    parts: i32,
    writes_per_part: usize,
}

/// The upload one row's part copies are made against, and which source bytes each of them
/// names — the whole of what a copy request needs beside its part number.
struct Target<'a> {
    case: &'static str,
    router: &'a MultiServiceRouter,
    name: &'a str,
    key: &'a str,
    upload_id: &'a str,
    source: &'a str,
    copied: Copied,
}

/// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>&x-id=UploadPartCopy` of the target's
/// bytes into `part_number`, asserted served — answering the entity tag the `CopyPartResult`
/// reported for the part.
async fn copy_part(target: &Target<'_>, part_number: i32) -> String {
    let case = target.case;
    let range = target.copied.range_header();
    let headers: Vec<(&str, &str)> = match range.as_deref() {
        Some(value) => vec![("x-amz-copy-source-range", value)],
        None => Vec::new(),
    };
    let copied_part = upload_part_copy(
        target.router,
        target.name,
        target.key,
        target.upload_id,
        part_number,
        target.source,
        &headers,
    )
    .await;
    assert_eq!(
        copied_part.status,
        200,
        "case {case:?}: the copy into part {part_number} must be served, got {} with body {:?}",
        copied_part.status,
        text(&copied_part)
    );
    let etag = copied_part
        .element("ETag")
        .unwrap_or_else(|| panic!(
            "case {case:?}: the copy into part {part_number} must report a CopyPartResult ETag, \
             got body {:?}",
            text(&copied_part)
        ));
    assert!(
        !etag.is_empty(),
        "case {case:?}: the copy into part {part_number} must report a non-empty entity tag, \
         got {etag:?}"
    );
    etag
}

/// `POST /<bucket>/<key>?uploadId=<id>` — `CompleteMultipartUpload`, naming `parts` as
/// `(number, etag)` in ascending order.
async fn complete(
    router: &MultiServiceRouter,
    name: &str,
    key: &str,
    upload_id: &str,
    parts: &[(i32, String)],
) -> Answer {
    let elements: String = parts
        .iter()
        .map(|(number, etag)| {
            format!("<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag></Part>")
        })
        .collect();
    send(
        router,
        "POST",
        &format!("/{name}/{key}?uploadId={upload_id}"),
        &[],
        &format!("<CompleteMultipartUpload>{elements}</CompleteMultipartUpload>"),
    )
    .await
}

#[tokio::test]
async fn whole_object_part_copies_assemble_past_the_stores_own_ceiling() {
    assembles_past_the_ceiling(Row {
        case: "whole-object copies of a 40 MiB source",
        copied: Copied::Whole,
        parts: 28,
        writes_per_part: 1,
    })
    .await;
}

#[tokio::test]
async fn smallest_part_ranged_copies_assemble_past_the_stores_own_ceiling() {
    assembles_past_the_ceiling(Row {
        case: "smallest-part ranged copies of the same source",
        copied: Copied::Range(MIN_MULTIPART_PART_BYTES),
        parts: 220,
        writes_per_part: 1,
    })
    .await;
}

#[tokio::test]
async fn part_copies_written_over_again_assemble_past_the_stores_own_ceiling() {
    assembles_past_the_ceiling(Row {
        case: "whole-object copies written twice into each part number",
        copied: Copied::Whole,
        parts: 28,
        writes_per_part: 2,
    })
    .await;
}

/// One row of the table, driven end to end: the source stored, the upload initiated, every
/// part copied, the upload completed, and the assembled object's size and bytes read back.
///
/// Enough parts, per row, that what the assembled object REPORTS is past the ceiling on the
/// memory the whole store holds: a copy that duplicated the bytes it copies could not be
/// served that far, and a copy that shares them costs the store the source and nothing else.
async fn assembles_past_the_ceiling(row: Row) {
    let router = router();
    let name = "part-copy-assembly";
    bucket(&router, name).await;

    // The one object whose bytes every part of the row's upload is a copy of. Its own arrival
    // is the only memory the assembled object's bytes cost this process.
    let source_key = "sources/chunk.bin";
    let source = seeded_payload(0x4321_1234, SOURCE_BYTES);
    let stored = put_object(&router, name, source_key, &source, &[]).await;
    assert_eq!(
        stored.status,
        200,
        "case {:?}: the source object must be stored first, got {} with body {:?}",
        row.case,
        stored.status,
        text(&stored)
    );

    let key = "assembled/giant.bin";
    let initiated = send(&router, "POST", &format!("/{name}/{key}?uploads"), &[], "").await;
    assert_eq!(
        initiated.status,
        200,
        "case {:?}: the upload must be initiated, got {} with body {:?}",
        row.case,
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");

    let copy_source = format!("/{name}/{source_key}");
    let target = Target {
        case: row.case,
        router: &router,
        name,
        key,
        upload_id: &upload_id,
        source: &copy_source,
        copied: row.copied,
    };
    let mut named: Vec<(i32, String)> = Vec::new();
    for part_number in 1..=row.parts {
        let mut etag = String::new();
        for _ in 0..row.writes_per_part {
            etag = copy_part(&target, part_number).await;
        }
        named.push((part_number, etag));
    }

    // The assembly is past the ceiling on what the store's memory holds, which is the point of
    // the row: the bytes are the source's, held once.
    let assembled = row.copied.len() * row.parts as usize;
    assert!(
        assembled > MAX_RETAINED_BYTES_TOTAL,
        "case {:?}: the row must assemble more than the {MAX_RETAINED_BYTES_TOTAL} bytes the \
         store's own memory ceiling admits, got {assembled}",
        row.case
    );

    let completed = complete(&router, name, key, &upload_id, &named).await;
    assert_eq!(
        completed.status,
        200,
        "case {:?}: the completion of {} copied parts must be served, got {} with body {:?}",
        row.case,
        named.len(),
        completed.status,
        text(&completed)
    );

    // What the object REPORTS is the parts' sizes summed, read back through `HeadObject`.
    let head = super::multipart_completion_part_list_schema::head_object(&router, name, key).await;
    assert_eq!(
        head.status,
        200,
        "case {:?}: the assembled object must be there to read, got {}",
        row.case,
        head.status
    );
    assert_eq!(
        head.header("content-length"),
        Some(assembled.to_string()),
        "case {:?}: the assembled object must report {assembled} bytes, got {:?}",
        row.case,
        head.header("content-length")
    );

    // And the bytes it serves are the source's, at the offset the part order puts them: a
    // ranged read of the LAST part's first bytes answers the source's own first bytes, so the
    // assembly really concatenated the copies rather than reporting a size for bytes nothing
    // holds.
    let last_part_first_byte = row.copied.len() * (row.parts as usize - 1);
    let probe = 16;
    let read = get_object(
        &router,
        name,
        key,
        "",
        &[(
            "range",
            &format!(
                "bytes={last_part_first_byte}-{}",
                last_part_first_byte + probe - 1
            ),
        )],
    )
    .await;
    assert_eq!(
        read.status,
        206,
        "case {:?}: a ranged read inside the assembled object must be served, got {} with body \
         {:?}",
        row.case,
        read.status,
        text(&read)
    );
    assert_eq!(
        read.body.as_ref(),
        &source[..probe],
        "case {:?}: the last part's first bytes must be the source's own first bytes",
        row.case
    );
}
