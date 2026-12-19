// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of a package's revision bookkeeping, driven as real
//! restJson1 requests through the router.
//!
//! RULE: `PackageDetails$AvailablePackageVersion` ("the package version") names, in
//! every READ of a package, the revision of the package's content that is IN PLACE at the
//! moment of the call. An import records its revision in the version history at once and
//! leaves the package `COPYING`, so the revision it added is NOT available until that copy
//! has landed: until then the import's own answer and every listing name the revision the
//! import replaces, and a package whose FIRST copy is still in flight names none at all.
//! The DELETE is the one answer that is not that live value: it reports the package as its
//! last import left it, naming the revision the content the removal takes away superseded
//! — none for a package whose only import is its create's — which is the sibling suite
//! `super::package_delete_version`'s ground and is asserted here beside the listing that
//! precedes it.
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```
//!
//! The copy window a client reads that state in is the service's, not the client's: it
//! outlasts the handful of calls a client makes straight after an import, so a client that
//! imports a revision and then reads the package back and releases it sees the copy in
//! flight for both, rather than a revision promoted between two of its own calls with
//! nothing having landed it.
//!
//! The rows differ along what the rule generalises over: how many revisions the package's
//! content has had (one, two, three) and whether the newest of them is still being copied
//! or in place. Each row asserts the listing read just before the delete and the delete's
//! own answer, so the live value and the one the removal reports are both pinned on the
//! same package. The settled delete is the sibling suite `super::package_removal`'s
//! ground; what is new here is the delete of a package whose newest copy is still in
//! flight, and the package whose content was imported twice over with no wait between the
//! two, which has two copies in flight at once and so no revision in place at all.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// How often a condition the SERVICE owes is looked at again, and how long that looking
/// goes on. The span belongs to the service, so nothing here sleeps on its behalf: the
/// wait is on the CONDITION, and the deadline is a generous ceiling on it and nothing
/// else.
const LOOK: Duration = Duration::from_millis(20);
/// See [`LOOK`].
const SETTLED_BY: Duration = Duration::from_secs(120);

/// The status a package carries while its content is being copied.
const COPYING: &str = "COPYING";

/// The status a package carries once its content is in place.
const AVAILABLE: &str = "AVAILABLE";

/// The terminal status the record a delete took out of the account comes to rest in.
const DELETED: &str = "DELETED";

/// `CreatePackage`: `POST /2015-01-01/packages`, answering the id the service minted.
async fn created(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": format!("{name}/v1.txt")},
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: the create must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.text(name, "/PackageDetails/PackageID")
}

/// `UpdatePackage`: `POST /2015-01-01/packages/update` — the call that imports the next
/// revision of a package's content. Answers the `PackageDetails` it reported.
async fn imported(
    router: &MultiServiceRouter,
    package_id: &str,
    revision: u32,
    case: &str,
) -> Value {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/update",
        Some(&json!({
            "PackageID": package_id,
            "PackageSource": {
                "S3BucketName": "pkg-bucket",
                "S3Key": format!("{package_id}/v{revision}.txt"),
            },
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the import must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.at(case, "/PackageDetails").clone()
}

/// The one `PackageDetails` the listing reports for `package_id`.
async fn listed(router: &MultiServiceRouter, package_id: &str, case: &str) -> Value {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/describe",
        Some(&json!({"Filters": [{"Name": "PackageID", "Value": [package_id]}]})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the describe must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.at(case, "/PackageDetailsList/0").clone()
}

/// Look again until the listing reports `package_id` `AVAILABLE` — the condition the copy
/// span owes the package — rather than waiting a fixed stretch of time for it.
async fn settled(router: &MultiServiceRouter, package_id: &str, case: &str) {
    let deadline = Instant::now() + SETTLED_BY;
    loop {
        let reported = listed(router, package_id, case).await;
        if reported.pointer("/PackageStatus") == Some(&json!(AVAILABLE)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the copy never landed, last reported {reported}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// `DeletePackage`: `DELETE /2015-01-01/packages/{PackageID}`.
async fn deleted(router: &MultiServiceRouter, package_id: &str) -> Answer {
    call_in(
        router,
        REGION,
        "DELETE",
        &format!("/2015-01-01/packages/{package_id}"),
        None,
    )
    .await
}

/// One row: how many revisions of the package's content have been imported, whether the
/// newest of them has landed, the revision the package must then report as available, and
/// the one the delete that takes it out of the account must report.
struct Row {
    case: &'static str,
    revisions: u32,
    landed: bool,
    available: Option<&'static str>,
    /// The revision the newest import SUPERSEDED: what the delete reports, whatever the
    /// clock has done to the copy since that import.
    superseded: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create's content still being copied",
            revisions: 1,
            landed: false,
            available: None,
            superseded: None,
        },
        Row {
            case: "the create's content in place",
            revisions: 1,
            landed: true,
            available: Some("v1"),
            superseded: None,
        },
        Row {
            case: "a second revision still being copied",
            revisions: 2,
            landed: false,
            available: Some("v1"),
            superseded: Some("v1"),
        },
        Row {
            case: "the second revision in place",
            revisions: 2,
            landed: true,
            available: Some("v2"),
            superseded: Some("v1"),
        },
        Row {
            case: "a third revision still being copied",
            revisions: 3,
            landed: false,
            available: Some("v2"),
            superseded: Some("v2"),
        },
        Row {
            case: "the third revision in place",
            revisions: 3,
            landed: true,
            available: Some("v3"),
            superseded: Some("v2"),
        },
    ]
}

/// RULE, at the one place the sequence alone cannot decide it: a package whose content
/// was imported TWICE in quick succession has two copies in flight at once, and neither
/// of them is in place — so no revision is available until the first of them lands,
/// however long the stored sequence has grown in the meantime.
///
/// This is what makes the member a statement about the COPY of a revision rather than
/// about its position: the revision before the newest is not "the one in place" when its
/// own copy has not landed either.
#[tokio::test]
async fn a_revision_whose_own_copy_is_in_flight_is_not_the_one_in_place() {
    let router = router();
    let case = "two imports with no wait between them";

    let package_id = created(&router, "copy-window-overlapping").await;
    // No wait: the create's copy is still in flight when the next revision is imported,
    // so the package holds two revisions and neither one's content is in place.
    let second = imported(&router, &package_id, 2, case).await;
    assert_eq!(
        second.pointer("/PackageStatus"),
        Some(&json!(COPYING)),
        "case {case:?}: the import answers in the copying status, got {second}"
    );
    assert_eq!(
        second
            .pointer("/AvailablePackageVersion")
            .and_then(Value::as_str),
        None,
        "case {case:?}: no revision's copy has landed, so none is available, got {second}"
    );

    let listing = listed(&router, &package_id, case).await;
    assert_eq!(
        listing
            .pointer("/AvailablePackageVersion")
            .and_then(Value::as_str),
        None,
        "case {case:?}: the listing reports no available revision either, got {listing}"
    );

    // Once the copies have landed the NEWEST of them is the revision in place.
    settled(&router, &package_id, case).await;
    let after = listed(&router, &package_id, case).await;
    assert_eq!(
        after
            .pointer("/AvailablePackageVersion")
            .and_then(Value::as_str),
        Some("v2"),
        "case {case:?}: expected the newest landed revision, got {after}"
    );
}

#[tokio::test]
async fn a_revision_is_available_only_once_its_copy_has_landed() {
    let router = router();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's revisions are not another's
        // precondition.
        let name = format!("copy-window-{index}");
        let package_id = created(&router, &name).await;
        let mut reported = Value::Null;
        for revision in 2..=row.revisions {
            // A revision is imported onto content that is in place, so each one waits for
            // the copy before it to land and is then imported.
            settled(&router, &package_id, row.case).await;
            reported = imported(&router, &package_id, revision, row.case).await;
        }
        if row.landed {
            settled(&router, &package_id, row.case).await;
        }

        // The import's OWN answer reports the copy it started as in flight, naming the
        // revision that is still in place behind it.
        if row.revisions > 1 && !row.landed {
            assert_eq!(
                reported.pointer("/PackageStatus"),
                Some(&json!(COPYING)),
                "case {:?}: the import answers in the copying status, got {reported}",
                row.case
            );
            assert_eq!(
                reported
                    .pointer("/AvailablePackageVersion")
                    .and_then(Value::as_str),
                row.available,
                "case {:?}: expected the import to name {:?} as available, got {reported}",
                row.case,
                row.available
            );
        }

        // A listing made just before the delete reports the revision in place, which the
        // delete's answer below is then compared against: the two answer different
        // questions about the same record.
        let before = listed(&router, &package_id, row.case).await;
        assert_eq!(
            before
                .pointer("/AvailablePackageVersion")
                .and_then(Value::as_str),
            row.available,
            "case {:?}: expected the listing to name {:?} as available, got {before}",
            row.case,
            row.available
        );

        let answer = deleted(&router, &package_id).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: the delete must answer 200, got {} {}",
            row.case, answer.status, answer.body
        );
        assert_eq!(
            answer.body.pointer("/PackageDetails/PackageStatus"),
            Some(&json!(DELETED)),
            "case {:?}: the delete is done when the call returns, got {}",
            row.case,
            answer.body
        );
        assert_eq!(
            answer
                .body
                .pointer("/PackageDetails/AvailablePackageVersion")
                .and_then(Value::as_str),
            row.superseded,
            "case {:?}: expected the delete to name {:?} as available, got {}",
            row.case,
            row.superseded,
            answer.body
        );
    }
}
