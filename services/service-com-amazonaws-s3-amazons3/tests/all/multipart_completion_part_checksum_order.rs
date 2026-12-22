// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH of the things a `CompleteMultipartUpload`'s parts list gets
//! wrong S3 answers for, when it gets several wrong at once.
//!
//! Every assertion drives a real HTTP request through the router (the harness and the
//! completion helpers are the ones [`super::bucket_lifecycle`] and
//! [`super::multipart_upload_completion`] already own), so what is pinned is the wire
//! behaviour — status, error code, the error document's sentence and members, and what the
//! bucket holds afterwards — rather than any handler's internals.
//!
//! The rule under test, the same one every write of this service judges its request headers by
//! (`crate::service::object_write`'s header states it), applied to the `Checksum*` members a
//! completion states for ONE part: each value is read for its SHAPE first — a value that is not
//! Base64 of the width the algorithm's digest has cannot be the digest of anything, and a part
//! stating several states more than the one checksum a part carries — then COMPARED against the
//! bytes that part holds, and only after both does the composition's own requirement that every
//! part of a composed upload state its checksum answer. The `x-amz-checksum-type` the request
//! carries is judged the same way: a value the member does not publish is a header the request
//! could not state, answered before anything is assembled.
//!
//! The rows differ along what the rule generalises over: WHICH of the three a part gets wrong
//! (an unreadable value, several values, a well-formed value under another algorithm), and each
//! is driven against a list that ALSO leaves out the checksum the composed upload requires, so
//! what the row pins is which of the two is answered. The last two rows are the controls: the
//! composition requirement still answers for a list that gets nothing else wrong, and a list
//! stating the digest the part really has completes.
//!
//! One rule beyond the checksums, stated here because it is the same order: everything the
//! request DOCUMENT states about its parts is judged before what those parts COME TO, so a
//! list that both left a part's checksum out and names a part under the published minimum part
//! size is answered for the checksum, and the same list with every checksum stated is answered
//! for the size.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::multipart_upload_completion::complete;
use super::object_and_tagging_roundtrip::{bucket, text};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "completion-part-checksum-bucket";

/// The bytes the one part of every upload in this suite holds.
const PART_BODY: &[u8] = b"the bytes one part of a composed upload holds";

/// The algorithm every upload in this suite is initiated under, so its object-level checksum
/// is COMPOSED of its parts' checksums and the completion owes one per part.
const ALGORITHM: &str = "CRC32";

/// The `CompletedPart` member that algorithm's digest arrives in.
const PART_ELEMENT: &str = "ChecksumCRC32";

/// The member a digest under ANOTHER algorithm arrives in, and the algorithm it names as the
/// `x-amz-checksum-*` headers spell it (lower case), which is how a refusal about it reads.
const OTHER_ELEMENT: &str = "ChecksumSHA1";
/// See [`OTHER_ELEMENT`].
const OTHER_ALGORITHM: &str = "sha1";

/// The sentence S3 refuses a part checksum that is no digest at all, or a part stating several
/// of them, with.
const INVALID_PART_CHECKSUM_MESSAGE: &str = "Invalid Base64 or multiple checksums present in request";

/// The sentence S3 refuses a `x-amz-checksum-type` whose value it cannot use with — the
/// checksum family's own wording, which names the header and nothing of the value.
const INVALID_CHECKSUM_TYPE_MESSAGE: &str = "Value for x-amz-checksum-type header is invalid.";

/// A value no `ChecksumType` publishes
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumType")` reports
/// `[COMPOSITE, FULL_OBJECT]`).
const UNPUBLISHED_CHECKSUM_TYPE: &str = "WHOLE_OBJECT";

/// A value that is not Base64 at all, so it is the digest of nothing.
const NOT_A_DIGEST: &str = "not base64 at all!";

/// A well-formed SHA1 digest value: the Base64 of 20 zero bytes (27 characters and a pad),
/// which is the digest of no non-empty payload — so it is readable AS a digest and is not this
/// part's.
fn well_formed_sha1_of_other_bytes() -> String {
    format!("{}=", "A".repeat(27))
}

/// The sentence S3 refuses a part digest that does not describe the part's bytes with.
fn mismatched_part_checksum_message(algorithm: &str, part_number: i32) -> String {
    format!("The {algorithm} you specified for part {part_number} did not match what we received.")
}

/// The sentence S3 refuses a composed upload's completion that left one part's checksum out
/// with.
fn missing_part_checksum_message(algorithm: &str, part_number: i32) -> String {
    format!(
        "The upload was created using a {} checksum. The complete request must include the \
         checksum for each part. It was missing for part {part_number} in the request.",
        algorithm.to_ascii_lowercase()
    )
}

/// One upload of this suite: the key it is initiated under, its id, the entity tag its one part
/// answered and the digest that part really has.
struct Staged {
    key: String,
    upload_id: String,
    etag: String,
    digest: String,
}

/// Initiate an upload under [`ALGORITHM`] at `key` and upload its one part.
async fn staged(router: &MultiServiceRouter, key: &str) -> Staged {
    let initiated = send(
        router,
        "POST",
        &format!("/{BUCKET}/{key}?uploads"),
        &[("x-amz-checksum-algorithm", ALGORITHM)],
        "",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "case {key:?}: the initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let uploaded = send_bytes(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}?partNumber=1&uploadId={upload_id}&x-id=UploadPart"),
        &[],
        PART_BODY,
    )
    .await;
    assert_eq!(
        uploaded.status,
        200,
        "case {key:?}: the part upload must answer HTTP 200, got {} with body {:?}",
        uploaded.status,
        text(&uploaded)
    );
    Staged {
        key: key.to_string(),
        upload_id,
        etag: uploaded
            .header("etag")
            .expect("a part upload must report an ETag header"),
        digest: uploaded
            .header("x-amz-checksum-crc32")
            .expect("a part of an upload initiated under CRC32 must report its digest"),
    }
}

/// The parts list naming part 1 by `etag` and carrying the `(element, value)` pairs given.
fn parts_list(etag: &str, checksums: &[(&str, String)]) -> String {
    let mut payload = format!("<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>{etag}</ETag>");
    for (element, value) in checksums {
        payload.push_str(&format!("<{element}>{value}</{element}>"));
    }
    payload.push_str("</Part></CompleteMultipartUpload>");
    payload
}

/// Assert the code, the status and the sentence `answer` carries, and that `key` holds no
/// object afterwards.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    answer: &Answer,
    code: &str,
    message: &str,
    key: &str,
) {
    let body = text(answer);
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {body:?}",
        answer.status
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?} in body {body:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
    let read = send(router, "HEAD", &format!("/{BUCKET}/{key}"), &[], "").await;
    assert_eq!(
        read.status, 404,
        "case {case:?}: a refused completion must store nothing, got {} for the read",
        read.status
    );
}

/// RULE: a part's stated digest is read for its SHAPE, then compared against the part's bytes,
/// and only then does the composed upload's own requirement that every part state its checksum
/// answer — so a list that gets two of them wrong is told about the earlier one.
#[tokio::test]
async fn a_parts_list_is_told_about_the_earlier_of_the_things_it_gets_wrong() {
    let router = router();
    bucket(&router, BUCKET).await;

    // A value that is no digest at all, on a list that also states nothing under the algorithm
    // the composition needs: the shape answers.
    let unreadable = staged(&router, "unreadable-digest.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &unreadable.key,
        &unreadable.upload_id,
        &parts_list(
            &unreadable.etag,
            &[(OTHER_ELEMENT, NOT_A_DIGEST.to_string())],
        ),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating a value that is no digest at all",
        &answered,
        "InvalidArgument",
        INVALID_PART_CHECKSUM_MESSAGE,
        &unreadable.key,
    )
    .await;
    assert_eq!(
        answered.element("ArgumentName").as_deref(),
        Some(OTHER_ELEMENT),
        "case \"a part stating a value that is no digest at all\": the document must name the \
         member at fault, got {:?}",
        answered.element("ArgumentName")
    );
    assert_eq!(
        answered.element("ArgumentValue").as_deref(),
        Some(NOT_A_DIGEST),
        "case \"a part stating a value that is no digest at all\": the document must echo the \
         value as sent, got {:?}",
        answered.element("ArgumentValue")
    );

    // SEVERAL digests for one part, both of them readable and one of them the part's own: a
    // part carries ONE checksum, so the pair is refused rather than either value judged.
    let several = staged(&router, "several-digests.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &several.key,
        &several.upload_id,
        &parts_list(
            &several.etag,
            &[
                (PART_ELEMENT, several.digest.clone()),
                (OTHER_ELEMENT, well_formed_sha1_of_other_bytes()),
            ],
        ),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating two digests",
        &answered,
        "InvalidArgument",
        INVALID_PART_CHECKSUM_MESSAGE,
        &several.key,
    )
    .await;

    // A well-formed digest under ANOTHER algorithm, and nothing under the one the composition
    // needs: the value IS a digest, so it is computed over the part and compared — and that
    // comparison answers rather than the checksum the list left out.
    let other = staged(&router, "other-algorithm.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &other.key,
        &other.upload_id,
        &parts_list(
            &other.etag,
            &[(OTHER_ELEMENT, well_formed_sha1_of_other_bytes())],
        ),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating a well-formed digest under another algorithm",
        &answered,
        "BadDigest",
        &mismatched_part_checksum_message(OTHER_ALGORITHM, 1),
        &other.key,
    )
    .await;

    // The control: a list that gets nothing else wrong and states no checksum for the part is
    // told about the one the composition needs.
    let missing = staged(&router, "missing-digest.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &missing.key,
        &missing.upload_id,
        &parts_list(&missing.etag, &[]),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a part stating no digest at all",
        &answered,
        "InvalidRequest",
        &missing_part_checksum_message(ALGORITHM, 1),
        &missing.key,
    )
    .await;
}

/// RULE: the `x-amz-checksum-type` a completion carries has to name a value the member
/// publishes, and a value it does not is answered before the upload is assembled.
#[tokio::test]
async fn a_checksum_type_outside_the_published_set_is_refused_and_assembles_nothing() {
    let router = router();
    bucket(&router, BUCKET).await;

    let staged = staged(&router, "unpublished-checksum-type.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &staged.key,
        &staged.upload_id,
        &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
        &[("x-amz-checksum-type", UNPUBLISHED_CHECKSUM_TYPE)],
    )
    .await;
    assert_refused(
        &router,
        "a completion naming a checksum type the member does not publish",
        &answered,
        "InvalidRequest",
        INVALID_CHECKSUM_TYPE_MESSAGE,
        &staged.key,
    )
    .await;
}

/// One part of a two-part upload: the entity tag it answered and the digest it really has.
struct StagedPart {
    etag: String,
    digest: String,
}

/// Initiate an upload under [`ALGORITHM`] at `key` and upload TWO parts to it, each a few
/// dozen bytes — so the first of them, which the list below does not end with, is under the
/// published minimum a part other than the last is held to.
async fn staged_two_parts(
    router: &MultiServiceRouter,
    key: &str,
) -> (String, Vec<StagedPart>) {
    let initiated = send(
        router,
        "POST",
        &format!("/{BUCKET}/{key}?uploads"),
        &[("x-amz-checksum-algorithm", ALGORITHM)],
        "",
    )
    .await;
    assert_eq!(
        initiated.status,
        200,
        "case {key:?}: the initiation must answer HTTP 200, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    let upload_id = initiated
        .element("UploadId")
        .expect("an initiation must report an UploadId");
    let mut parts = Vec::new();
    for number in 1..=2 {
        let uploaded = send_bytes(
            router,
            "PUT",
            &format!(
                "/{BUCKET}/{key}?partNumber={number}&uploadId={upload_id}&x-id=UploadPart"
            ),
            &[],
            PART_BODY,
        )
        .await;
        assert_eq!(
            uploaded.status,
            200,
            "case {key:?}: part {number} must answer HTTP 200, got {} with body {:?}",
            uploaded.status,
            text(&uploaded)
        );
        parts.push(StagedPart {
            etag: uploaded
                .header("etag")
                .expect("a part upload must report an ETag header"),
            digest: uploaded
                .header("x-amz-checksum-crc32")
                .expect("a part of an upload initiated under CRC32 must report its digest"),
        });
    }
    (upload_id, parts)
}

/// One part of a list this suite completes with: its number, the entity tag it answered and
/// the `(element, value)` checksum pairs the row states for it.
type ListedPart<'a> = (i32, &'a str, Vec<(&'a str, String)>);

/// The parts list naming each of `parts` in order, each with the `(element, value)` pairs the
/// row states for it.
fn multi_parts_list(parts: &[ListedPart<'_>]) -> String {
    let mut payload = String::from("<CompleteMultipartUpload>");
    for (number, etag, checksums) in parts {
        payload.push_str(&format!(
            "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag>"
        ));
        for (element, value) in checksums {
            payload.push_str(&format!("<{element}>{value}</{element}>"));
        }
        payload.push_str("</Part>");
    }
    payload.push_str("</CompleteMultipartUpload>");
    payload
}

/// The sentence S3 refuses a part other than the last one below the published minimum part
/// size with.
const ENTITY_TOO_SMALL_MESSAGE: &str = "Your proposed upload is smaller than the minimum allowed size";

/// RULE: what the request DOCUMENT states about its parts is judged before what those parts
/// COME TO — so a completion that both left a part's checksum out and names a part under the
/// published minimum part size is answered for the checksum it left out, and the same list
/// with every part's checksum stated is answered for the size.
#[tokio::test]
async fn a_list_that_left_a_checksum_out_is_told_that_before_a_part_under_the_floor() {
    let router = router();
    bucket(&router, BUCKET).await;

    // Both parts named, neither stating the checksum the composition needs: the first part is
    // also under the floor, and the checksum answers.
    let key = "missing-digest-and-small-part.txt";
    let (upload_id, parts) = staged_two_parts(&router, key).await;
    let answered = complete(
        &router,
        BUCKET,
        key,
        &upload_id,
        &multi_parts_list(&[
            (1, &parts[0].etag, Vec::new()),
            (2, &parts[1].etag, Vec::new()),
        ]),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a list leaving a checksum out and naming a part under the floor",
        &answered,
        "InvalidRequest",
        &missing_part_checksum_message(ALGORITHM, 1),
        key,
    )
    .await;

    // The control: the same list, with each part's own digest stated, is answered for the part
    // that is under the floor — so the row above is about the ORDER and not about the size
    // check having gone missing.
    let key = "small-part-with-digests.txt";
    let (upload_id, parts) = staged_two_parts(&router, key).await;
    let answered = complete(
        &router,
        BUCKET,
        key,
        &upload_id,
        &multi_parts_list(&[
            (1, &parts[0].etag, vec![(PART_ELEMENT, parts[0].digest.clone())]),
            (2, &parts[1].etag, vec![(PART_ELEMENT, parts[1].digest.clone())]),
        ]),
        &[],
    )
    .await;
    assert_refused(
        &router,
        "a list naming a part under the floor with every checksum stated",
        &answered,
        "EntityTooSmall",
        ENTITY_TOO_SMALL_MESSAGE,
        key,
    )
    .await;
}

/// RULE (the other side of it): a list stating the digest the part really has, under the
/// algorithm the upload was initiated with, completes — so every refusal above is about the
/// value and not about the member being there.
#[tokio::test]
async fn a_parts_list_stating_the_digest_the_part_really_has_completes() {
    let router = router();
    bucket(&router, BUCKET).await;

    let staged = staged(&router, "stated-correctly.txt").await;
    let answered = complete(
        &router,
        BUCKET,
        &staged.key,
        &staged.upload_id,
        &parts_list(&staged.etag, &[(PART_ELEMENT, staged.digest.clone())]),
        &[],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"a list stating the part's own digest\": expected the completion to be served, \
         got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    let read = send(&router, "HEAD", &format!("/{BUCKET}/{}", staged.key), &[], "").await;
    assert_eq!(
        read.status, 200,
        "case \"a list stating the part's own digest\": the object must be readable afterwards, \
         got {}",
        read.status
    );
}
