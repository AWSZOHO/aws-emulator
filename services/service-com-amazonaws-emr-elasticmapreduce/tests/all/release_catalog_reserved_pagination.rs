// SPDX-License-Identifier: CC0-1.0

//! What `DescribeReleaseLabel` answers for the release catalog, and what a RESERVED
//! pagination member does to that answer — over the wire, through `POST /` with
//! `X-Amz-Target: ElasticMapReduce.DescribeReleaseLabel` and an `awsJson1_1` body.
//!
//! Three rules are asserted here, each over a SET of inputs rather than one call:
//!
//! 1. A pagination member the model documents as reserved ("Reserved for future use.
//!    Currently set to null.", `DescribeReleaseLabelInput$MaxResults`) decides nothing: the
//!    call is answered, with the complete catalog, whatever value the member carries — the
//!    band the model declares on `MaxResultsNumber` is not a bound on the request for this
//!    read, which pages nothing.
//! 2. An application's version is the one the release LINE carries, so a new MAJOR series
//!    does not by itself bump a version: the first release of a series reports what the line
//!    before it published until the catalog records a new version, and the application set a
//!    release reports is the set that series publishes.
//! 3. `AvailableOSReleases` is the Amazon Linux generation the requested release is built on,
//!    newest release first, with the generation's CURRENT release at the head.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr};

/// Values of the reserved `MaxResults` member, spanning both bounds of the `@range` its
/// target declares (`MaxResultsNumber`, `range 1..100`:
/// `smithy_query(query="operation", operation="DescribeReleaseLabel")`), one past each bound,
/// values far outside it, a negative one and the widest value the modelled integer carries.
const RESERVED_PAGE_SIZES: &[i64] = &[
    1,
    50,
    100,
    0,
    -1,
    101,
    1_000,
    i32::MAX as i64,
    i32::MIN as i64,
];

/// Release labels the reserved-member rule is asserted on: one release of each Amazon EMR
/// major series the catalog publishes, so the rule is not read off one generation.
const DESCRIBED_LABELS: &[&str] = &["emr-5.36.2", "emr-6.15.0", "emr-7.0.0", "emr-7.9.0"];

/// One row of the version rule: a release label, and `(application, version)` pairs that
/// release must report.
///
/// SOURCE: the Amazon EMR Release Guide's "Application versions" tables, the same source
/// `state::APPLICATION_CATALOG` records. The rows span the boundary between the 6.x and 7.x
/// series on the applications whose version does NOT change across it (`Presto`, `ZooKeeper`,
/// `Hive`) beside ones that do (`Spark`, `Flink`, `Iceberg`), and include the CloudWatch
/// agent, which the 7.x series publishes and the 6.x series does not.
const VERSION_ROWS: &[(&str, &[(&str, &str)])] = &[
    (
        "emr-6.15.0",
        &[
            ("Presto", "0.283"),
            ("ZooKeeper", "3.5.10"),
            ("Hive", "3.1.3"),
            ("Spark", "3.4.1"),
            ("Flink", "1.17.1"),
            ("Iceberg", "1.4.0"),
        ],
    ),
    (
        "emr-7.0.0",
        &[
            ("AmazonCloudWatchAgent", "1.300031.1"),
            ("Presto", "0.283"),
            ("ZooKeeper", "3.5.10"),
            ("Hive", "3.1.3"),
            ("Spark", "3.5.0"),
            ("Flink", "1.18.0"),
            ("Iceberg", "1.4.2"),
        ],
    ),
    (
        "emr-7.5.0",
        &[
            ("AmazonCloudWatchAgent", "1.300031.1"),
            ("Presto", "0.284"),
            ("ZooKeeper", "3.9.1"),
            ("Spark", "3.5.2"),
        ],
    ),
];

/// Applications the 6.x series does NOT publish: the CloudWatch agent arrives with the 7.x
/// series, so a release of an earlier series reports no such application at all.
const ABSENT_BEFORE_THE_SEVEN_SERIES: &[(&str, &str)] = &[
    ("emr-6.15.0", "AmazonCloudWatchAgent"),
    ("emr-5.36.2", "AmazonCloudWatchAgent"),
];

/// The `(Name, Version)` pairs `DescribeReleaseLabel` reports for `body`'s release, with the
/// call asserted to be ANSWERED (HTTP 200) and the whole answer handed back.
async fn described(emr: &Emr, body: Value) -> Value {
    emr.ok("DescribeReleaseLabel", body).await
}

fn applications(case: &str, payload: &Value) -> Vec<(String, String)> {
    at(payload, &["Applications"])
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Applications list, got {payload}"))
        .iter()
        .map(|application| {
            (
                at(application, &["Name"]).as_str().unwrap_or_default().to_string(),
                at(application, &["Version"]).as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn os_releases(case: &str, payload: &Value) -> Vec<String> {
    at(payload, &["AvailableOSReleases"])
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an AvailableOSReleases list, got {payload}")
        })
        .iter()
        .map(|release| at(release, &["Label"]).as_str().unwrap_or_default().to_string())
        .collect()
}

/// THE RULE: the reserved `MaxResults` neither trims the answer nor fails the call. Every
/// value — inside the modelled band, outside it, negative — is answered with exactly the
/// answer the same request without the member gets.
#[tokio::test]
async fn a_reserved_max_results_neither_trims_the_answer_nor_fails_the_call() {
    let emr = Emr::new();
    for label in DESCRIBED_LABELS {
        let baseline = described(&emr, json!({ "ReleaseLabel": label })).await;
        let applications_in_full = applications(label, &baseline).len();
        let releases_in_full = os_releases(label, &baseline).len();
        assert!(
            applications_in_full > 1 && releases_in_full > 1,
            "case {label:?}: the catalog entry must hold more than one of each for a page size \
             to be able to trim it, got {applications_in_full} applications and \
             {releases_in_full} Amazon Linux releases"
        );

        for max_results in RESERVED_PAGE_SIZES {
            let case = format!("{label} with MaxResults={max_results}");
            let payload = described(
                &emr,
                json!({ "ReleaseLabel": label, "MaxResults": max_results }),
            )
            .await;
            assert_eq!(
                payload, baseline,
                "case {case:?}: a reserved page size decides nothing, so the answer must be \
                 the whole catalog entry, got {payload}"
            );
            assert!(
                at(&payload, &["NextToken"]).is_null(),
                "case {case:?}: NextToken is reserved and reported as null, got {payload}"
            );
        }

        // The reserved `NextToken` beside it is the same rule: a value this read never
        // issued still answers the whole entry.
        let case = format!("{label} with NextToken");
        let payload = described(
            &emr,
            json!({ "ReleaseLabel": label, "NextToken": "a-token-no-page-issued", "MaxResults": 101 }),
        )
        .await;
        assert_eq!(
            payload, baseline,
            "case {case:?}: both reserved members decide nothing, got {payload}"
        );
    }
}

/// THE RULE: a release reports the version its LINE carries, so the first release of a major
/// series reports what the line before it published until the catalog records a new version.
#[tokio::test]
async fn an_application_version_follows_the_release_line_across_a_major_series() {
    let emr = Emr::new();
    for (label, expected) in VERSION_ROWS {
        let payload = described(&emr, json!({ "ReleaseLabel": label })).await;
        let reported = applications(label, &payload);
        for (name, version) in *expected {
            let found = reported
                .iter()
                .find(|(reported_name, _)| reported_name == name)
                .map(|(_, reported_version)| reported_version.as_str());
            assert_eq!(
                found,
                Some(*version),
                "case {label:?}: expected {name} {version}, got {found:?} in {reported:?}"
            );
        }
    }

    for (label, absent) in ABSENT_BEFORE_THE_SEVEN_SERIES {
        let payload = described(&emr, json!({ "ReleaseLabel": label })).await;
        let reported = applications(label, &payload);
        let found = reported.iter().find(|(name, _)| name == absent);
        assert!(
            found.is_none(),
            "case {label:?}: that release publishes no {absent}, got {found:?}"
        );
    }
}

/// THE RULE, read through a second operation: what a release reports it bundles is what a
/// cluster launched on it installs — one catalog, one derivation.
#[tokio::test]
async fn a_cluster_installs_the_versions_its_release_reports() {
    let emr = Emr::new();
    for label in ["emr-7.0.0", "emr-6.15.0"] {
        let payload = described(&emr, json!({ "ReleaseLabel": label })).await;
        let reported = applications(label, &payload);
        let requested: Vec<Value> = reported
            .iter()
            .map(|(name, _)| json!({ "Name": name }))
            .collect();
        let cluster_id = emr
            .run_job_flow(json!({
                "Name": format!("catalog-{label}"),
                "ReleaseLabel": label,
                "Applications": requested,
                "JobFlowRole": crate::job_flow_lifecycle::INSTANCE_PROFILE,
                "ServiceRole": crate::job_flow_lifecycle::SERVICE_ROLE,
                "Instances": {
                    "InstanceCount": 1,
                    "MasterInstanceType": "m5.xlarge",
                    "KeepJobFlowAliveWhenNoSteps": true,
                },
            }))
            .await;
        let cluster = emr.describe_cluster(&cluster_id).await;
        let installed: Vec<(String, String)> = at(&cluster, &["Applications"])
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {label:?}: DescribeCluster must report Applications, got {cluster}")
            })
            .iter()
            .map(|application| {
                (
                    at(application, &["Name"]).as_str().unwrap_or_default().to_string(),
                    at(application, &["Version"]).as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(
            installed, reported,
            "case {label:?}: a cluster installs what its release reports, got {installed:?}"
        );
    }
}

/// THE RULE: `AvailableOSReleases` is the requested release's own Amazon Linux generation,
/// newest first, and the head of it is the generation's CURRENT release — the label a client
/// reads off the top to pin the newest supported Amazon Linux release.
#[tokio::test]
async fn the_newest_amazon_linux_release_of_the_generation_is_served_first() {
    let emr = Emr::new();
    // (case, label, the generation's prefix)
    for (label, prefix) in [("emr-6.15.0", "2.0."), ("emr-7.0.0", "2023."), ("emr-7.9.0", "2023.")]
    {
        let payload = described(&emr, json!({ "ReleaseLabel": label })).await;
        let offered = os_releases(label, &payload);
        assert!(
            offered.len() > 1,
            "case {label:?}: a release offers the Amazon Linux releases of its generation, got \
             {offered:?}"
        );
        // Every label is of that generation, in the documented dotted release-note form,
        // and the list descends by the release each label names.
        let built = |label: &str| -> (u32, u32) {
            let (before_build, build) = label
                .rsplit_once('.')
                .unwrap_or_else(|| panic!("case {label:?}: a label carries a build"));
            let (_, date) = before_build
                .rsplit_once('.')
                .unwrap_or_else(|| panic!("case {label:?}: a label carries a build date"));
            (
                date.parse().unwrap_or_else(|_| {
                    panic!("case {label:?}: a build date is eight digits, got {date:?}")
                }),
                build.parse().unwrap_or_else(|_| {
                    panic!("case {label:?}: a build is a number, got {build:?}")
                }),
            )
        };
        let mut previous: Option<(u32, u32)> = None;
        for release in &offered {
            assert!(
                release.starts_with(prefix),
                "case {label:?}: expected a {prefix} generation label, got {release:?}"
            );
            let published = built(release);
            if let Some(previous) = previous {
                assert!(
                    published < previous,
                    "case {label:?}: expected newest first, got {published:?} after {previous:?} \
                     in {offered:?}"
                );
            }
            previous = Some(published);
        }
        let newest = offered
            .iter()
            .map(|release| built(release))
            .max()
            .expect("a non-empty list has a newest release");
        assert_eq!(
            offered.first().map(|release| built(release)),
            Some(newest),
            "case {label:?}: the generation's current release is served first, got {offered:?}"
        );
    }

    // Two releases of the SAME generation offer the same releases, and two of different
    // generations share none: the list is the generation's, not the release's own table.
    let seven_zero = os_releases(
        "emr-7.0.0",
        &described(&emr, json!({ "ReleaseLabel": "emr-7.0.0" })).await,
    );
    let seven_nine = os_releases(
        "emr-7.9.0",
        &described(&emr, json!({ "ReleaseLabel": "emr-7.9.0" })).await,
    );
    assert_eq!(
        seven_zero, seven_nine,
        "case \"emr-7.0.0 vs emr-7.9.0\": two releases of one generation offer the same Amazon \
         Linux releases"
    );
    let six_fifteen = os_releases(
        "emr-6.15.0",
        &described(&emr, json!({ "ReleaseLabel": "emr-6.15.0" })).await,
    );
    let shared: Vec<&String> = six_fifteen
        .iter()
        .filter(|release| seven_zero.contains(release))
        .collect();
    assert!(
        shared.is_empty(),
        "case \"emr-6.15.0 vs emr-7.0.0\": two generations share no Amazon Linux release, got \
         {shared:?}"
    );
}
