// SPDX-License-Identifier: CC0-1.0

//! `DeleteBucket` against the LISTINGS of the same bucket: whatever refuses the delete can
//! be found, and whatever can be found can be removed.
//!
//! The rule under test, asserted over a SET of bucket contents rather than one request:
//!
//! > A bucket is refused `BucketNotEmpty` (HTTP 409) only while it still holds something a
//! > listing of it ENUMERATES — a current object through `ListObjectsV2`, a version or a
//! > delete marker through `ListObjectVersions` — and a caller that deletes exactly what
//! > those listings report is then able to delete the bucket, which answers HTTP 204 with an
//! > empty body. The emptiness the delete judges and the key index the listings serve are
//! > one index: nothing may block the delete that no listing names, and nothing a listing
//! > names may survive the delete of its own key.
//!
//! Sources: "Deletes the S3 bucket. All objects (including all object versions and delete
//! markers) in the bucket must be deleted before the bucket itself can be deleted"
//! (`DeleteBucket`'s own documentation, which is also where the 204 comes from — `http
//! {method: DELETE, uri: /{Bucket}, code: 204}`, output `Unit`, no modelled errors);
//! "Returns some or all (up to 1,000) of the objects in a bucket with each request"
//! (`ListObjectsV2`); "Returns metadata about all versions of the objects in a bucket"
//! (`ListObjectVersions`). `BucketNotEmpty` and the 409 are the requirement — S3 documents
//! the code, the model carries no shape for it — so what is asserted of the refusal is the
//! code and the status, never a literal sentence.
//!
//! Why this is its own suite beside [`super::bucket_deletion_emptiness`], which pins WHICH
//! histories leave a bucket holding a version: this one pins that the client can always GET
//! THERE — that draining a bucket the documented way (list it, delete every key it reports,
//! delete the bucket) terminates, whatever is in it and whichever delete form the client
//! uses. A zero-byte object is an ordinary object of the bucket and is one of the rows,
//! because a marker key written by a service job is exactly the kind of blocker a teardown
//! has to be able to see and remove.
//!
//! Every assertion drives a real HTTP request through the router, with the harness
//! [`super::bucket_lifecycle`], [`super::object_and_tagging_roundtrip`],
//! [`super::object_storage`] and [`super::object_versioning`] already own.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{head_bucket, router};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_batch_deletion::delete_objects;
use super::object_storage::{delete_bucket, delete_object, list_objects_v2, listing_of};
use super::object_versioning::{
    delete_object as delete_version, list_object_versions, set_versioning, version_listing_of,
};

/// The bucket every case drives, on a store of its own.
const BUCKET: &str = "drained-through-its-listing";

/// How a case removes the keys its listing reported.
#[derive(Debug, Clone, Copy)]
enum Drain {
    /// One `DeleteObject` per key — what a client deleting as it pages does.
    OneByOne,
    /// One `DeleteObjects` naming every key — what a client batching a page does.
    OneBatch,
}

/// One row: what the bucket holds, as `(key, bytes)` pairs written in this order.
///
/// A zero-length body is an ordinary object: it is written, listed and deleted like any
/// other, which is why the rows carry such keys beside keys with content.
type Contents<'a> = &'a [(&'a str, &'a [u8])];

/// Every key a prefix-less `ListObjectsV2` of `bucket` reports, which must answer 200
/// because the bucket exists.
async fn enumerated_keys(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let listed = list_objects_v2(router, BUCKET, "").await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: a listing of a bucket that exists answers 200, got {} with body {:?}",
        listed.status,
        text(&listed)
    );
    let listing = listing_of(&listed);
    let keys = listing.keys();
    // "KeyCount is the number of keys returned with this request": the count a client
    // reads and the entries it reads are one answer, so a drain driven by either is the
    // same drain.
    assert_eq!(
        listing.field("KeyCount"),
        keys.len().to_string(),
        "case {case:?}: KeyCount must count the entries, got {:?} for {keys:?}",
        listing.field("KeyCount")
    );
    keys
}

/// Write `contents` into the bucket, asserting each write was taken — so a failing case
/// fails on the rule, not on its setup.
async fn fill(router: &MultiServiceRouter, case: &str, contents: Contents<'_>) {
    for (key, body) in contents {
        let written = put_object(router, BUCKET, key, body, &[]).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: the write of {key:?} ({} byte(s)) must be taken, got {} with body \
             {:?}",
            body.len(),
            written.status,
            text(&written)
        );
    }
}

/// Assert the bucket is refused as non-empty, with the code and status S3 answers that
/// refusal with, and that the refusal changed nothing: the keys are still there.
async fn refuses_while_it_holds(router: &MultiServiceRouter, case: &str, held: &[String]) {
    let refused = delete_bucket(router, BUCKET).await;
    assert_eq!(
        refused.status,
        409,
        "case {case:?}: a bucket still holding {held:?} must refuse the delete with 409, got \
         {} with body {:?}",
        refused.status,
        text(&refused)
    );
    assert_eq!(
        refused.error_code(),
        "BucketNotEmpty",
        "case {case:?}: the refusal is BucketNotEmpty, got {:?}",
        refused.error_code()
    );
    assert_eq!(
        enumerated_keys(router, case).await,
        held.to_vec(),
        "case {case:?}: a refused delete leaves every key in place"
    );
}

/// Assert the bucket is gone: the delete answered 204 with an empty body, and nothing
/// answers for the name afterwards.
async fn deletes_and_stops_existing(router: &MultiServiceRouter, case: &str) {
    let deleted = delete_bucket(router, BUCKET).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: a bucket nothing is listed for must be deleted with 204, got {} with \
         body {:?}",
        deleted.status,
        text(&deleted)
    );
    assert!(
        deleted.body.is_empty(),
        "case {case:?}: the 204 carries an empty body, got {:?}",
        text(&deleted)
    );
    assert_eq!(
        head_bucket(router, BUCKET).await.status,
        404,
        "case {case:?}: the deleted bucket stops existing"
    );
}

#[tokio::test]
async fn a_bucket_drained_of_every_key_its_listing_reports_is_deletable() {
    // The rows differ along what the rule generalises over: how many keys the bucket
    // holds, the SIZE of each (a zero-length body among them, which is the class a
    // service-written marker key falls in), the shape of the key (flat, nested, one that
    // looks like a folder marker's parent, one sorting before and one after its
    // neighbours), whether a key was overwritten before the drain, and the delete form the
    // client drains with.
    let rows: &[(&str, Contents)] = &[
        ("one zero-byte key", &[("export/_CHECK", b"")]),
        (
            "a zero-byte key beside one with content, under one prefix",
            &[("export/_CHECK", b""), ("export/data.csv", b"id\n1\n")],
        ),
        (
            "zero-byte keys under nested prefixes",
            &[
                ("runs/2026/_CHECK", b""),
                ("runs/2026/out/part.csv", b"id\n2\n"),
                ("runs/_CHECK", b""),
            ],
        ),
        (
            "keys spanning the sort order, one of them zero-byte",
            &[
                ("zzz-last.txt", b"last\n"),
                ("_CHECK", b""),
                ("aaa-first.txt", b"first\n"),
            ],
        ),
        (
            "a key overwritten before the drain, beside a zero-byte key",
            &[
                ("twice.txt", b"first revision\n"),
                ("marker/_CHECK", b""),
                ("twice.txt", b"second revision\n"),
            ],
        ),
    ];

    for (row, contents) in rows {
        for drain in [Drain::OneByOne, Drain::OneBatch] {
            let case = format!("{row} drained {drain:?}");
            let case = case.as_str();
            // A fresh store per case, so one case's leftovers cannot decide another's.
            let router = router();
            bucket(&router, BUCKET).await;
            fill(&router, case, contents).await;

            // Everything written is enumerable, and the bucket is refused while it is.
            let listed = enumerated_keys(&router, case).await;
            let mut expected: Vec<String> = contents
                .iter()
                .map(|(key, _)| (*key).to_string())
                .collect();
            expected.sort();
            expected.dedup();
            assert_eq!(
                listed, expected,
                "case {case:?}: the listing must enumerate every key written"
            );
            refuses_while_it_holds(&router, case, &listed).await;

            // The documented drain: delete exactly what was reported.
            match drain {
                Drain::OneByOne => {
                    for key in &listed {
                        let deleted = delete_object(&router, BUCKET, key).await;
                        assert_eq!(
                            deleted.status,
                            204,
                            "case {case:?}: the delete of {key:?} answers 204, got {} with body \
                             {:?}",
                            deleted.status,
                            text(&deleted)
                        );
                    }
                }
                Drain::OneBatch => {
                    // The `Delete` document and the request are the ones this crate's
                    // batch-delete suite already owns, so no second copy of either lives
                    // here: each key is named with no version id, which is the delete a
                    // client draining a listing makes.
                    let identifiers: Vec<(&str, Option<&str>)> =
                        listed.iter().map(|key| (key.as_str(), None)).collect();
                    let deleted = delete_objects(&router, BUCKET, &identifiers, false).await;
                    assert_eq!(
                        deleted.status,
                        200,
                        "case {case:?}: the batch delete answers 200, got {} with body {:?}",
                        deleted.status,
                        text(&deleted)
                    );
                    let reported = text(&deleted);
                    for key in &listed {
                        assert!(
                            reported.contains(key.as_str()),
                            "case {case:?}: the batch result must report {key:?}, got {reported}"
                        );
                    }
                }
            }

            // Nothing is enumerable through either listing, and the delete goes through.
            assert!(
                enumerated_keys(&router, case).await.is_empty(),
                "case {case:?}: the drained bucket enumerates no key"
            );
            let versions = list_object_versions(&router, BUCKET, "").await;
            assert_eq!(
                versions.status,
                200,
                "case {case:?}: a version listing of the drained bucket answers 200, got {} \
                 with body {:?}",
                versions.status,
                text(&versions)
            );
            assert!(
                version_listing_of(&versions).entries().is_empty(),
                "case {case:?}: the drained bucket holds no version either, got {:?}",
                version_listing_of(&versions).entries()
            );
            deletes_and_stops_existing(&router, case).await;
        }
    }
}

#[tokio::test]
async fn a_versioned_bucket_drained_through_its_version_listing_is_deletable() {
    // A versioning-enabled bucket's blockers are reached through `ListObjectVersions`: a
    // delete that names no version takes nothing away, so what a client must drain is every
    // `(key, versionId)` that listing reports — the retained versions and the delete
    // markers over them. The rows differ along how many revisions a key accumulated, the
    // size of those revisions (a zero-length one among them) and whether the key was
    // deleted without a version id first.
    let rows: &[(&str, Contents, &[&str])] = &[
        ("one zero-byte version", &[("export/_CHECK", b"")], &[]),
        (
            "a zero-byte key and a key with two revisions",
            &[
                ("export/_CHECK", b""),
                ("export/data.csv", b"id\n1\n"),
                ("export/data.csv", b"id\n1\n2\n"),
            ],
            &[],
        ),
        (
            "every key deleted without a version id first, so markers hide them",
            &[("export/_CHECK", b""), ("export/data.csv", b"id\n1\n")],
            &["export/_CHECK", "export/data.csv"],
        ),
    ];

    for (case, contents, hidden) in rows {
        let router = router();
        bucket(&router, BUCKET).await;
        set_versioning(&router, BUCKET, "Enabled").await;
        fill(&router, case, contents).await;
        for key in *hidden {
            let deleted = delete_version(&router, BUCKET, key, "").await;
            assert_eq!(
                deleted.status,
                204,
                "case {case:?}: the delete of {key:?} without a version id answers 204, got {} \
                 with body {:?}",
                deleted.status,
                text(&deleted)
            );
        }

        // Whatever the current view shows, the bucket is refused while a version is held —
        // and every one of them is named by the version listing.
        let listed = list_object_versions(&router, BUCKET, "").await;
        let held = version_listing_of(&listed).entries();
        assert!(
            !held.is_empty(),
            "case {case:?}: this history leaves versions to drain, got none"
        );
        let refused = delete_bucket(&router, BUCKET).await;
        assert_eq!(
            refused.status,
            409,
            "case {case:?}: a bucket holding {} version(s) refuses the delete with 409, got {} \
             with body {:?}",
            held.len(),
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            "BucketNotEmpty",
            "case {case:?}: the refusal is BucketNotEmpty, got {:?}",
            refused.error_code()
        );

        for (key, version_id) in &held {
            let deleted =
                delete_version(&router, BUCKET, key, &format!("?versionId={version_id}")).await;
            assert_eq!(
                deleted.status,
                204,
                "case {case:?}: the delete of {key:?} version {version_id:?} answers 204, got \
                 {} with body {:?}",
                deleted.status,
                text(&deleted)
            );
        }
        let drained = list_object_versions(&router, BUCKET, "").await;
        assert!(
            version_listing_of(&drained).entries().is_empty(),
            "case {case:?}: the drained bucket holds no version, got {:?}",
            version_listing_of(&drained).entries()
        );
        deletes_and_stops_existing(&router, case).await;
    }
}
