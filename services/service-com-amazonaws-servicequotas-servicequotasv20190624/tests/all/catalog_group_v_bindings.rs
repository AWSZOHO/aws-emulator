// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the `docdb-elastic`, `ec2fastlaunch`, `eks-mcp`,
//! `elemental-inference`, `emr-containers`, `entityresolution`, `evidently`, `evs`,
//! `fargate` and `frauddetector` catalogs publish, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports ONE row per quota
//! AWS publishes for that service, and the row served under a `QuotaCode` carries that
//! quota's own published `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//! `Period`, `UsageMetric` and `Description`. A quota the service publishes that answers no
//! code at all makes a limit a client reads by `QuotaCode` look nonexistent, and a row that
//! publishes no sentence makes a quota AWS describes look undescribed: both are faults these
//! rows close.
//!
//! The rows below span what the rule generalises over rather than one recorded response: ten
//! service codes; counted account planes beside per-resource planes, per-API throttle rates
//! and vCPU counts; the `None` unit beside `Count`, `Gigabytes` and `Kilobytes`; adjustable
//! rows beside hard limits; rows metered by their own `AWS/Usage` call count, by a resource
//! count and by nothing at all; limits from 1 to 1024; and rows that publish AWS's own
//! sentence beside rows whose own sentence no source available here states.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the ten
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes each row
//! from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for
//! the `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is the
//! one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, classed_resource_count, client, codes_publishing, default_quotas_by_code, emulator,
    pinned_sentence, published_row, resource_count, served_facts, PublishedRow,
    DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` series one Fargate CAPACITY CLASS's vCPU count is published in: the count
/// is of the vCPUs themselves, with the capacity model carried by the usage `Class` beside
/// them, so a client reading vCPU headroom queries that dimension pair.
///
/// SOURCE: AWS's published usage-metric query for the Fargate vCPU quotas and the
/// `MetricDimensions` the recorded listing of `fargate` carries on those two rows.
const fn capacity_vcpu_count(
    usage_service: &'static str,
    capacity_class: &'static str,
) -> crate::quota_workflow::Metric {
    classed_resource_count(usage_service, capacity_class, "vCPU")
}

/// The ten catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "docdb-elastic",
    "ec2fastlaunch",
    "eks-mcp",
    "elemental-inference",
    "emr-containers",
    "entityresolution",
    "evidently",
    "evs",
    "fargate",
    "frauddetector",
];

/// The `AWS/Usage` display names these three services publish their usage under, which are
/// the `Service` dimension of every metered row below. They are the dimension VALUE a client
/// puts in the query that reads the usage, never the `ServiceCode`.
const EMR_CONTAINERS_USAGE: &str = "EMR Containers";
const FARGATE_USAGE: &str = "Fargate";
const EVS_USAGE: &str = "Amazon Elastic VMware Service";

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // docdb-elastic — the account's manual-snapshot and vCPU planes, published as
        // adjustable, beside the TAG plane of one resource, published as a hard limit: each
        // with the sentence AWS publishes under its own code.
        published_row("docdb-elastic", "L-00CE4D32", "Manual cluster snapshots", 20.0)
            .describe("The maximum number of manual snapshots"),
        published_row(
            "docdb-elastic",
            "L-BA054AA8",
            "Elastic clusters vCPU limit",
            1024.0,
        )
        .describe(
            "The maximum number of vCPUs summed across all Elastic Clusters in the current \
             region",
        ),
        published_row("docdb-elastic", "L-A5B61A35", "Tags per resource", 50.0)
            .fixed()
            .describe("Each resource can have a maximum of 50 tags"),
        // ec2fastlaunch — the pre-provisioning concurrency plane of the feature, a counted
        // account plane published as adjustable whose own sentence no source available here
        // states.
        published_row(
            "ec2fastlaunch",
            "L-DC79B53E",
            "Parallel instance launches",
            40.0,
        ),
        // eks-mcp — the sustained request rate and the burst beside it, both published as
        // hard limits with the sentence that names which of the two planes the row is.
        published_row("eks-mcp", "L-87AD797A", "Rate of EKS MCP requests", 2.0)
            .fixed()
            .describe(
                "The maximum number of requests per second (sustained rate) that can be made \
                 to the EKS MCP service APIs.",
            ),
        published_row(
            "eks-mcp",
            "L-C59CF311",
            "Burst rate of EKS MCP requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of requests per second (burst rate) that can be made to EKS \
             MCP service.",
        ),
        // elemental-inference — two rows of this service's BURST class, counted in the
        // `Count` unit this service publishes a counted plane in and published as hard
        // limits: the feed disassociation and the metadata read.
        published_row(
            "elemental-inference",
            "L-E456C39C",
            "Request rate for DisassociateFeed, in a burst",
            30.0,
        )
        .fixed()
        .unit("Count"),
        published_row(
            "elemental-inference",
            "L-AEBDDE2A",
            "Request rate for GetMetadata, in a burst",
            5.0,
        )
        .fixed()
        .unit("Count"),
        // emr-containers — two SUSTAINED rates of this service's API-throttle class, each
        // metered by that operation's own `AWS/Usage` call count and published over no window
        // of its own: the managed-endpoint read and the job-run cancellation. The BURST
        // allowance of the job submission is pinned by `catalog_group_b_row_members.rs`,
        // which owns that row, so it is not pinned twice.
        published_row(
            "emr-containers",
            "L-BA261527",
            "DescribeManagedEndpoint API throttle rate quota",
            5.0,
        )
        .metered(call_count(
            EMR_CONTAINERS_USAGE,
            "DescribeManagedEndpoint",
        )),
        published_row(
            "emr-containers",
            "L-64915D20",
            "CancelJobRun API throttle rate quota",
            1.0,
        )
        .metered(call_count(EMR_CONTAINERS_USAGE, "CancelJobRun")),
        // entityresolution — two of the account's resource planes, published as adjustable
        // counts with no window and no usage series.
        published_row("entityresolution", "L-60DAF647", "Matching workflows", 10.0),
        published_row("entityresolution", "L-FBA1B7BB", "ID namespaces", 10.0),
        // evidently — the RUNNING launches of one project, and the single-feature evaluation
        // rate of the account.
        published_row(
            "evidently",
            "L-DA4D659A",
            "Running launches per project",
            50.0,
        ),
        published_row(
            "evidently",
            "L-4F58F1DC",
            "Rate of EvaluateFeature requests",
            1000.0,
        ),
        // evs — the hosts ONE environment may hold, and the environments the account may
        // hold.
        published_row("evs", "L-96A49955", "Host count per EVS environment", 5.0)
            .describe(
                "Maximum number of Hosts that can be provisioned within a single EVS environment",
            )
            .period(5, "MINUTE")
            .metered(resource_count(EVS_USAGE, "Host")),
        published_row("evs", "L-27E780D9", "Environment count per AWS account", 3.0)
            .describe(
                "The maximum number of EVS environments that can be created in this account in \
                 the current Region.",
            )
            .period(5, "MINUTE")
            .metered(resource_count(EVS_USAGE, "Environment")),
        // fargate — the vCPU planes of the two capacity models, each metered by the
        // `AWS/Usage` resource count CloudWatch publishes that model's vCPUs under and
        // published over no window of its own.
        published_row(
            "fargate",
            "L-3032A538",
            "Fargate On-Demand vCPU resource count",
            6.0,
        )
        .metered(capacity_vcpu_count(FARGATE_USAGE, "Standard/OnDemand")),
        published_row(
            "fargate",
            "L-36FBB829",
            "Fargate Spot vCPU resource count",
            6.0,
        )
        .metered(capacity_vcpu_count(FARGATE_USAGE, "Standard/Spot")),
        // frauddetector — the account's MODEL plane beside the two planes this service
        // publishes as a SIZE, each in the unit it is measured in: all three hard limits.
        published_row("frauddetector", "L-A499790A", "Models per account", 50.0).fixed(),
        published_row("frauddetector", "L-FD6E2577", "Training data size", 5.0)
            .fixed()
            .unit("Gigabytes"),
        published_row(
            "frauddetector",
            "L-B866C3AA",
            "Size of GetPrediction requests",
            256.0,
        )
        .fixed()
        .unit("Kilobytes"),
    ]
}

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing and through the single default read alike —
/// and it is published under that one code only.
#[tokio::test]
async fn every_published_quota_of_group_v_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });
                let wanted = row.expected_facts();
                assert_eq!(
                    served_facts(listed),
                    wanted,
                    "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {listed}"
                );
                match pinned_sentence(row) {
                    Some(sentence) => {
                        assert_eq!(
                            listed["Description"],
                            json!(sentence),
                            "case {case}: expected the text published under this code \
                             {sentence:?}, got {listed}"
                        );
                        assert!(
                            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a published text fits the modelled bound, got {} \
                             characters",
                            sentence.chars().count()
                        );
                    }
                    // No source available here states this row's own sentence, so nothing
                    // about its text is pinned beyond the modelled bound it must fit if the
                    // row publishes one at all.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            served.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a served sentence fits the modelled bound, got {} \
                             characters",
                            served.chars().count()
                        );
                    }
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
            }
        }
    }
}

/// RULE: a code read out of the default catalog is the key the value in force resolves under,
/// and `Adjustable` governs whether an increase may be asked for it at all — the
/// client-visible consequence of the member.
#[tokio::test]
async fn the_applied_read_and_an_increase_follow_the_published_row() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaCode"].clone(),
                applied["QuotaName"].clone(),
                applied["Value"].clone()
            ),
            (
                json!(row.quota_code),
                json!(row.quota_name),
                json!(row.value)
            ),
            "case {case}: the applied read resolves the same quota at its published default, got \
             {applied}"
        );

        let increase = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            // Above the published default, so the only refusal under test is the
            // adjustability one.
            "DesiredValue": row.value * 2.0,
        });
        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", increase).await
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
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", increase).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}

/// RULE over the WHOLE catalog of each of these services rather than the pinned rows: each of
/// these service codes publishes a NON-EMPTY default-quota set whose every row is reachable
/// under its own code — the single default read returns the record the listing carries, the
/// ARN names that code, and no two rows of one catalog publish the same quota — so a code a
/// client reads out of the listing is a usable key rather than a label.
#[tokio::test]
async fn every_row_of_these_catalogs_is_reachable_under_its_own_code() {
    let engine = emulator();
    let region = "eu-west-1";
    let caller = client(&engine, region);

    for service_code in SERVICE_CODES {
        // `default_quotas_by_code` refuses an empty catalog, which is the fault the
        // `ec2fastlaunch` and `evs` rows close.
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let mut names: Vec<&str> = Vec::new();
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            assert_eq!(
                quota["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{service_code}/{code}"
                )),
                "case {case}: a row's ARN names the Region, the service code and its own quota \
                 code, got {quota}"
            );

            let pair = json!({"ServiceCode": service_code, "QuotaCode": code});
            let single = caller
                .ok("GetAWSDefaultServiceQuota", pair.clone())
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, quota,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );

            let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
            assert_eq!(
                (
                    applied["QuotaCode"].clone(),
                    applied["QuotaName"].clone(),
                    applied["Value"].clone()
                ),
                (
                    quota["QuotaCode"].clone(),
                    quota["QuotaName"].clone(),
                    quota["Value"].clone()
                ),
                "case {case}: the applied read resolves the same quota at its published default, \
                 got {applied}"
            );
            names.push(quota["QuotaName"].as_str().unwrap_or_default());
        }

        let published = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            published,
            "case {service_code}: a quota is published under one code only, got {published} rows \
             naming {} quotas",
            names.len()
        );
    }
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly drop
/// out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let table = rows();
    let mut services: Vec<&str> = table.iter().map(|row| row.service_code).collect();
    services.sort_unstable();
    services.dedup();
    let mut units: Vec<&str> = table.iter().map(|row| row.unit).collect();
    units.sort_unstable();
    units.dedup();
    let mut names: Vec<&str> = table.iter().map(|row| row.quota_name).collect();
    names.sort_unstable();
    names.dedup();
    let mut metrics: Vec<&str> = table
        .iter()
        .filter_map(|row| row.metric.as_ref())
        .map(|metric| metric.metric_name)
        .collect();
    metrics.sort_unstable();
    metrics.dedup();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert_eq!(
        names.len(),
        table.len(),
        "expected each pinned row to name its own quota, got {names:?}"
    );
    assert!(
        units.len() == 4
            && metrics.len() == 2
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.value <= 1.0)
            && table.iter().any(|row| row.value >= 1024.0),
        "expected the table to span the published row classes, got {} units and {} usage series \
         over {} rows",
        units.len(),
        metrics.len(),
        table.len()
    );
}
