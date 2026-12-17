// SPDX-License-Identifier: CC0-1.0

//! WHICH archive an object sits in, as the refusal that bars the call states it.
//!
//! The rule under test: **a call S3 bars because of the STATE one object's bytes are in is
//! refused with `InvalidObjectState` (HTTP 403, the status that shape itself carries), and the
//! refusal names that object's storage class in the `<StorageClass>` member the shape declares
//! for exactly that — read from the object the state belongs to, which for a copy is the
//! SOURCE. The sentence of such a refusal states the condition and names no class, so the
//! member is the whole of what tells the caller which archive to restore from, and therefore
//! which `RestoreObject` parameters — or whether a restore is possible at all.**
//!
//! Source of the member: `smithy_query(query="shape",shape="InvalidObjectState")` reports
//! `StorageClass` (targeting the `StorageClass` enum) and `AccessTier` (targeting
//! `IntelligentTieringAccessTier`), with the documentation "object is archived and
//! inaccessible until restored … before you can retrieve the object you must first restore a
//! copy using RestoreObject. Otherwise, this operation returns an `InvalidObjectState` error".
//!
//! The rows differ along what the rule generalises over: the CLASS the object is stored in
//! (both of the two archived classes, and three classes that are not archived), and the CALL
//! the class bars (a read, a copy, a part copy, and the restore of an object that has nothing
//! to restore) — the four operations of this service whose refusal is about an object's
//! storage class. The member is asserted to be the class the write actually named rather than
//! any one recorded value.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The code every refusal in this suite carries, and the status the shape itself declares
/// (`smithy_query(query="shape",shape="InvalidObjectState")` reports `httpError: 403`).
const INVALID_OBJECT_STATE: &str = "InvalidObjectState";
/// See [`INVALID_OBJECT_STATE`].
const INVALID_OBJECT_STATE_STATUS: u16 = 403;

/// The element the class travels in, as the error shape declares the member.
const STORAGE_CLASS_ELEMENT: &str = "StorageClass";

/// The header a write names the class it asks for in (`PutObjectRequest$StorageClass` is
/// `@httpHeader("x-amz-storage-class")`).
const STORAGE_CLASS_HEADER: &str = "x-amz-storage-class";

/// The classes whose objects are ARCHIVED, so a read or a copy of one is barred until a copy
/// has been restored: "the storage class of the object can't be `GLACIER` or `DEEP_ARCHIVE`
/// unless you first restore a copy of the object"
/// (`smithy_query(query="doc",shape="CopyObjectRequest",member="StorageClass")`). Both are
/// values of the `StorageClass` enum (`smithy_query(query="shape",shape="StorageClass")`).
const ARCHIVED_CLASSES: [&str; 2] = ["GLACIER", "DEEP_ARCHIVE"];

/// Classes a general purpose bucket hosts whose objects are NOT archived, so a `RestoreObject`
/// of one has nothing to restore — three values of the same enum, including the instant
/// retrieval class whose name reads like an archive one and is not.
const LIVE_CLASSES: [&str; 3] = ["STANDARD", "STANDARD_IA", "GLACIER_IR"];

/// The bytes every object in this suite is written with.
const BODY: &[u8] = b"archived-object-state\n";

/// An object written at `key` of `bucket` in `storage_class`.
async fn object_in(router: &MultiServiceRouter, bucket: &str, key: &str, storage_class: &str) {
    let written = put_object(
        router,
        bucket,
        key,
        BODY,
        &[(STORAGE_CLASS_HEADER, storage_class)],
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {storage_class:?}: the object {bucket}/{key} must be written first, got {} with \
         body {:?}",
        written.status,
        text(&written)
    );
}

/// `PUT /<bucket>/<key>` carrying `x-amz-copy-source` — `CopyObject`.
async fn copy_object(
    router: &MultiServiceRouter,
    destination_bucket: &str,
    destination_key: &str,
    copy_source: &str,
) -> Answer {
    send_bytes(
        router,
        "PUT",
        &format!("/{destination_bucket}/{destination_key}"),
        &[("x-amz-copy-source", copy_source)],
        b"",
    )
    .await
}

/// The `UploadId` a `POST /<bucket>/<key>?uploads` minted — `CreateMultipartUpload`.
async fn multipart_upload_id(router: &MultiServiceRouter, bucket: &str, key: &str) -> String {
    let initiated = send(router, "POST", &format!("/{bucket}/{key}?uploads"), &[], "").await;
    assert_eq!(
        initiated.status, 200,
        "the upload at {bucket}/{key} must be initiated first, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );
    initiated.element("UploadId").unwrap_or_else(|| {
        panic!(
            "an initiated upload must report its id, got body {:?}",
            text(&initiated)
        )
    })
}

/// `PUT /<bucket>/<key>?partNumber=1&uploadId=<id>` carrying `x-amz-copy-source` —
/// `UploadPartCopy`.
async fn upload_part_copy(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    upload_id: &str,
    copy_source: &str,
) -> Answer {
    send_bytes(
        router,
        "PUT",
        &format!("/{bucket}/{key}?partNumber=1&uploadId={upload_id}"),
        &[("x-amz-copy-source", copy_source)],
        b"",
    )
    .await
}

/// `POST /<bucket>/<key>?restore` — `RestoreObject`, asking for a one-day copy.
async fn restore_object(router: &MultiServiceRouter, bucket: &str, key: &str) -> Answer {
    send(
        router,
        "POST",
        &format!("/{bucket}/{key}?restore"),
        &[],
        "<RestoreRequest xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Days>1</Days>\
         </RestoreRequest>",
    )
    .await
}

/// Assert that `answer` is the `InvalidObjectState` refusal, naming `storage_class`.
fn names_the_class(case: &str, answer: &Answer, storage_class: &str) {
    assert_eq!(
        answer.status, INVALID_OBJECT_STATE_STATUS,
        "case {case:?}: expected HTTP {INVALID_OBJECT_STATE_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_OBJECT_STATE,
        "case {case:?}: expected the {INVALID_OBJECT_STATE} code, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.element(STORAGE_CLASS_ELEMENT).as_deref(),
        Some(storage_class),
        "case {case:?}: the refusal must name the class the object is stored in, got {:?} in \
         body {:?}",
        answer.element(STORAGE_CLASS_ELEMENT),
        text(answer)
    );
}

#[tokio::test]
async fn a_call_barred_by_an_object_state_names_that_object_storage_class() {
    let router = router();
    let source_bucket = "archived-state-source";
    let destination_bucket = "archived-state-destination";
    bucket(&router, source_bucket).await;
    bucket(&router, destination_bucket).await;

    for storage_class in ARCHIVED_CLASSES {
        let key = format!("{}.bin", storage_class.to_ascii_lowercase());
        object_in(&router, source_bucket, &key, storage_class).await;

        // The READ of the archived object.
        let case = format!("GetObject of a {storage_class} object");
        let read = get_object(&router, source_bucket, &key, "", &[]).await;
        names_the_class(&case, &read, storage_class);

        // The COPY whose SOURCE is that object: the class that bars the call is the source's,
        // not the one the destination would be written in.
        let case = format!("CopyObject from a {storage_class} source");
        let copied = copy_object(
            &router,
            destination_bucket,
            &format!("copies/{key}"),
            &format!("{source_bucket}/{key}"),
        )
        .await;
        names_the_class(&case, &copied, storage_class);

        // And the PART copy from the same source, which reads the same bytes.
        let case = format!("UploadPartCopy from a {storage_class} source");
        let upload_key = format!("parts/{key}");
        let upload_id = multipart_upload_id(&router, destination_bucket, &upload_key).await;
        let part = upload_part_copy(
            &router,
            destination_bucket,
            &upload_key,
            &upload_id,
            &format!("{source_bucket}/{key}"),
        )
        .await;
        names_the_class(&case, &part, storage_class);
    }

    // The same member on the refusal of the opposite state: an object in a class that holds
    // nothing to restore. The class is the whole of what says why, so the refusal names it.
    for storage_class in LIVE_CLASSES {
        let key = format!("live-{}.bin", storage_class.to_ascii_lowercase());
        object_in(&router, source_bucket, &key, storage_class).await;

        let case = format!("RestoreObject of a {storage_class} object");
        let refused = restore_object(&router, source_bucket, &key).await;
        names_the_class(&case, &refused, storage_class);

        // And a read of such an object is served, so what the rows above refuse is the STATE
        // of the bytes rather than the call.
        let served = get_object(&router, source_bucket, &key, "", &[]).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: a read of an object that is not archived must be served, got {} \
             with body {:?}",
            served.status,
            text(&served)
        );
        assert_eq!(
            served.body.as_ref(),
            BODY,
            "case {case:?}: expected the stored bytes, got {:?}",
            text(&served)
        );
    }
}
