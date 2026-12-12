// SPDX-License-Identifier: CC0-1.0

//! The ONE instant a performed delivery happened at, driven over the awsJson1_1 wire with
//! Amazon S3 beside this service on ONE engine — the emulator, the table of destinations and
//! the delivery grant `recorded_report_delivery` publishes.
//!
//! The rule under test: everything one delivery states about WHEN it happened comes from a
//! single instant, so the billing period of the manifest the delivery wrote into the
//! destination bucket (read back through Amazon S3's `GetObject`) and the `lastDelivery` this
//! service reports for that same delivery (read back through `DescribeReportDefinitions`) are
//! two statements of that one instant: the period is the calendar month the reported instant
//! falls in, and the reports a single pass delivers all state the instant that pass performed
//! them at.
//!
//! The rows differ along what the rule generalises over: the destination the definition names,
//! the prefix the report is delivered under (none, one segment, several, and one written with
//! separators around it), and the format, compression and time unit it carries — the table
//! `recorded_report_delivery` spans. Every delivery span is crossed by advancing the
//! emulator's own clock, so nothing here waits for time to pass.
//!
//! These cases are END-TO-END coverage of the derivation, not the discriminator of a
//! single-read implementation: a report timestamp states whole seconds, so only a pass that
//! straddled a boundary could ever have shown two reads of the clock disagreeing. What pins
//! the instant being stated once is the unit test beside the code
//! (`state::delivery::tests::the_manifest_and_the_recorded_delivery_state_one_instant`), which
//! threads a chosen instant through both statements.

use chrono::{Datelike, Months, NaiveDateTime};
use serde_json::{json, Value};

use super::recorded_report_delivery::{delivery_grant, Emulator, Row, ROWS};
use super::report_definition_lifecycle::is_report_timestamp;

/// The form this service states a report timestamp in, as a `chrono` format: eight date
/// digits, `T`, six time digits and `Z` — the UTC spelling of the modelled `LastDelivery`
/// pattern `^[0-9]{8}[T][0-9]{6}([Z]|[+-][0-9]{4})$`
/// (`smithy_query(shape="LastDelivery")`).
const REPORT_TIMESTAMP: &str = "%Y%m%dT%H%M%SZ";

/// The `billingPeriod` of the manifest Amazon S3 serves at `key` of `bucket`: the artifact
/// the delivery itself wrote, read back through the object store's own API.
async fn delivered_billing_period(
    emulator: &Emulator,
    case: &str,
    bucket: &str,
    key: &str,
) -> (String, String) {
    let (status, body) = emulator.object(bucket, key).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the manifest of the delivered report must be in {bucket:?} at {key:?}, \
         got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
    let manifest: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let period = (
        manifest["billingPeriod"]["start"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        manifest["billingPeriod"]["end"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    );
    for (end, instant) in [("start", &period.0), ("end", &period.1)] {
        assert!(
            is_report_timestamp(instant),
            "case {case:?}: expected the billing period's {end} stated as yyyymmddThhmmssZ, got \
             {manifest:?}"
        );
    }
    period
}

/// The `lastDelivery` this service reports for `report_name` — read through
/// `DescribeReportDefinitions`, which is also the read that performs whatever delivery the
/// clock has made due.
async fn reported_last_delivery(emulator: &Emulator, case: &str, report_name: &str) -> String {
    let status = emulator.report_status(case, report_name).await;
    let last_delivery = status["lastDelivery"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        is_report_timestamp(&last_delivery),
        "case {case:?}: expected a delivery reported as yyyymmddThhmmssZ, got {status:?}"
    );
    last_delivery
}

/// The calendar month the report timestamp `instant` falls in, as the pair of report
/// timestamps the billing period of a delivery at that instant must be: the first instant of
/// that month and the first instant of the next one.
///
/// The calendar arithmetic is `chrono`'s, the same crate the service computes the period
/// with, so this expectation is not a second implementation of month rollover.
fn month_of(instant: &str) -> (String, String) {
    let at = NaiveDateTime::parse_from_str(instant, REPORT_TIMESTAMP)
        .unwrap_or_else(|error| panic!("{instant:?} is a report timestamp: {error}"));
    let start = at
        .date()
        .with_day(1)
        .and_then(|first| first.and_hms_opt(0, 0, 0))
        .unwrap_or_else(|| panic!("{instant:?} falls in a calendar month"));
    let end = start
        .checked_add_months(Months::new(1))
        .unwrap_or_else(|| panic!("{instant:?} is followed by a calendar month"));
    (
        start.format(REPORT_TIMESTAMP).to_string(),
        end.format(REPORT_TIMESTAMP).to_string(),
    )
}

/// Assert that the manifest a delivery wrote and the status this service reports for that
/// SAME delivery state one instant: the period the manifest covers is the calendar month the
/// reported instant falls in, so the two can only agree if both come from one instant.
fn assert_one_instant(case: &str, last_delivery: &str, period: &(String, String)) {
    assert_eq!(
        (period.0.clone(), period.1.clone()),
        month_of(last_delivery),
        "case {case:?}: the manifest's billing period must be the calendar month the reported \
         delivery {last_delivery:?} falls in, got {period:?}"
    );
    assert!(
        period.0.as_str() <= last_delivery && last_delivery < period.1.as_str(),
        "case {case:?}: the reported delivery {last_delivery:?} must fall inside the billing \
         period the manifest states, got {period:?}"
    );
}

/// Accept `row`'s definition, which the destination it names grants the delivery of.
async fn accept(emulator: &Emulator, row: &Row) {
    let (status, body) = emulator
        .call(
            "PutReportDefinition",
            &json!({ "ReportDefinition": row.definition() }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {}: the definition must be accepted, got {status} with {body:?}",
        row.case
    );
}

#[tokio::test]
async fn the_manifest_and_the_reported_status_state_one_delivery_instant() {
    // Every row delivers twice, a span apart, and each delivery is read back through BOTH
    // paths the instant reaches: Amazon S3's own `GetObject` for the manifest the delivery
    // wrote, and `DescribeReportDefinitions` for the status this service reports for it.
    for row in ROWS {
        let emulator = Emulator::new();
        emulator
            .bucket_with(row.case, row.bucket, Some(&delivery_grant(row.bucket)))
            .await;
        accept(&emulator, row).await;

        for delivery in 1..=2 {
            let case = format!("{} / delivery {delivery}", row.case);
            emulator.cross_the_delivery_span();
            let last_delivery = reported_last_delivery(&emulator, &case, &row.report_name()).await;
            let period =
                delivered_billing_period(&emulator, &case, row.bucket, &row.manifest_key()).await;
            assert_one_instant(&case, &last_delivery, &period);
        }
    }
}

#[tokio::test]
async fn the_reports_one_pass_delivers_state_one_instant() {
    // One pass performs every delivery the clock has made due, and the instant it performs
    // them at is established once for the pass: so definitions whose deliveries fall due
    // together report the same instant and their manifests cover the same billing period.
    let emulator = Emulator::new();
    for row in ROWS {
        emulator
            .bucket_with(row.case, row.bucket, Some(&delivery_grant(row.bucket)))
            .await;
        accept(&emulator, row).await;
    }

    // One span makes every report's first delivery due at once, and the first read is the
    // pass that performs all of them.
    emulator.cross_the_delivery_span();
    let mut stated: Vec<(&str, String, (String, String))> = Vec::new();
    for row in ROWS {
        let last_delivery = reported_last_delivery(&emulator, row.case, &row.report_name()).await;
        let period =
            delivered_billing_period(&emulator, row.case, row.bucket, &row.manifest_key()).await;
        assert_one_instant(row.case, &last_delivery, &period);
        stated.push((row.case, last_delivery, period));
    }
    let (first_case, first_delivery, first_period) = stated
        .first()
        .cloned()
        .expect("the table holds at least one row");
    for (case, last_delivery, period) in &stated {
        assert_eq!(
            (last_delivery.clone(), period.clone()),
            (first_delivery.clone(), first_period.clone()),
            "case {case:?}: a delivery of one pass must state the instant the pass established, \
             which {first_case:?} states as {first_delivery:?} over {first_period:?}"
        );
    }
}
