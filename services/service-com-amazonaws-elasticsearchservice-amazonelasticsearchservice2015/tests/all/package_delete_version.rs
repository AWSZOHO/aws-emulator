// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the version a package DELETE reports as available, driven as real
//! restJson1 requests through the router.
//!
//! RULE: the `PackageDetails` a `DeletePackage` answers reports the package as the last
//! import of its content left it — so the version it names as available is the one that
//! import SUPERSEDED, none at all for a package whose only import is the one its create
//! made. A READ of the same package answers a different question and keeps answering it:
//! it names the revision whose copy is in place at the moment of the read. The two
//! therefore disagree for a package that was imported once and whose copy has landed: the
//! listing names that revision and the delete names none.
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```
//!
//! `AvailablePackageVersion` targets `PackageVersion` and carries neither documentation
//! nor a constraint, so what a delete reports is the service's behaviour rather than
//! anything the model states.
//!
//! The rows differ along what the rule generalises over: how many times the package's
//! content was imported (once, twice, three times), whether the newest import's copy had
//! landed by the time of the delete, and whether the copy before it had landed when that
//! import began. Two pairs of rows differ ONLY in whether the copy had landed before the
//! delete, which is what pins the answer to the record's own imports rather than to how
//! long the caller waited.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// How often a condition the SERVICE owes is looked at again, and how long that looking
/// goes on. The copy span belongs to the service, so nothing here sleeps on its behalf:
/// the wait is on the CONDITION, and the deadline is a generous ceiling on the wait and
/// nothing else — no assertion is about how long anything took.
const LOOK: Duration = Duration::from_millis(20);
/// See [`LOOK`].
const SETTLED_BY: Duration = Duration::from_secs(120);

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
/// revision of a package's content.
async fn imported(router: &MultiServiceRouter, package_id: &str, revision: u32, case: &str) {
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
}

/// The one `PackageDetails` a listing reports for `package_id`.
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

/// What a row does to one package before it is deleted: how many imports of its content
/// there were, whether each import waited for the copy before it to land, and whether the
/// newest copy had landed by the time of the delete.
struct Row {
    case: &'static str,
    /// How many times the content was imported, counting the create's own import.
    imports: u32,
    /// Whether each import after the first waited for the copy before it to land.
    waits_between_imports: bool,
    /// Whether the newest import's copy had landed when the delete was made.
    landed_before_delete: bool,
    /// The version the LIVE read made just before the delete must report.
    available: Option<&'static str>,
    /// The version the DELETE must report: the one the newest import superseded.
    superseded: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one import, its copy still in flight",
            imports: 1,
            waits_between_imports: true,
            landed_before_delete: false,
            available: None,
            superseded: None,
        },
        Row {
            case: "one import, its copy landed",
            imports: 1,
            waits_between_imports: true,
            landed_before_delete: true,
            available: Some("v1"),
            superseded: None,
        },
        Row {
            case: "two imports, the second still in flight",
            imports: 2,
            waits_between_imports: true,
            landed_before_delete: false,
            available: Some("v1"),
            superseded: Some("v1"),
        },
        Row {
            case: "two imports, the second landed",
            imports: 2,
            waits_between_imports: true,
            landed_before_delete: true,
            available: Some("v2"),
            superseded: Some("v1"),
        },
        Row {
            case: "three imports, the third landed",
            imports: 3,
            waits_between_imports: true,
            landed_before_delete: true,
            available: Some("v3"),
            superseded: Some("v2"),
        },
        Row {
            case: "two imports with no wait between them",
            imports: 2,
            waits_between_imports: false,
            landed_before_delete: false,
            // Both copies are in flight at once, so no revision is in place for the read
            // either, and the second import superseded nothing that had landed.
            available: None,
            superseded: None,
        },
        Row {
            case: "two imports with no wait between them, both landed",
            imports: 2,
            waits_between_imports: false,
            landed_before_delete: true,
            available: Some("v2"),
            superseded: None,
        },
    ]
}

#[tokio::test]
async fn the_delete_reports_the_version_its_last_import_superseded() {
    let router = router();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's imports are not another's
        // precondition.
        let package_id = created(&router, &format!("delete-version-{index}")).await;
        for revision in 2..=row.imports {
            if row.waits_between_imports {
                settled(&router, &package_id, row.case).await;
            }
            imported(&router, &package_id, revision, row.case).await;
        }
        if row.landed_before_delete {
            settled(&router, &package_id, row.case).await;
        }

        // The live read: the revision whose copy is in place at the moment of the read.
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
        // The package the answer names is still the one the read before it reported, so
        // only the question about the version is answered differently.
        for member in ["PackageID", "PackageName", "PackageType", "CreatedAt"] {
            assert_eq!(
                answer.body.pointer(&format!("/PackageDetails/{member}")),
                before.pointer(&format!("/{member}")),
                "case {:?}: the delete must report {member} as the read before it did, got {} \
                 and {before}",
                row.case,
                answer.body
            );
        }
    }
}
