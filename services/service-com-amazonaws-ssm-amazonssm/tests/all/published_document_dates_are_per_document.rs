// SPDX-License-Identifier: CC0-1.0

//! One document, one publication date: the documents whose publication instant the recorded
//! catalogue pins are dated by THAT instant, apart from one another, and a document the
//! catalogue publishes several revisions of is dated per revision.
//!
//! RULE under test: a published document's `CreatedDate` is "the date the SSM document was
//! created" (`DocumentVersionInfo$CreatedDate`,
//! `smithy_query(query="doc", shape="DocumentVersionInfo", member="CreatedDate")`) — the
//! instant AWS published THAT revision of THAT document. It is therefore a datum of the
//! catalogue entry: where the recorded catalogue pins a document's publication instant, that
//! document is served that instant and not the catalogue's declared stand-in, so documents
//! the catalogue holds dates for are told apart by date; and a document published in several
//! revisions carries one instant per revision, the newest revision latest.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router. Nothing reaches into the state struct.
//!
//! The rows are every document the corpus pins a date for and every entry of the catalogue
//! that publishes more than one revision, and the helpers and the pinned table are the
//! sibling suite's (`all/published_document_dates.rs`) rather than a second copy.

use std::collections::BTreeMap;

use crate::parameter_store::router;
use crate::published_document_dates::{
    list_versions, millis_of, RECORDED_PUBLICATION_DATES_MILLIS,
};

/// The catalogue the service serves (`crate::state::PUBLISHED_DOCUMENTS`), so the
/// per-revision suite below spans every entry of it rather than a few.
const CATALOGUE: &[service_com_amazonaws_ssm_amazonssm::state::PublishedDocument] =
    service_com_amazonaws_ssm_amazonssm::state::PUBLISHED_DOCUMENTS;

/// The ONE date the catalogue declares as its stand-in for an entry whose publication
/// instant the recorded catalogue does not pin, in epoch milliseconds: 2016-01-01T00:00:00Z
/// (`state::documents::published_catalogue`'s `CATALOGUE_PUBLISHED_MILLIS`). A document the
/// catalogue DOES hold a date for must never be served it.
const DECLARED_STAND_IN_MILLIS: i64 = 1_451_606_400_000;

/// Every document the recorded catalogue pins a date for is served an instant of its own:
/// never the declared stand-in, and never the instant another pinned document is served at.
#[tokio::test]
async fn documents_the_catalogue_holds_a_date_for_are_dated_apart_from_one_another() {
    let router = router();
    // The instant each pinned document is served at, and the documents served at each
    // instant: an instant two of them share is the stand-in standing in for both.
    let mut names_by_millis: BTreeMap<i64, Vec<&str>> = BTreeMap::new();

    for (name, pinned_millis) in RECORDED_PUBLICATION_DATES_MILLIS {
        let case = *name;
        let (status, response) = list_versions(&router, name).await;
        assert_eq!(
            status, 200,
            "case {case}: ListDocumentVersions must resolve a document AWS publishes, got \
             {status} {response}"
        );
        let served = millis_of(case, &response["DocumentVersions"][0]);
        assert_ne!(
            served, DECLARED_STAND_IN_MILLIS,
            "case {case}: the catalogue holds this document's own publication instant \
             ({pinned_millis} in epoch milliseconds), so it must not be served the \
             catalogue's stand-in date, got {served}"
        );
        names_by_millis.entry(served).or_default().push(name);
    }

    let shared: Vec<(&i64, &Vec<&str>)> = names_by_millis
        .iter()
        .filter(|(_, names)| names.len() > 1)
        .collect();
    assert!(
        shared.is_empty(),
        "case the documents the catalogue holds dates for: each is dated at an instant of \
         its own, got {} instant(s) serving several documents: {shared:?}",
        shared.len()
    );
}

/// A document the catalogue publishes several revisions of is dated per REVISION: each
/// version carries its own instant, and the older the version number the older the date, so
/// the newest revision is the latest-dated one.
#[tokio::test]
async fn each_published_version_carries_the_date_of_that_revision() {
    let router = router();
    // Every catalogue entry that publishes more than one version is a case.
    let revised: Vec<_> = CATALOGUE
        .iter()
        .filter(|entry| entry.published_versions().len() > 1)
        .collect();
    assert!(
        !revised.is_empty(),
        "the catalogue publishes a document with several revisions"
    );

    for entry in revised {
        let case = entry.name;
        let (status, response) = list_versions(&router, entry.name).await;
        assert_eq!(
            status, 200,
            "case {case}: ListDocumentVersions must resolve a document AWS publishes, got \
             {status} {response}"
        );
        let versions = response["DocumentVersions"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected a version list, got {response}"));
        // Newest first, so the version numbers descend and the dates walk backwards.
        let dated: Vec<(i64, i64)> = versions
            .iter()
            .map(|version| {
                let number = version["DocumentVersion"]
                    .as_str()
                    .unwrap_or_default()
                    .parse::<i64>()
                    .unwrap_or_else(|_| {
                        panic!("case {case}: a version number is reported, got {version}")
                    });
                (number, millis_of(case, version))
            })
            .collect();
        for pair in dated.windows(2) {
            let (newer_number, newer_date) = pair[0];
            let (older_number, older_date) = pair[1];
            assert!(
                newer_number > older_number,
                "case {case}: versions are served newest first, got {newer_number} before \
                 {older_number}"
            );
            assert!(
                newer_date > older_date,
                "case {case}: version {newer_number} was published after version \
                 {older_number}, got {newer_date} against {older_date}"
            );
        }
    }
}
