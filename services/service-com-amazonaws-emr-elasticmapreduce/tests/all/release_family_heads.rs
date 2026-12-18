// SPDX-License-Identifier: CC0-1.0

//! The HEAD of every release family the catalog publishes.
//!
//! THE RULE these cases assert: the release catalog `ListReleaseLabels` reports is a table of
//! RELEASES rather than a snapshot of one moment — for every family it holds, whatever form
//! that family's labels carry, it publishes the releases up to and including the newest line
//! the family has published, so the head of each family is the first label its `Prefix` filter
//! reports and describes through `DescribeReleaseLabel`, while the release one line past the
//! head is published by neither. A family whose table stops short of its newest line is a
//! series a client enumerating the catalog cannot pick from at all.
//!
//! `release_label_families.rs` holds the whole published set of each family and the order it
//! is served in, and `release_labels.rs` the filter and paging contract; these rows are about
//! the HEAD of each family, which is what goes missing when a family's table is left behind by
//! the releases Amazon EMR went on publishing.
//!
//! Every case drives the real HTTP path through the router's `dispatch` (the shared [`Emr`]
//! harness), so these are the bytes an SDK client sends.

use serde_json::json;

use crate::job_flow_lifecycle::{assert_refused, at, Emr};
use crate::release_label_families::walk;

/// One release FAMILY of the catalog, at its head.
#[derive(Debug)]
struct FamilyHead {
    /// The `ReleaseLabelFilter$Prefix` that selects the family.
    prefix: &'static str,
    /// The newest release the family publishes, the one its filtered listing leads with.
    head: &'static str,
    /// The next release the family would publish on the head's own line, which it has not:
    /// the label just past the head.
    next_patch: &'static str,
    /// The first release of the line after the head's, which the family has not published
    /// either.
    next_line: &'static str,
}

/// Every family, at the newest release it publishes.
///
/// SOURCE: the release listing each family is published through — the Amazon EMR Release
/// Guide's release-version table for the `emr-<major>.<minor>.<patch>` series, and the Spark
/// family's own listing, the same sources `state::RELEASE_LINES` and
/// `state::SPARK_RELEASE_LINES` record. The rows differ along the family (each series of the
/// numeric form and the family carrying a prefix of its own), and so along the FORM of the
/// head's label and the component the release past it moves on.
const FAMILY_HEADS: &[FamilyHead] = &[
    FamilyHead {
        prefix: "emr-4",
        head: "emr-4.9.6",
        next_patch: "emr-4.9.7",
        next_line: "emr-4.10.0",
    },
    FamilyHead {
        prefix: "emr-5",
        head: "emr-5.36.2",
        next_patch: "emr-5.36.3",
        next_line: "emr-5.37.0",
    },
    FamilyHead {
        prefix: "emr-6",
        head: "emr-6.15.0",
        next_patch: "emr-6.15.1",
        next_line: "emr-6.16.0",
    },
    FamilyHead {
        prefix: "emr-7",
        head: "emr-7.14.0",
        next_patch: "emr-7.14.1",
        next_line: "emr-7.15.0",
    },
    FamilyHead {
        // The family whose labels are NOT of the `emr-<major>.<minor>.<patch>` form: it
        // carries a prefix of its own, and its head is as much a release a client picks from
        // the catalog as the head of any series.
        prefix: "emr-spark",
        head: "emr-spark-8.2.0",
        next_patch: "emr-spark-8.2.1",
        next_line: "emr-spark-8.3.0",
    },
];

#[tokio::test]
async fn every_family_publishes_its_newest_release_and_nothing_past_it() {
    let emr = Emr::new();
    let (catalog, _) = walk(&emr, "no filters", json!({})).await;

    for row in FAMILY_HEADS {
        let case = format!("Prefix={:?}", row.prefix);
        let (reported, _) = walk(&emr, &case, json!({ "Filters": { "Prefix": row.prefix } })).await;

        // The family leads with the newest release it publishes, and the unfiltered catalog
        // publishes that same release — a filter narrows the catalog, it never adds to it.
        assert_eq!(
            reported.first().map(String::as_str),
            Some(row.head),
            "case {case}: the family leads with the newest release it publishes, got \
             {reported:?}"
        );
        assert!(
            catalog.contains(&row.head.to_string()),
            "case {case}: the unfiltered catalog publishes the family's head {:?}, got \
             {catalog:?}",
            row.head
        );

        // What the head IS, read back through the operation that reports one release.
        let described = emr
            .ok("DescribeReleaseLabel", json!({ "ReleaseLabel": row.head }))
            .await;
        assert_eq!(
            at(&described, &["ReleaseLabel"]).as_str(),
            Some(row.head),
            "case {case}: the catalog describes the release it leads with, got {described}"
        );
        assert!(
            at(&described, &["Applications"])
                .as_array()
                .is_some_and(|applications| !applications.is_empty()),
            "case {case}: the family's head bundles applications, got {described}"
        );

        // One release past the head — on its line and on the next — is published by neither
        // the listing nor the description.
        for past_head in [row.next_patch, row.next_line] {
            assert!(
                !reported.contains(&past_head.to_string()),
                "case {case}: {past_head:?} is past the family's head, got {reported:?}"
            );
            let (status, payload) = emr
                .call("DescribeReleaseLabel", json!({ "ReleaseLabel": past_head }))
                .await;
            assert_refused(past_head, status, &payload, "InvalidRequestException");
        }
    }
}
