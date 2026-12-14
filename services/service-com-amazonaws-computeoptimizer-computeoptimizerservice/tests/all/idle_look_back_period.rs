// SPDX-License-Identifier: CC0-1.0

//! The look-back period an idle resource recommendation reports as analysed.
//!
//! `IdleRecommendation$lookBackPeriodInDays` is "the number of days the idle resource's
//! utilization metrics were analyzed", and an idle record is a second reading of a resource the
//! account OWNS: the period in force for it is therefore the `lookBackPeriod` preference stored
//! for that resource's own `ResourceType` — the only types that preference "can only be set
//! for" — capped by how long the resource has been observed. A resource kind no such preference
//! can be written for has only the service default in force.
//!
//! Every assertion drives the service the way a client does, over the same router the emulator
//! binary mounts, and the rule is asserted over a TABLE: every `LookBackPeriodPreference` value,
//! a resource observed for longer than the period and one observed for less, a preference at the
//! account scope and one at a single resource, and a resource kind outside the preference's set
//! — the recorded case being one row.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::ops::types::{
    IdleUtilizationMetric, LOOK_BACK_PERIOD_PREFERENCE_VALUES,
};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    service_state, IdleResourceAnalysis, RESOURCE_TYPE_EBS_VOLUME, RESOURCE_TYPE_EC2_INSTANCE,
    SCOPE_ACCOUNT_ID, SCOPE_RESOURCE_ARN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, cell, create_bucket, emulator_with_engine, exported_recommendation_rows,
    make_analysis_due, opt_in, put_preference, register_volume, seed_cloudwatch_series, ACCOUNT,
    REGION,
};

/// The CloudWatch namespace Amazon EBS publishes a volume's utilization in, and the dimension
/// that identifies one volume's series in it (the Amazon EBS metrics reference).
const EBS_NAMESPACE: &str = "AWS/EBS";
/// See [`EBS_NAMESPACE`].
const VOLUME_DIMENSION: &str = "VolumeId";

/// The period one published datapoint covers, in seconds: Amazon EBS publishes its ops and
/// bytes series as COUNTS over the datapoint's period.
const PERIOD_SECS: f64 = 60.0;

/// Seconds in a day, for placing a published datapoint inside the look-back window.
const SECONDS_PER_DAY: f64 = 86_400.0;

/// Every `LookBackPeriodPreference` value and the number of days it names
/// (`LOOK_BACK_PERIOD_PREFERENCE_VALUES`), which is what `lookBackPeriodInDays` reports: "the
/// number of days for which utilization metrics were analyzed". Checked against the model's own
/// value set by [`the_table_covers_every_modelled_look_back_period`], so a period the model adds
/// cannot pass unasserted.
const LOOK_BACK_PERIODS: &[(&str, f64)] =
    &[("DAYS_14", 14.0), ("DAYS_32", 32.0), ("DAYS_93", 93.0)];

/// The days in force where the account stored no preference at all: the service's documented
/// default of 14 days.
const DEFAULT_DAYS: f64 = 14.0;

/// The Amazon EBS volume of the account's own inventory that nothing holds, which the idle
/// analysis finds `Unattached`. Its utilization is observed over the whole look-back window in
/// force, so what it reports as analysed is that window's own length.
const UNATTACHED_VOLUME: &str = "vol-0a1b2c3d4e5f60031";

/// The Amazon EC2 instance an idle analysis is RECORDED for below, observed for fewer days than
/// the longest period a preference can ask for — the row where the period in force is capped by
/// how long Compute Optimizer has been watching the resource.
const RECORDED_INSTANCE: &str = "i-0a1b2c3d4e5f60031";

/// How long that instance has been observed ([`RECORDED_INSTANCE`]).
const RECORDED_INSTANCE_DAYS_OBSERVED: f64 = 30.0;

/// One resource of the analysis a freshly booted emulator already holds, of a kind
/// `PutRecommendationPreferences` accepts no `lookBackPeriod` for: nothing an account stores can
/// change the period in force for it.
const SEEDED_NAT_GATEWAY: &str = "natgateway/nat-0a1b2c3d4e5f60001";

/// An ARN in the grammar every AWS service shares.
fn arn(service: &str, resource: &str) -> String {
    format!("arn:aws:{service}:{REGION}:{ACCOUNT}:{resource}")
}

/// The ARNs the assertions below read, at the endpoint the suite addresses.
fn volume_arn() -> String {
    arn("ec2", &format!("volume/{UNATTACHED_VOLUME}"))
}

fn instance_arn() -> String {
    arn("ec2", &format!("instance/{RECORDED_INSTANCE}"))
}

fn nat_gateway_arn() -> String {
    arn("ec2", SEEDED_NAT_GATEWAY)
}

/// The idle analysis recorded for [`RECORDED_INSTANCE`], the way Compute Optimizer's analysis of
/// an observed workload records one: observed for [`RECORDED_INSTANCE_DAYS_OBSERVED`] days, with
/// the utilization that leaves it idle as the evidence.
fn recorded_instance_analysis() -> IdleResourceAnalysis {
    IdleResourceAnalysis {
        account_id: ACCOUNT.to_string(),
        arn_service: "ec2".to_string(),
        arn_resource: format!("instance/{RECORDED_INSTANCE}"),
        finding: "Idle".to_string(),
        utilization_metrics: vec![IdleUtilizationMetric {
            // `IdleMetricName` / `MetricStatistic` values.
            name: Some("CPU".to_string()),
            statistic: Some("Maximum".to_string()),
            value: 0.5,
            dimensions: None,
        }],
        days_observed: RECORDED_INSTANCE_DAYS_OBSERVED,
        monthly_cost: 60.0,
        tags: Vec::new(),
    }
}

/// An emulator whose account is opted in, whose analysis is already due, and whose idle analysis
/// holds the three resources the table reads: the unattached volume of the account's own live
/// inventory, the recorded instance, and the records a fresh emulator starts with.
async fn analysed_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    register_volume(&engine, UNATTACHED_VOLUME, "gp2", 200, None, &[]);
    publish_volume_demand(&engine);
    opt_in(&router).await;
    make_analysis_due(&engine);
    let state = service_state(&*engine).expect("the engine bears this service's state");
    state
        .lock()
        .idle_recommendations
        .insert(recorded_instance_analysis());
    (router, engine)
}

/// Publish the `AWS/EBS` series Amazon EBS writes for [`UNATTACHED_VOLUME`], a day into the
/// shortest look-back window so every window in force observes it.
///
/// A client cannot publish into the AWS-reserved namespace space, so the utilization Amazon EBS
/// authors is seeded into the metric store and read back over the wire. It is what makes the
/// volume's own rightsizing recommendation readable beside its idle record — the two readings of
/// one resource this suite compares; the volume is idle because nothing HOLDS it, which no amount
/// of published demand changes.
fn publish_volume_demand(engine: &Arc<engine::InMemoryEngine>) {
    let at = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs()
        - SECONDS_PER_DAY;
    for (metric_name, unit, rate) in [
        ("VolumeReadOps", "Count", 1.0),
        ("VolumeWriteOps", "Count", 1.0),
        ("VolumeReadBytes", "Bytes", 1024.0),
        ("VolumeWriteBytes", "Bytes", 1024.0),
    ] {
        seed_cloudwatch_series(
            engine,
            EBS_NAMESPACE,
            metric_name,
            &[(VOLUME_DIMENSION, UNATTACHED_VOLUME)],
            Some(unit),
            at,
            &[rate * PERIOD_SECS],
        );
    }
}

/// Store a `lookBackPeriod` preference for `resource_type` at `scope`.
async fn put_look_back_period(
    router: &MultiServiceRouter,
    resource_type: &str,
    scope: Value,
    period: &str,
) {
    put_preference(
        router,
        &json!({
            "resourceType": resource_type,
            "scope": scope,
            "lookBackPeriod": period,
        }),
    )
    .await;
}

/// The whole account-level scope: "the value must be a 12-digit Amazon Web Services account ID"
/// (`Scope$value`).
fn account_scope() -> Value {
    json!({"name": SCOPE_ACCOUNT_ID, "value": ACCOUNT})
}

/// One idle recommendation as the reader reports it, by resource ARN.
async fn idle_recommendation(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> Value {
    let (status, body) = call(router, "GetIdleRecommendations", json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetIdleRecommendations, got {status}: {body}"
    );
    body["idleRecommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of recommendations, got {body}"))
        .iter()
        .find(|recommendation| recommendation["resourceArn"].as_str() == Some(resource_arn))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no recommendation for {resource_arn}: {body}"))
}

/// What one idle recommendation reports as analysed, asserting the `findingDescription` beside it
/// states the same window — the sentence summarises the finding "over the last N days", so it
/// cannot name a different number from the member it sits next to.
fn analysed_days(case: &str, recommendation: &Value) -> f64 {
    let reported = recommendation["lookBackPeriodInDays"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a number of days, got {recommendation}"));
    let description = recommendation["findingDescription"]
        .as_str()
        .unwrap_or_default();
    assert!(
        description.contains(&format!("last {reported} days")),
        "case {case:?}: expected a description over {reported} days, got {recommendation}"
    );
    reported
}

/// What `GetEBSVolumeRecommendations` reports as analysed for the same volume: the rightsizing
/// reader of the resource the idle record is a second reading of.
async fn volume_analysed_days(router: &MultiServiceRouter, case: &str) -> f64 {
    let (status, body) = call(router, "GetEBSVolumeRecommendations", json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetEBSVolumeRecommendations, got {status}: {body}"
    );
    let wanted = volume_arn();
    body["volumeRecommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of volumes, got {body}"))
        .iter()
        .find(|recommendation| recommendation["volumeArn"].as_str() == Some(wanted.as_str()))
        .and_then(|recommendation| recommendation["lookBackPeriodInDays"].as_f64())
        .unwrap_or_else(|| panic!("case {case:?}: no volume recommendation for {wanted}: {body}"))
}

/// The period in force for a resource is the preference stored for its OWN resource type, and
/// what a recommendation reports as analysed is that period capped by how long the resource has
/// been observed — for every period the preference admits.
#[tokio::test]
async fn the_period_in_force_for_the_resource_is_what_is_reported_as_analysed() {
    for (period, days) in LOOK_BACK_PERIODS {
        let case = format!("{period} at the account level");
        let (router, _engine) = analysed_emulator().await;
        for resource_type in [RESOURCE_TYPE_EBS_VOLUME, RESOURCE_TYPE_EC2_INSTANCE] {
            put_look_back_period(&router, resource_type, account_scope(), period).await;
        }

        // The volume's utilization is read over the window in force, so the whole window was
        // analysed — and the volume's own rightsizing recommendation reports the same window.
        let volume = idle_recommendation(&router, &case, &volume_arn()).await;
        assert_eq!(
            analysed_days(&case, &volume),
            *days,
            "case {case:?}: expected the {days}-day window in force, got {volume}"
        );
        let rightsizing = volume_analysed_days(&router, &case).await;
        assert_eq!(
            rightsizing, *days,
            "case {case:?}: the two readings of one volume must agree, got {rightsizing}"
        );

        // The instance has been observed for fewer days than the longest period, so a period
        // longer than that cannot be honoured: what was analysed is what was observed.
        let instance = idle_recommendation(&router, &case, &instance_arn()).await;
        assert_eq!(
            analysed_days(&case, &instance),
            days.min(RECORDED_INSTANCE_DAYS_OBSERVED),
            "case {case:?}: expected the window capped by {RECORDED_INSTANCE_DAYS_OBSERVED} days \
             observed, got {instance}"
        );

        // No `lookBackPeriod` preference can be written for a NAT gateway, so nothing the
        // account stored for another resource type reaches it.
        let gateway = idle_recommendation(&router, &case, &nat_gateway_arn()).await;
        assert_eq!(
            analysed_days(&case, &gateway),
            DEFAULT_DAYS,
            "case {case:?}: a resource kind carrying no preference keeps the default, got \
             {gateway}"
        );
    }
}

/// A preference stored for ONE resource applies to that resource alone: the idle record of the
/// resource its scope names reports the period it sets, and every other resource keeps the
/// period in force for it.
#[tokio::test]
async fn a_resource_level_preference_reaches_only_the_resource_it_names() {
    let (router, _engine) = analysed_emulator().await;
    put_look_back_period(
        &router,
        RESOURCE_TYPE_EC2_INSTANCE,
        json!({"name": SCOPE_RESOURCE_ARN, "value": instance_arn()}),
        "DAYS_93",
    )
    .await;

    let case = "DAYS_93 for one instance";
    let instance = idle_recommendation(&router, case, &instance_arn()).await;
    assert_eq!(
        analysed_days(case, &instance),
        RECORDED_INSTANCE_DAYS_OBSERVED,
        "case {case:?}: the named instance reports the period it set, capped by the days \
         observed, got {instance}"
    );
    for (resource, resource_arn) in [
        ("the volume", volume_arn()),
        ("the NAT gateway", nat_gateway_arn()),
    ] {
        let other = idle_recommendation(&router, case, &resource_arn).await;
        assert_eq!(
            analysed_days(case, &other),
            DEFAULT_DAYS,
            "case {case:?}: {resource} is not what the scope names, so the default stays in \
             force, got {other}"
        );
    }
}

/// The exported file states the same window the reader reports for the same record, whatever
/// period is in force: one resolution, read twice.
#[tokio::test]
async fn the_exported_window_is_the_one_the_reader_reports() {
    let bucket = "idle-look-back-period-export";
    let (router, _engine) = analysed_emulator().await;
    create_bucket(&router, bucket).await;
    put_look_back_period(
        &router,
        RESOURCE_TYPE_EBS_VOLUME,
        account_scope(),
        "DAYS_32",
    )
    .await;

    let case = "DAYS_32 for every volume";
    let rows = exported_recommendation_rows(
        &router,
        case,
        "ExportIdleRecommendations",
        bucket,
        &["ResourceArn", "LookbackPeriodInDays"],
    )
    .await;
    let header = rows.first().expect("the file carries a header row").clone();
    let wanted = volume_arn();
    let row = rows
        .iter()
        .skip(1)
        .find(|row| cell(&header, row, "ResourceArn") == wanted)
        .unwrap_or_else(|| panic!("case {case:?}: no exported row for {wanted}: {rows:?}"));

    let reader = idle_recommendation(&router, case, &wanted).await;
    let reported = analysed_days(case, &reader);
    assert_eq!(
        cell(&header, row, "LookbackPeriodInDays"),
        reported.to_string(),
        "case {case:?}: the file and the reader must state one window, got {row:?}"
    );
    assert_eq!(
        reported, 32.0,
        "case {case:?}: expected the 32-day window in force, got {reported}"
    );
}

/// The table above covers the whole modelled vocabulary, so a period the model admits cannot go
/// unasserted and none it does not admit is asserted.
#[test]
fn the_table_covers_every_modelled_look_back_period() {
    let covered: Vec<&str> = LOOK_BACK_PERIODS.iter().map(|(value, _)| *value).collect();
    assert_eq!(
        covered, LOOK_BACK_PERIOD_PREFERENCE_VALUES,
        "expected every LookBackPeriodPreference value, got {covered:?}"
    );
    for (value, days) in LOOK_BACK_PERIODS {
        assert_eq!(
            value
                .strip_prefix("DAYS_")
                .and_then(|named| named.parse::<f64>().ok()),
            Some(*days),
            "case {value:?}: the value names the number of days it stands for, got {days}"
        );
    }
}
