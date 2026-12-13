// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ADDRESSING a package by the id its create minted.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`],
//! the create from [`super::package_associations`], and the form a minted id carries from
//! [`super::package_record_identity`] — this suite adds no second copy of any of them,
//! and leaves WHICH form each population of ids takes to that suite.
//!
//! The rule under test, over a SET of packages rather than one recorded create: the
//! `PackageID` a create answers with is the id every later read of that record addresses
//! it by — the listing filtered to it reports that one package and the version-history
//! read answers under the same id — so a client that holds the minted id can address the
//! package with it, and the id is stable across reads rather than minted afresh per
//! answer. Asserted over a create of every `PackageType` the model declares.

use serde_json::{json, Value};

use super::domain_lifecycle::{string_member, Answer, Emulator, PREFIX};
use super::package_associations::{create_package, PACKAGE_TYPES};
use super::package_record_identity::assert_account_package_id_shape;

/// `DescribePackages`: `POST /2021-01-01/packages/describe`, filtered to one `PackageID`
/// — the way a client reads back the package it holds the id of.
async fn filtered(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "Filters": [{ "Name": "PackageID", "Value": [package_id] }] })),
        )
        .await
}

/// `GetPackageVersionHistory`: `GET /2021-01-01/packages/{PackageID}/history`.
async fn history(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/packages/{package_id}/history"),
            None,
        )
        .await
}

/// The `PackageDetailsList` of an answered listing.
fn reported(answer: &Answer, case: &str) -> Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the listing to be served, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_minted_package_id_is_the_id_every_later_read_addresses_the_record_by() {
    let emulator = Emulator::new();

    // One row per `PackageType` value, so the rule is asserted over every kind of package
    // a create can mint rather than over the one kind a recording carried.
    for (index, package_type) in PACKAGE_TYPES.iter().enumerate() {
        let name = format!("addressed-id-{index}");
        let case = format!("CreatePackage({name:?}, {package_type:?})");
        let package_id = create_package(&emulator, &name, package_type).await;
        assert_account_package_id_shape(&package_id, &case);

        let rows = reported(&filtered(&emulator, &package_id).await, &case);
        assert_eq!(
            rows.len(),
            1,
            "case {case}: expected the listing filtered to {package_id:?} to report that one \
             package, got {rows:?}"
        );
        assert_eq!(
            string_member(&rows[0], "PackageID", &case),
            package_id,
            "case {case}: expected the stored record to be addressed by the minted id, got {:?}",
            rows[0]
        );
        assert_eq!(
            string_member(&rows[0], "PackageName", &case),
            name,
            "case {case}: expected the id to address the package the create named, got {:?}",
            rows[0]
        );

        let read = history(&emulator, &package_id).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected the history read of {package_id:?} to answer 200, got {} \
             with {:?}",
            read.status, read.body
        );
        assert_eq!(
            string_member(&read.body, "PackageID", &case),
            package_id,
            "case {case}: expected the history to answer under the minted id, got {:?}",
            read.body
        );
    }
}
