// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of a package's revision bookkeeping, driven as real
//! `restJson1` requests through the multi-service router.
//!
//! RULE: `PackageDetails$AvailablePackageVersion` ("The package version",
//! `smithy_query(query="shape",shape="PackageDetails")`) names the revision of the
//! package's content that is IN PLACE at the moment of the call. An import puts its
//! revision in the version history at once and leaves the package `COPYING`
//! (`PackageStatus`'s own value set), so the revision it added is NOT available until that
//! copy has landed: until then every call reporting the package — the import's own answer,
//! a listing, and the DELETE that takes the package out of the account — names the
//! revision the import replaces, and a package whose FIRST copy is still in flight names
//! none at all.
//!
//! The copy window a client reads that state in is the service's, not the client's: it
//! outlasts the calls a client makes straight after an import
//! (`crate::state::PACKAGE_COPY`), so a client that imports a revision and then reads the
//! package back, reads its history and releases it sees the copy in flight for all of
//! them, rather than a revision promoted between two of its own calls with nothing having
//! landed it.
//!
//! The rows differ along what the rule generalises over: how many revisions the package's
//! content has had (one, two, three) and whether the newest of them is still being copied
//! or in place. Each row asserts the SAME value through two paths — the listing read just
//! before the delete and the delete's own answer — so no call can report a different
//! revision as available from the one its neighbour reports.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, PACKAGE_STATUS_AVAILABLE, PACKAGE_STATUS_COPYING,
    PACKAGE_STATUS_DELETED,
};

use super::domain_lifecycle::{poll_until, Answer, Emulator, PREFIX};
use super::package_associations::{
    create_package, member, PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES,
};

/// `UpdatePackage`: `POST /2021-01-01/packages/update` — the call that imports the next
/// revision of a package's content. Answers with the details it reported.
async fn import_next_revision(emulator: &Emulator, package_id: &str, case: &str) -> Value {
    let key = format!("{package_id}-next.txt");
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/update"),
            Some(json!({
                "PackageID": package_id,
                "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the import to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetails"].clone()
}

/// `DeletePackage`: `DELETE /2021-01-01/packages/{PackageID}`.
async fn delete(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call("DELETE", &format!("{PREFIX}/packages/{package_id}"), None)
        .await
}

/// The `PackageDetails` `DescribePackages` reports for `package_id`, or `None` where the
/// listing no longer reports that package at all.
async fn listed(emulator: &Emulator, package_id: &str, case: &str) -> Option<Value> {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "MaxResults": 100 })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the listing to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()?
        .iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
        .cloned()
}

/// Look again until the listing reports `package_id` `AVAILABLE` — the condition the copy
/// span owes the package — rather than waiting a fixed stretch of time for it.
async fn settled(emulator: &Emulator, package_id: &str, case: &str) {
    poll_until(case, || async {
        listed(emulator, package_id, case)
            .await
            .and_then(|details| details["PackageStatus"].as_str().map(str::to_owned))
            .as_deref()
            == Some(PACKAGE_STATUS_AVAILABLE)
    })
    .await;
}

/// One row: how many revisions of the package's content have been imported, whether the
/// newest of them has landed, and the revision the package must then report as available.
struct Row {
    case: &'static str,
    revisions: u32,
    landed: bool,
    available: Option<u32>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create's content still being copied",
            revisions: 1,
            landed: false,
            available: None,
        },
        Row {
            case: "the create's content in place",
            revisions: 1,
            landed: true,
            available: Some(1),
        },
        Row {
            case: "a second revision still being copied",
            revisions: 2,
            landed: false,
            available: Some(1),
        },
        Row {
            case: "the second revision in place",
            revisions: 2,
            landed: true,
            available: Some(2),
        },
        Row {
            case: "a third revision still being copied",
            revisions: 3,
            landed: false,
            available: Some(2),
        },
        Row {
            case: "the third revision in place",
            revisions: 3,
            landed: true,
            available: Some(3),
        },
    ]
}

#[tokio::test]
async fn a_revision_is_available_only_once_its_copy_has_landed() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's revisions are not another's
        // precondition.
        let name = format!("copy-window-{index}");
        let package_id = create_package(&emulator, &name, PACKAGE_TYPES[0]).await;
        let mut reported = Value::Null;
        for _ in 1..row.revisions {
            // A revision is imported onto content that is in place, so each one waits for
            // the copy before it to land and is then imported.
            settled(&emulator, &package_id, row.case).await;
            reported = import_next_revision(&emulator, &package_id, row.case).await;
        }
        if row.landed {
            settled(&emulator, &package_id, row.case).await;
        }

        let expected = row.available.map(package_version_label);

        // The import's OWN answer reports the copy it started as in flight, naming the
        // revision that is still in place behind it.
        if row.revisions > 1 && !row.landed {
            assert_eq!(
                reported["PackageStatus"].as_str(),
                Some(PACKAGE_STATUS_COPYING),
                "case {:?}: the import answers in the copying status, got {reported}",
                row.case
            );
            assert_eq!(
                reported["AvailablePackageVersion"].as_str(),
                expected.as_deref(),
                "case {:?}: expected the import to name {expected:?} as available, got \
                 {reported}",
                row.case
            );
        }

        // A listing made just before the delete reports the same revision, so the delete's
        // answer below cannot disagree with the read before it.
        let before = listed(&emulator, &package_id, row.case)
            .await
            .unwrap_or_else(|| panic!("case {:?}: expected the listing to report it", row.case));
        assert_eq!(
            before["AvailablePackageVersion"].as_str(),
            expected.as_deref(),
            "case {:?}: expected the listing to name {expected:?} as available, got {before}",
            row.case
        );

        let answer = delete(&emulator, &package_id).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected the delete to be accepted, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        let details = &answer.body["PackageDetails"];
        assert_eq!(
            member(details, "PackageStatus", row.case),
            PACKAGE_STATUS_DELETED,
            "case {:?}: the delete is done when the call returns, got {details}",
            row.case
        );
        assert_eq!(
            details["AvailablePackageVersion"].as_str(),
            expected.as_deref(),
            "case {:?}: expected the delete to name {expected:?} as available, got {details}",
            row.case
        );
    }
}
