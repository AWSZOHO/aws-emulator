// SPDX-License-Identifier: CC0-1.0

//! The default-quota catalog of a `ServiceCode` is that service's published catalog EXACTLY:
//! every `QuotaCode` the service publishes answers a row of its own quota, and a code it
//! publishes no quota under answers no row at all.
//!
//! The rule, in both directions, because a catalog can be wrong either way:
//!
//! * MEMBERSHIP IN — a `QuotaCode` the service publishes resolves, under that `ServiceCode`,
//!   to a row carrying the `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota` and
//!   `Description` of the quota published under THAT code. A code that resolves to nothing
//!   makes a quota that exists in AWS look nonexistent.
//! * MEMBERSHIP OUT — a `QuotaCode` the service publishes NO quota under resolves to no row
//!   in the listing, and the single read of the pair is refused with the modelled
//!   `NoSuchResourceException`. A row served under such a code makes a catalog audit report a
//!   quota AWS does not publish for that service, which fails a catalog-equality check from
//!   the other side.
//!
//! Both halves are asserted through the listing, through the single
//! `GetAWSDefaultServiceQuota` read (which returns the same record), and through
//! `RequestServiceQuotaIncrease`, the client-visible consequence of `Adjustable`.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! `ServiceCode` below, which states which quota each `QuotaCode` publishes and the
//! `QuotaName`, `Value`, `Unit`, `Adjustable` and `Description` published under it, as
//! `src/state/quota_rows/{redshift,s3}.rs` carries them. The `Description` is a requirement
//! as the owning service words it, down to the qualifier that tells one counted population
//! from another, so every row pins it.
//!
//! The table spans what the rule generalises over rather than one recording's row: two
//! service codes; a plane of the ACCOUNT beside a plane of one CLUSTER, of one NODE TYPE and
//! of one STORAGE CLASS; `None` beside a `Megabytes` unit; adjustable rows beside hard
//! limits; limits from 2 to 200 000; a quota whose name differs from a sibling's only by the
//! node type or the cluster shape in it; and rows this issue never cited (the 4xlarge and
//! 16xlarge table planes, the Glacier retrieval rate).
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`) is the
//! one `quota_workflow.rs` owns; the refusal reader is `no_such_quota_wording.rs`'s.

use serde_json::{json, Value};

use crate::no_such_quota_wording::no_such_resource_message;
use crate::quota_workflow::{client, codes_publishing, default_quotas_by_code, emulator};

/// The sentence this service states a `(ServiceCode, QuotaCode)` pair it holds no quota
/// under in, written out here rather than read from the crate so a change to the constant
/// this suite shares with the refusal-wording suite cannot quietly change what it asserts.
///
/// SOURCE: the recorded `NoSuchResourceException` of a call naming a pair the catalog does
/// not hold, as `no_such_quota_wording.rs` pins it for every operation that resolves one.
const UNHELD_PAIR_WORDING: &str = "The request failed because the specified quota and service \
                                   do not exist.";

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    description: &'static str,
}

/// The rows this suite pins.
///
/// SOURCE: the recorded default-quota listing of `redshift` and of `s3`.
fn rows() -> Vec<Row> {
    vec![
        // redshift — the TABLE planes of the cluster node types, one row per type (and, for
        // the type whose limit depends on it, per cluster shape). Their names differ only in
        // the type they name, so a row bound to a neighbour's code would pass every other
        // check: the limits are what tells them apart.
        Row {
            service_code: "redshift",
            quota_code: "L-D8ECCA81",
            quota_name: "Tables for 8xlarge cluster node type",
            value: 200_000.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of tables for the 8xlarge cluster node type.",
        },
        Row {
            service_code: "redshift",
            quota_code: "L-A4D89F59",
            quota_name: "Tables for xlarge cluster node type",
            value: 9900.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of tables for the xlarge cluster node type.",
        },
        Row {
            service_code: "redshift",
            quota_code: "L-01DE90DD",
            quota_name: "Tables for xlplus cluster node type with a single-node cluster",
            value: 9900.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of tables for the xlplus cluster node type with \
                          a single-node cluster.",
        },
        // A row this issue never cited, the sibling of the three above: the rule is about the
        // class rather than about the codes that diverged.
        Row {
            service_code: "redshift",
            quota_code: "L-FA4166C9",
            quota_name: "Tables for 16xlarge cluster node type",
            value: 200_000.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of tables for the 16xlarge cluster node type.",
        },
        // redshift — the NODE plane of the ACCOUNT across every database instance it holds,
        // beside the node plane of ONE cluster: two planes of the same counted thing, one
        // adjustable and one a hard limit of the node type.
        Row {
            service_code: "redshift",
            quota_code: "L-F9D462EE",
            quota_name: "Nodes",
            value: 200.0,
            unit: "None",
            adjustable: true,
            description: "The maximum number of nodes across all database instances for this \
                          account in the current AWS Region.",
        },
        Row {
            service_code: "redshift",
            quota_code: "L-BB966966",
            quota_name: "Nodes in a cluster",
            value: 128.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of nodes that you can allocate to a cluster, \
                          based on the cluster's node type.",
        },
        // redshift — the IAM ROLES one cluster may carry so the service may reach other AWS
        // services with them.
        Row {
            service_code: "redshift",
            quota_code: "L-7C6A532D",
            quota_name: "Cluster IAM roles for Amazon Redshift to access other AWS services",
            value: 50.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of IAM roles that you can associate with a \
                          cluster to authorize Amazon Redshift to access other AWS services \
                          for the user that owns the cluster and IAM roles.",
        },
        // redshift — the snapshot plane of the account. Its sentence names the population it
        // counts: the USER snapshots, not the automated ones, which is what a
        // snapshot-retention planner compares its own count against.
        Row {
            service_code: "redshift",
            quota_code: "L-2E428669",
            quota_name: "Snapshots",
            value: 700.0,
            unit: "None",
            adjustable: true,
            description: "The maximum number of user snapshots for this account in the \
                          current AWS Region.",
        },
        // redshift — a plane MEASURED in megabytes rather than counted.
        Row {
            service_code: "redshift",
            quota_code: "L-4D30B127",
            quota_name: "Single row size when loading by COPY",
            value: 4.0,
            unit: "Megabytes",
            adjustable: false,
            description: "The maximum size of a single row when loading by using the COPY \
                          command.",
        },
        // s3 — the two S3 Glacier planes of the storage class: the random restore requests it
        // serves per stored petabyte per day, and the provisioned capacity units an account
        // may buy. Both are published as hard limits, so no increase can be asked for either.
        Row {
            service_code: "s3",
            quota_code: "L-BB883139",
            quota_name: "S3 Glacier: Number of random restore requests.",
            value: 35.0,
            unit: "None",
            adjustable: false,
            description: "The number of random restore requests from S3 Glacier storage \
                          class per PiB stored per day.",
        },
        Row {
            service_code: "s3",
            quota_code: "L-DEDCCF9D",
            quota_name: "S3 Glacier: Provisioned capacity units",
            value: 2.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of S3 Glacier storage class provisioned \
                          capacity units available to purchase per account.",
        },
        // A Glacier row this issue never cited, whose sentence counts the requests of the
        // whole ACCOUNT rather than of one storage class.
        Row {
            service_code: "s3",
            quota_code: "L-1923B91D",
            quota_name: "S3 Glacier: Retrieval request rate per second.",
            value: 1000.0,
            unit: "None",
            adjustable: false,
            description: "The maximum number of retrieval requests per second allowed per \
                          account.",
        },
    ]
}

/// The pairs whose `ServiceCode` the catalog publishes and whose `QuotaCode` that service
/// publishes NO quota under, as `(case, ServiceCode, QuotaCode)`.
///
/// SOURCE: the recorded default-quota listing of each `ServiceCode`, which returns no row
/// under these codes. The last two are codes another service publishes, which is the case a
/// catalog keyed on the code alone rather than on the pair would get wrong.
const UNPUBLISHED_PAIRS: &[(&str, &str, &str)] = &[
    (
        "a code the s3 catalog publishes no general-purpose-bucket plane under",
        "s3",
        "L-DC2B2D3D",
    ),
    (
        "a redshift code the s3 catalog does not publish",
        "s3",
        "L-D8ECCA81",
    ),
    (
        "an s3 code the redshift catalog does not publish",
        "redshift",
        "L-BB883139",
    ),
];

/// The members of `quota` this suite pins, as one comparable value.
fn pinned_members(quota: &Value) -> Value {
    json!({
        "QuotaName": quota["QuotaName"],
        "Value": quota["Value"],
        "Unit": quota["Unit"],
        "Adjustable": quota["Adjustable"],
        "GlobalQuota": quota["GlobalQuota"],
        "Description": quota["Description"],
    })
}

/// What the pinned members of `row` must read.
fn expected_members(row: &Row) -> Value {
    json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
        "Description": row.description,
    })
}

/// Every pinned code resolves to its own quota's row in the published catalog, and the quota
/// it publishes is published under that one code and no other.
#[tokio::test]
async fn a_published_code_resolves_to_its_own_quota_in_the_listing() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region and the rule is about the
    // catalog rather than about one Region's view of it.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in ["redshift", "s3"] {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let quota = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got \
                         none among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });

                assert_eq!(
                    pinned_members(quota),
                    expected_members(row),
                    "case {case}: expected the quota published under this code, got {quota}"
                );
                assert_eq!(
                    quota["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS default quota's ARN names the Region, the service \
                     code and the quota code, got {quota}"
                );

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );
            }
        }
    }
}

/// The single read returns the record the listing carries, for every pinned code.
#[tokio::test]
async fn the_single_read_returns_the_record_the_listing_carries() {
    let engine = emulator();
    let region = "ap-northeast-1";
    let caller = client(&engine, region);

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let default = caller.ok("GetAWSDefaultServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            pinned_members(&default),
            expected_members(&row),
            "case {case}: the single read returns the quota published under the code, got \
             {default}"
        );

        let listed = default_quotas_by_code(&caller, row.service_code).await;
        assert_eq!(
            listed.get(row.quota_code),
            Some(&default),
            "case {case}: the listing carries the record the single read returned, got {:?}",
            listed.get(row.quota_code)
        );
    }
}

/// The other half of membership: a `QuotaCode` the service publishes no quota under answers
/// no row in its listing, and the single read of the pair is refused.
#[tokio::test]
async fn a_code_the_service_publishes_nothing_under_answers_no_row() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");

    for (case, service_code, quota_code) in UNPUBLISHED_PAIRS {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !catalog.contains_key(*quota_code),
            "case {case}: {service_code} publishes no row under {quota_code}, got {:?}",
            catalog.get(*quota_code)
        );

        let pair = json!({"ServiceCode": service_code, "QuotaCode": quota_code});
        let message =
            no_such_resource_message(&caller, case, "GetAWSDefaultServiceQuota", &pair).await;
        assert_eq!(
            message, UNHELD_PAIR_WORDING,
            "case {case}: expected the service's sentence for a pair it holds no quota \
             under, got {message:?}"
        );
    }
}

/// `Adjustable` governs whether an increase can be asked for the code at all: a row this
/// service publishes as a hard limit refuses one, an adjustable row records it.
#[tokio::test]
async fn adjustability_governs_whether_an_increase_is_accepted() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let request = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            // Above the published default, so the refusal under test is the adjustability
            // one rather than the "not above the value in force" one.
            "DesiredValue": row.value * 2.0,
        });

        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", request).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    recorded["QuotaCode"].clone(),
                    recorded["DesiredValue"].clone()
                ),
                (json!(row.quota_code), json!(row.value * 2.0)),
                "case {case}: an adjustable quota records the increase for its own code, got \
                 {recorded}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", request).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}
