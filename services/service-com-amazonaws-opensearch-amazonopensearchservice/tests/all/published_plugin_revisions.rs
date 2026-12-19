// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the plugin a read of a published package reports PER VERSION.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness and the two package reads come from [`super::domain_lifecycle`] and
//! [`super::published_package_catalog`]; this suite adds no second copy of either.
//!
//! The rule under test: a revision of a package's content is a NEW ARCHIVE, so
//! `PluginProperties` is reported for the VERSION it is read of — its own `Version` ("the
//! version of the plugin") and its own `UncompressedSizeInBytes` ("the uncompressed size
//! of the plugin"), beside the note that revision was published with — while the
//! properties the package itself reports (`AvailablePluginProperties`) are the AVAILABLE
//! version's, which is the newest revision and the one an association would put on a
//! domain. No member of either is a constant across a package's versions.
//!
//! ```text
//! smithy_query(query="shape",shape="PackageVersionHistory,PluginProperties,PackageDetails",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
//! ```
//!
//! The rows are every build the catalog publishes times every revision of it, read off
//! `state::PUBLISHED_PACKAGES` rather than written out here — so a plugin, a build or a
//! revision the service starts publishing is covered by these cases without them being
//! edited, and no case is keyed to one package the catalog happens to hold.

use std::collections::BTreeSet;

use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, PublishedBuild, FIRST_PACKAGE_VERSION, PUBLISHED_PACKAGES,
};

use super::domain_lifecycle::Emulator;
use super::published_package_catalog::{history, service_published, version_entries, whole_listing};

/// Every (plugin name, build) pair the catalog publishes, so a case covers the whole
/// catalog rather than one row of it.
fn published_builds() -> Vec<(&'static str, &'static PublishedBuild)> {
    PUBLISHED_PACKAGES
        .iter()
        .flat_map(|row| row.builds.iter().map(move |build| (row.name, build)))
        .collect()
}

#[tokio::test]
async fn every_version_of_a_published_package_reports_the_plugin_that_revision_carries() {
    let emulator = Emulator::new();
    let builds = published_builds();
    assert!(
        !builds.is_empty(),
        "expected the catalog to publish a build at all, got {builds:?}"
    );

    // What makes the per-version rule observable at all: the catalog publishes a build
    // whose revisions differ, so a reader of one revision cannot be answered from
    // another. Collected across the whole catalog and asserted once, below.
    let mut sizes: BTreeSet<i64> = BTreeSet::new();
    let mut notes: BTreeSet<Option<&'static str>> = BTreeSet::new();

    for (name, build) in builds {
        let case = format!("{name} for {}", build.engine_version);
        let answer = history(&emulator, build.package_id, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case}: an id the catalog publishes must be answered with its history, got {} \
             with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["PackageID"].as_str(),
            Some(build.package_id),
            "case {case}: expected the history of the id it was read by, got {:?}",
            answer.body
        );
        let entries = version_entries(&answer, &case);
        assert_eq!(
            entries.len(),
            build.versions.len(),
            "case {case}: expected one entry per published revision, got {entries:?}"
        );

        // The history is reported newest revision first, so it is walked against the
        // catalog's revisions the other way round.
        for (position, (entry, published)) in
            entries.iter().zip(build.versions.iter().rev()).enumerate()
        {
            let case = format!("{case}, entry {position}");
            let revision = build.versions.len() - 1 - position;
            let label = package_version_label(
                FIRST_PACKAGE_VERSION.saturating_add(u32::try_from(revision).unwrap_or_default()),
            );
            assert_eq!(
                entry["PackageVersion"].as_str(),
                Some(label.as_str()),
                "case {case}: expected version {label}, got {entry:?}"
            );
            let properties = &entry["PluginProperties"];
            assert_eq!(
                properties["Name"].as_str(),
                Some(name),
                "case {case}: expected the plugin the package installs, got {properties:?}"
            );
            assert_eq!(
                properties["Version"].as_str(),
                Some(published.plugin_version),
                "case {case}: expected the plugin version this revision carries, got \
                 {properties:?}"
            );
            assert_eq!(
                properties["UncompressedSizeInBytes"].as_i64(),
                Some(published.uncompressed_size_in_bytes),
                "case {case}: expected the unpacked size of this revision's archive, got \
                 {properties:?}"
            );
            assert_eq!(
                entry["CommitMessage"].as_str(),
                published.commit_message,
                "case {case}: expected the note this revision was published with, got {entry:?}"
            );
            sizes.insert(published.uncompressed_size_in_bytes);
            notes.insert(published.commit_message);
        }
    }

    assert!(
        sizes.len() > 1,
        "expected the catalog to publish revisions of differing size, so that a size read off \
         one version cannot stand for another, got {sizes:?}"
    );
    assert!(
        notes.len() > 1,
        "expected the catalog to publish a revision with a release note and one without, got \
         {notes:?}"
    );
}

#[tokio::test]
async fn a_listing_reports_the_newest_revision_as_the_available_plugin() {
    let emulator = Emulator::new();
    let listing = service_published(&whole_listing(&emulator, "the published catalog").await);
    assert!(
        !listing.is_empty(),
        "expected the listing to report the packages the service publishes, got none"
    );

    for (name, build) in published_builds() {
        let case = format!("{name} for {}", build.engine_version);
        let entry = listing
            .iter()
            .find(|package| package["PackageID"].as_str() == Some(build.package_id))
            .unwrap_or_else(|| {
                panic!("case {case}: expected the listing to report {}", build.package_id)
            });
        let newest = build
            .versions
            .last()
            .unwrap_or_else(|| panic!("case {case}: a build publishes its newest revision"));

        // "The package version": the version whose content is in place, and the plugin
        // reported as available is the plugin THAT version carries.
        let available = package_version_label(build.revisions());
        assert_eq!(
            entry["AvailablePackageVersion"].as_str(),
            Some(available.as_str()),
            "case {case}: expected the newest published revision as the available version, got \
             {entry:?}"
        );
        let properties = &entry["AvailablePluginProperties"];
        assert_eq!(
            properties["Version"].as_str(),
            Some(newest.plugin_version),
            "case {case}: expected the plugin version of the available revision, got \
             {properties:?}"
        );
        assert_eq!(
            properties["UncompressedSizeInBytes"].as_i64(),
            Some(newest.uncompressed_size_in_bytes),
            "case {case}: expected the unpacked size of the available revision, got \
             {properties:?}"
        );

        // The two reads agree: the entry the listing reports for this id carries the
        // plugin the history's newest entry carries.
        let entries = version_entries(&history(&emulator, build.package_id, "").await, &case);
        let head = entries
            .first()
            .unwrap_or_else(|| panic!("case {case}: expected the history's newest entry"));
        assert_eq!(
            head["PluginProperties"], *properties,
            "case {case}: expected the available plugin to be the newest version's, got {head:?} \
             and {properties:?}"
        );
        assert_eq!(
            head["PackageVersion"].as_str(),
            entry["AvailablePackageVersion"].as_str(),
            "case {case}: expected the available version to head the history, got {head:?} and \
             {entry:?}"
        );
    }
}

#[tokio::test]
async fn a_published_package_is_readable_by_every_id_the_catalog_publishes() {
    let emulator = Emulator::new();
    let listed: BTreeSet<String> =
        service_published(&whole_listing(&emulator, "the published catalog").await)
            .iter()
            .filter_map(|package| package["PackageID"].as_str().map(str::to_string))
            .collect();

    // Rows: every id the catalog states, whichever plugin and release it belongs to. An
    // id the catalog publishes names a package of the account's visible set, so a read of
    // it is answered rather than refused — on both of the reads that resolve one.
    for (name, build) in published_builds() {
        let case = format!("{name} for {}", build.engine_version);
        assert!(
            listed.contains(build.package_id),
            "case {case}: expected the listing to publish {}, got {listed:?}",
            build.package_id
        );
        let answer = history(&emulator, build.package_id, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the history of {}, got {} with {:?}",
            build.package_id, answer.status, answer.body
        );
        assert!(
            answer.body["PackageVersionHistoryList"]
                .as_array()
                .is_some_and(|entries| !entries.is_empty()),
            "case {case}: expected a non-empty history, got {:?}",
            answer.body
        );
    }
}
