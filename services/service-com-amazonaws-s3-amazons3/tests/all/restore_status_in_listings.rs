// SPDX-License-Identifier: CC0-1.0

//! The RESTORATION STATE a listing reports per entry, and what asks for it.
//!
//! RULE: a listing of what a bucket holds reports an entry's restoration state only when the
//! request asked for it — `OptionalObjectAttributes` names the optional attributes a listing is
//! to report and its one value is `RestoreStatus`
//! (`smithy_query(query="shape",shape="OptionalObjectAttributes")` reports `[RestoreStatus]`),
//! carried on `x-amz-optional-object-attributes` — and the state it reports is the state of the
//! restore recorded on that version: nothing at all for a version that was never restored ("if
//! the object hasn't been restored, there is no header response",
//! `RestoreStatus$IsRestoreInProgress`), and once the temporary copy is there,
//! `IsRestoreInProgress` false beside the `RestoreExpiryDate` it goes away at ("this value is
//! populated only if the object has already been restored",
//! `RestoreStatus$RestoreExpiryDate`).
//!
//! The rows differ along what the rule generalises over: WHICH listing asked (all three that
//! bind the header — `ListObjects`, `ListObjectsV2`, `ListObjectVersions`), whether the request
//! named the attribute at all, and whether the version it reports carries a restore.
//!
//! What each state IS at a given instant is pinned by the store's own table
//! (`state::listed_restore_status`), which drives the clock rather than waiting on it; this
//! suite drives the three listings end to end over a version a real `RestoreObject` restored.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "restore-status-listings";

/// The key the archived object is stored at, and the bytes it holds.
const KEY: &str = "archive/report.bin";
const BODY: &[u8] = b"restore-status-subject";

/// A second key, stored in the default class and never restored, so every listing reports one
/// entry with a restoration state and one without.
const PLAIN_KEY: &str = "archive/plain.bin";

/// The header a listing names its optional attributes in, and the one value that enum
/// publishes.
const OPTIONAL_ATTRIBUTES_HEADER: &str = "x-amz-optional-object-attributes";
/// See [`OPTIONAL_ATTRIBUTES_HEADER`].
const RESTORE_STATUS: &str = "RestoreStatus";

/// The archive class the restored object is stored in — one of the classes a restore has a copy
/// to restore from.
const ARCHIVE_CLASS: &str = "GLACIER";

/// How long a poll waits for the temporary copy to fall due: generous, so the outcome cannot
/// turn on how fast or how loaded the host is. Nothing here asserts on elapsed time.
const COPY_DEADLINE: Duration = Duration::from_secs(30);

/// How long each look in that poll pauses before looking again: the task yields, so nothing
/// else the runtime has to do is held up while the poll waits for the copy.
async fn pause() {
    ::tokio::task::yield_now().await;
}

/// The three listings that bind the optional-attributes header, as `(case, query)` — the query
/// each one is addressed by under the bucket.
const LISTINGS: [(&str, &str); 3] = [
    ("ListObjects", "/"),
    ("ListObjectsV2", "?list-type=2"),
    ("ListObjectVersions", "?versions"),
];

/// One listing of the bucket, with `headers` beside it.
async fn listing(router: &MultiServiceRouter, query: &str, headers: &[(&str, &str)]) -> Answer {
    let uri = match query {
        "/" => format!("/{BUCKET}/"),
        _ => format!("/{BUCKET}{query}"),
    };
    let answered = send_bytes(router, "GET", &uri, headers, b"").await;
    assert_eq!(
        answered.status, 200,
        "the listing {query:?} must be served, got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    answered
}

#[tokio::test]
async fn a_listing_reports_the_restore_status_of_the_version_it_asked_about() {
    let router = router();
    bucket(&router, BUCKET).await;
    let archived = put_object(
        &router,
        BUCKET,
        KEY,
        BODY,
        &[("x-amz-storage-class", ARCHIVE_CLASS)],
    )
    .await;
    assert_eq!(
        archived.status, 200,
        "the archived object must be stored first, got {} with body {:?}",
        archived.status,
        text(&archived)
    );
    let plain = put_object(&router, BUCKET, PLAIN_KEY, BODY, &[]).await;
    assert_eq!(
        plain.status, 200,
        "the never-restored object must be stored too, got {} with body {:?}",
        plain.status,
        text(&plain)
    );

    // Before any restore, every listing that ASKED for the attribute reports no restoration
    // state at all: there is none to report.
    for (case, query) in LISTINGS {
        let answered = listing(
            &router,
            query,
            &[(OPTIONAL_ATTRIBUTES_HEADER, RESTORE_STATUS)],
        )
        .await;
        assert!(
            !text(&answered).contains("<RestoreStatus>"),
            "case {case:?}: a version that was never restored reports no RestoreStatus, got body \
             {:?}",
            text(&answered)
        );
    }

    // The restore itself, which this emulator reports as ongoing until the temporary copy
    // falls due.
    let initiated = send(
        &router,
        "POST",
        &format!("/{BUCKET}/{KEY}?restore"),
        &[],
        "<RestoreRequest xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Days>1</Days>\
         <GlacierJobParameters><Tier>Standard</Tier></GlacierJobParameters></RestoreRequest>",
    )
    .await;
    assert_eq!(
        initiated.status, 202,
        "the restore must be accepted, got {} with body {:?}",
        initiated.status,
        text(&initiated)
    );

    // Each listing now reports the restore. The temporary copy falls due on the CLOCK, so the
    // poll looks again until the state it reports is the completed one rather than waiting a
    // fixed time for it.
    for (case, query) in LISTINGS {
        let deadline = Instant::now() + COPY_DEADLINE;
        let answered = loop {
            let answered = listing(
                &router,
                query,
                &[(OPTIONAL_ATTRIBUTES_HEADER, RESTORE_STATUS)],
            )
            .await;
            let in_progress = answered.element("IsRestoreInProgress");
            assert!(
                in_progress.is_some(),
                "case {case:?}: a restored version must carry a RestoreStatus, got body {:?}",
                text(&answered)
            );
            if in_progress.as_deref() == Some("false") {
                break answered;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the temporary copy never fell due, last body {:?}",
                text(&answered)
            );
            pause().await;
        };

        // The completed state carries the instant the copy goes away, which is what a client
        // reads to know how long it may be fetched.
        let expiry = answered.element("RestoreExpiryDate");
        assert!(
            expiry.is_some_and(|date| !date.is_empty()),
            "case {case:?}: a completed restore reports the expiry of its copy, got body {:?}",
            text(&answered)
        );
        // And exactly ONE entry carries a restoration state: the version that was restored.
        assert_eq!(
            answered.elements("IsRestoreInProgress").len(),
            1,
            "case {case:?}: only the restored version reports a RestoreStatus, got body {:?}",
            text(&answered)
        );

        // A listing that did NOT ask for the attribute reports none of it, restored or not.
        let unasked = listing(&router, query, &[]).await;
        assert!(
            !text(&unasked).contains("<RestoreStatus>"),
            "case {case:?}: a listing that named no optional attribute reports no RestoreStatus, \
             got body {:?}",
            text(&unasked)
        );
    }
}
