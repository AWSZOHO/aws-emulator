// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the DELETE that takes a package out of the account echoes,
//! driven as real `restJson1` requests through the multi-service router — so what is
//! asserted is what a client sees, not what a handler returns.
//!
//! RULE: `DeletePackage` answers "information about the deleted package"
//! (`smithy_query(query="operation",operation="DeletePackage")`) as the package's last
//! content import left it, so `PackageDetails$AvailablePackageVersion` ("The package
//! version", `smithy_query(query="shape",shape="PackageDetails")`) names the revision the
//! package was SERVING when that import replaced its content — the revision that import
//! superseded, which is none at all for a package whose only import is the one its create
//! made — however many revisions the content has had and whatever a read taken between
//! that import and the removal reports.
//!
//! The rows differ along what the rule generalises over: how many times the package's
//! content has been imported (once, twice, three and four times), each on a package type
//! of its own ([`super::package_associations::PACKAGE_TYPES`]), so the rule is asserted
//! over every kind of package rather than over one fixture's dictionary.
//!
//! Each row pins the delete's answer against TWO independently observed values: the
//! revision the last import's OWN answer named as available — captured from that
//! response rather than spelled here — and the revision a listing taken just before the
//! removal reports, which is the newer one every import but the create's puts in place.
//! The harness comes from [`super::domain_lifecycle`] and the Amazon S3 location a
//! package's content is imported from from [`super::package_associations`]; this suite
//! adds no second copy of either.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, FIRST_PACKAGE_VERSION, PACKAGE_STATUS_AVAILABLE,
    PACKAGE_STATUS_COPYING, PACKAGE_STATUS_DELETED,
};

use super::domain_lifecycle::{poll_until, Answer, Emulator, PREFIX};
use super::package_associations::{PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES};

/// The `PackageDetails` of an accepted answer, with the case named on failure.
fn details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let details = answer.body["PackageDetails"].clone();
    assert!(
        details.is_object(),
        "case {case}: expected a PackageDetails object, got {:?}",
        answer.body
    );
    details
}

/// The revision a `PackageDetails` names as available, as a client reads it: the label
/// where the member carries one, and `None` where it is null or absent.
fn available(details: &Value) -> Option<String> {
    details["AvailablePackageVersion"].as_str().map(str::to_string)
}

/// `CreatePackage`: `POST /2021-01-01/packages` — the FIRST import of a package's
/// content, answering with the record it minted.
async fn create(emulator: &Emulator, name: &str, package_type: &str, case: &str) -> Value {
    let key = format!("packages/{name}-v1");
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages"),
            Some(json!({
                "PackageName": name,
                "PackageType": package_type,
                "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
            })),
        )
        .await;
    details(&answer, case)
}

/// `UpdatePackage`: `POST /2021-01-01/packages/update` — a further import of the
/// package's content, from a location of its own per revision, answering with the record
/// that import left.
async fn import_again(emulator: &Emulator, package_id: &str, revision: u32, case: &str) -> Value {
    let key = format!("packages/{package_id}-v{revision}");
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
    details(&answer, case)
}

/// The record `DescribePackages` reports for `package_id`, and `None` where the listing
/// reports no such package.
async fn described(emulator: &Emulator, package_id: &str, case: &str) -> Option<Value> {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "Filters": [{ "Name": "PackageID", "Value": [package_id] }] })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the listing to be served, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()?
        .iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
        .cloned()
}

/// Look again until the listing reports `package_id` `AVAILABLE` — the status the clock
/// owes a package whose content is being copied — and answer with the record it reports
/// then, rather than waiting a fixed stretch of time out.
async fn settled(emulator: &Emulator, package_id: &str, case: &str) -> Value {
    poll_until(case, || async {
        described(emulator, package_id, case)
            .await
            .is_some_and(|details| details["PackageStatus"].as_str() == Some(PACKAGE_STATUS_AVAILABLE))
    })
    .await;
    described(emulator, package_id, case)
        .await
        .unwrap_or_else(|| panic!("case {case}: the listing reports the settled package"))
}

/// `DeletePackage`: `DELETE /2021-01-01/packages/{PackageID}`.
async fn delete(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call("DELETE", &format!("{PREFIX}/packages/{package_id}"), None)
        .await
}

/// One row: how many times the package's content is imported before it is deleted, and
/// the type of package it is imported for.
struct Row {
    case: &'static str,
    imports: u32,
    package_type: &'static str,
}

/// The table — the rows differ along the number of imports the content has had, which is
/// what the rule generalises over, each on a package type of its own.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create's import and no other",
            imports: 1,
            package_type: PACKAGE_TYPES[0],
        },
        Row {
            case: "the content imported twice",
            imports: 2,
            package_type: PACKAGE_TYPES[1],
        },
        Row {
            case: "the content imported three times",
            imports: 3,
            package_type: PACKAGE_TYPES[2],
        },
        Row {
            case: "the content imported four times",
            imports: 4,
            package_type: PACKAGE_TYPES[3],
        },
    ]
}

/// RULE: the delete answers the package as its last content import left it, so the
/// revision it names as available is the one that import superseded — what that import's
/// own answer named, and none at all where the create's import is the package's only one.
#[tokio::test]
async fn a_delete_echoes_the_revision_the_last_import_superseded() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's imports are not another's
        // precondition.
        let name = format!("released-revision-{index}");
        let mut last_import = create(&emulator, &name, row.package_type, row.case).await;
        let package_id = last_import["PackageID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a PackageID, got {last_import}", row.case))
            .to_string();
        for revision in (FIRST_PACKAGE_VERSION + 1)..=row.imports {
            // An import is accepted for a package whose content is in place, so each
            // further revision waits for that condition and is then imported.
            settled(&emulator, &package_id, row.case).await;
            last_import = import_again(&emulator, &package_id, revision, row.case).await;
        }

        // The import's OWN answer reports the copy it performed and names the revision it
        // found in place — the one it supersedes.
        assert_eq!(
            last_import["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_COPYING),
            "case {}: the import answers the content import it accepted, got {last_import}",
            row.case
        );
        let superseded = available(&last_import);
        let expected = row
            .imports
            .checked_sub(1)
            .filter(|revision| *revision >= FIRST_PACKAGE_VERSION)
            .map(package_version_label);
        assert_eq!(
            superseded, expected,
            "case {}: expected the import to find {expected:?} in place, got {last_import}",
            row.case
        );

        // A read taken before the removal reports the revision that import PUT in place,
        // which from the second import on is a different one — so the two values the
        // delete is pinned against below are distinguishable.
        let before = settled(&emulator, &package_id, row.case).await;
        let in_place = available(&before);
        assert_eq!(
            in_place,
            Some(package_version_label(row.imports)),
            "case {}: expected the read before the delete to name the revision the import \
             landed, got {before}",
            row.case
        );

        let answer = delete(&emulator, &package_id).await;
        let removed = details(&answer, row.case);
        assert_eq!(
            removed["PackageStatus"].as_str(),
            Some(PACKAGE_STATUS_DELETED),
            "case {}: the delete is done when the call returns, got {removed}",
            row.case
        );
        assert_eq!(
            available(&removed),
            superseded,
            "case {}: expected the delete to echo the revision the last import superseded \
             ({superseded:?}), got {removed}",
            row.case
        );
        if row.imports > FIRST_PACKAGE_VERSION {
            assert_ne!(
                available(&removed),
                in_place,
                "case {}: expected the delete not to name the revision the last import put \
                 in place ({in_place:?}), got {removed}",
                row.case
            );
        }
    }
}
