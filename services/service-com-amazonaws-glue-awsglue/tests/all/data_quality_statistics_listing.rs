// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListDataQualityStatistics`: the data quality STATISTICS this account
//! holds, as a listing reports them.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler. The profiles are staged the
//! way the rest of this surface stages them ([`crate::data_quality_profiles`]), because the
//! datapoints a listing reports are the measurements a finished evaluation run took over the
//! objects behind its table.
//!
//! RULE under test: the listing reports the statistic datapoints the account holds — the
//! measurements a ruleset evaluation run of this service recorded into the profile it minted,
//! and the statistics a publish handed this service — each projected from what is stored: the
//! ids it was recorded under, the run that measured it, the metric's own name and the level it
//! was measured at, its value, the dataset it is about and the annotation written for its
//! profile. Every criterion the request names NARROWS that set and one it leaves out narrows
//! nothing, the page is `MaxResults` long with an opaque `NextToken` resuming the walk, and an
//! id outside the grammar the service mints one with is a malformed request while a
//! well-formed `ProfileId` the account holds no datapoint under is the miss this operation
//! models.
//!
//! The rows of each table differ along what the rule generalises over: the LEVEL a measurement
//! was taken at (the whole dataset, one column), the metric measured, the value it answered,
//! which criterion narrows the listing, and how long a page is.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, DATA_QUALITY_PROFILE_ID_PREFIX, DATA_QUALITY_RUN_ID_PREFIX,
    DATA_QUALITY_STATISTIC_ID_PREFIX, STATISTIC_EVALUATION_LEVEL_COLUMN,
    STATISTIC_EVALUATION_LEVEL_DATASET,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::data_quality_profiles::{
    emulator_with_s3, given_profile, make_owed_transitions_due, stage_rows, store_ruleset,
    store_table, DATABASE, ROLE,
};
use crate::wire::{call, error_code, error_message, ok};

/// The rows every table of this suite holds unless a test replaces them: three rows over the
/// two columns the staged table declares, with one value of `status` occurring twice — so the
/// measurements of them differ from each other.
const ROWS: &str = "1,ACTIVE\n2,ACTIVE\n3,INACTIVE\n";

/// The rules whose types MEASURE something about the data, one per metric this service's
/// evaluation can take, plus one decided off the schema alone — which measures nothing and so
/// is a datapoint of no statistic.
const MEASURING_RULES: [&str; 6] = [
    "RowCount > 0",
    "ColumnCount = 2",
    "IsComplete \"id\"",
    "IsUnique \"id\"",
    "DistinctValuesCount \"status\" > 0",
    "ColumnExists \"id\"",
];

/// How close two doubles have to be to count as the same: a measured value is a double, so it
/// is compared with a tolerance rather than bit for bit.
const TOLERANCE: f64 = 1e-9;

/// What one reported `StatisticSummary` says about the measurement it is of: the statistic's
/// name, the level it was taken at, the columns it references and the value it answered.
type Measurement = (String, String, Vec<String>, f64);

/// The `Statistics` `ListDataQualityStatistics` reports for `body`.
async fn listed(router: &MultiServiceRouter, body: &Value) -> Vec<Value> {
    let answer = ok(router, "ListDataQualityStatistics", body).await;
    answer
        .get("Statistics")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing must report a Statistics list, got {answer}"))
        .clone()
}

/// The measurement one reported summary is of ([`Measurement`]).
fn measurement_of(summary: &Value) -> Measurement {
    let name = summary
        .get("StatisticName")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("every summary names its statistic, got {summary}"))
        .to_string();
    let level = summary
        .get("EvaluationLevel")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("every summary states its evaluation level, got {summary}"))
        .to_string();
    let columns: Vec<String> = summary
        .get("ColumnsReferenced")
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    column
                        .as_str()
                        .unwrap_or_else(|| panic!("ColumnsReferenced holds names, got {column}"))
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    let value = summary
        .get("DoubleValue")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("every summary carries the value measured, got {summary}"));
    (name, level, columns, value)
}

/// The `StatisticId`s a page reports, in the order it reported them.
fn statistic_ids_in(page: &[Value]) -> Vec<String> {
    page.iter()
        .map(|summary| {
            summary
                .get("StatisticId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every summary names its statistic id, got {summary}"))
                .to_string()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// What a listing reports
// ---------------------------------------------------------------------------

/// A run that measured things about its dataset records each measurement as a datapoint, and
/// the listing reports every one of them: the metric's own name, the level it was measured at
/// with the column a column-level one references, the value it answered, the ids it was
/// recorded under, the run that took it and the dataset it is about.
///
/// The rows of the table are the measurements the staged run took — two over the whole dataset
/// and three over one named column, each a different metric with a different value — and the
/// rule decided off the schema alone, which measures nothing and so is reported as no
/// statistic at all.
#[tokio::test]
async fn a_listing_reports_every_measurement_a_run_recorded() {
    let (router, engine) = emulator_with_s3();
    store_table(&router, "reported", ROWS).await;
    store_ruleset(&router, "reported-ruleset", &MEASURING_RULES).await;
    let profile = given_profile(&router, &engine, "reported", &["reported-ruleset"]).await;
    make_owed_transitions_due(&engine);

    // The measurements the staged rules take of the staged rows: three rows over two columns,
    // `id` holding a value in every row and each of them once, `status` holding two distinct
    // values. `ColumnExists` measures nothing, so no row stands for it.
    let expected: Vec<Measurement> = vec![
        (
            "RowCount".to_string(),
            STATISTIC_EVALUATION_LEVEL_DATASET.to_string(),
            Vec::new(),
            3.0,
        ),
        (
            "ColumnCount".to_string(),
            STATISTIC_EVALUATION_LEVEL_DATASET.to_string(),
            Vec::new(),
            2.0,
        ),
        (
            "Completeness".to_string(),
            STATISTIC_EVALUATION_LEVEL_COLUMN.to_string(),
            vec!["id".to_string()],
            1.0,
        ),
        (
            "Uniqueness".to_string(),
            STATISTIC_EVALUATION_LEVEL_COLUMN.to_string(),
            vec!["id".to_string()],
            1.0,
        ),
        (
            "DistinctValuesCount".to_string(),
            STATISTIC_EVALUATION_LEVEL_COLUMN.to_string(),
            vec!["status".to_string()],
            2.0,
        ),
    ];

    let page = listed(&router, &json!({ "ProfileId": &profile })).await;
    assert_eq!(
        page.len(),
        expected.len(),
        "a rule decided off the schema measures nothing, so the listing reports one datapoint \
         per measurement; got {page:?}"
    );
    for (name, level, columns, value) in &expected {
        let summary = page
            .iter()
            .find(|summary| {
                summary.get("StatisticName").and_then(Value::as_str) == Some(name.as_str())
            })
            .unwrap_or_else(|| panic!("case {name}: expected a datapoint of it, got {page:?}"));
        let (_, got_level, got_columns, got_value) = measurement_of(summary);
        assert_eq!(
            &got_level, level,
            "case {name}: expected the level it was measured at, got {summary}"
        );
        assert_eq!(
            &got_columns, columns,
            "case {name}: expected the columns it references, got {summary}"
        );
        assert!(
            (got_value - value).abs() < TOLERANCE,
            "case {name}: expected the measured value {value}, got {got_value}"
        );
        // Every datapoint is reported under the ids it was recorded with, by the run that
        // measured it, over the dataset the run addressed.
        assert_eq!(
            summary.get("ProfileId").and_then(Value::as_str),
            Some(profile.as_str()),
            "case {name}: expected the profile holding the datapoint, got {summary}"
        );
        let statistic_id = summary
            .get("StatisticId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {name}: expected a StatisticId, got {summary}"));
        assert!(
            statistic_id.starts_with(DATA_QUALITY_STATISTIC_ID_PREFIX),
            "case {name}: expected a minted statistic id, got {statistic_id}"
        );
        let run_id = summary
            .pointer("/RunIdentifier/RunId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {name}: expected the run that measured it, got {summary}"));
        assert!(
            run_id.starts_with(DATA_QUALITY_RUN_ID_PREFIX),
            "case {name}: expected the id of a data quality run, got {run_id}"
        );
        // The run is one this service STARTED, which is no job run at all.
        assert_eq!(
            summary.pointer("/RunIdentifier/JobRunId"),
            None,
            "case {name}: a run this service started is no job run, got {summary}"
        );
        assert_eq!(
            summary.get("ReferencedDatasets").and_then(Value::as_array),
            Some(&vec![json!("reported")]),
            "case {name}: expected the dataset the run measured, got {summary}"
        );
        assert!(
            summary.get("RecordedOn").is_some(),
            "case {name}: expected the instant it was recorded, got {summary}"
        );
        assert_eq!(
            summary.get("InclusionAnnotation"),
            None,
            "case {name}: nothing has annotated this datapoint, got {summary}"
        );

        // The run the datapoint names is one this account holds, and the statistic id the
        // listing reports is the one the model surface of that profile reads by: the listing
        // reports addresses that resolve, not strings.
        let run = ok(
            &router,
            "GetDataQualityRulesetEvaluationRun",
            &json!({ "RunId": run_id }),
        )
        .await;
        assert_eq!(
            run.get("RunId").and_then(Value::as_str),
            Some(run_id),
            "case {name}: the run the datapoint names must resolve, got {run}"
        );
        let model = ok(
            &router,
            "GetDataQualityModelResult",
            &json!({ "ProfileId": &profile, "StatisticId": statistic_id }),
        )
        .await;
        let actual = model
            .pointer("/Model/0/ActualValue")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {name}: expected the datapoint's value, got {model}"));
        assert!(
            (actual - value).abs() < TOLERANCE,
            "case {name}: the model of the listed statistic is about the same datapoint; \
             expected {value}, got {actual}"
        );
    }
}

/// The statistics a `PublishDataQualityResultV2` handed this service are datapoints of this
/// account too, so the listing reports them — served back as they were published, under the
/// profile the publisher named.
#[tokio::test]
async fn a_listing_reports_the_statistics_a_publish_recorded() {
    let (router, _engine) = emulator_with_s3();
    let published_profile = format!("{DATA_QUALITY_PROFILE_ID_PREFIX}0000000000000000published");
    let published_statistic = format!("{DATA_QUALITY_STATISTIC_ID_PREFIX}0000000000000published");
    ok(
        &router,
        "PublishDataQualityResultV2",
        &json!({
            "Dimensions": { "cluster": "cluster-1" },
            "EvaluationContext": "ctx-statistics",
            "Score": 1.0,
            "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
            "Statistics": [{
                "StatisticId": &published_statistic,
                "ProfileId": &published_profile,
                "StatisticName": "RowCount",
                "DoubleValue": 20.0,
                "EvaluationLevel": STATISTIC_EVALUATION_LEVEL_DATASET,
                "ColumnsReferenced": ["id"],
                "RecordedOn": 1_735_689_900,
            }],
            "ClientToken": "statistics-listing-publish",
        }),
    )
    .await;

    let page = listed(&router, &json!({ "ProfileId": &published_profile })).await;
    assert_eq!(
        page.len(),
        1,
        "the published statistic is a datapoint this account holds, got {page:?}"
    );
    // Served back as it was published, member for member: the publisher measured it, so
    // nothing of it is recomputed here. Each member is read as the value it carries, because a
    // double and a timestamp are carried as numbers whose JSON rendering is not the point.
    let reported = &page[0];
    for (member, expected) in [
        ("StatisticId", published_statistic.as_str()),
        ("ProfileId", published_profile.as_str()),
        ("StatisticName", "RowCount"),
        ("EvaluationLevel", STATISTIC_EVALUATION_LEVEL_DATASET),
    ] {
        assert_eq!(
            reported.get(member).and_then(Value::as_str),
            Some(expected),
            "member {member}: expected the published value, got {reported}"
        );
    }
    let (_, _, columns, value) = measurement_of(reported);
    assert_eq!(
        columns,
        vec!["id".to_string()],
        "expected the published columns, got {reported}"
    );
    assert!(
        (value - 20.0).abs() < TOLERANCE,
        "expected the published value 20, got {value}"
    );
    assert_eq!(
        reported.get("RecordedOn").and_then(Value::as_f64),
        Some(1_735_689_900.0),
        "expected the instant the publisher recorded it, got {reported}"
    );

    // It is narrowed by the same criteria as a measured one.
    for (case, body, expected) in [
        (
            "its own statistic id",
            json!({ "StatisticId": &published_statistic }),
            1,
        ),
        (
            "a statistic id nothing recorded",
            json!({ "StatisticId": format!("{DATA_QUALITY_STATISTIC_ID_PREFIX}absent") }),
            0,
        ),
        (
            "a window it was recorded inside",
            json!({ "TimestampFilter": { "RecordedAfter": 1_735_689_000_i64 } }),
            1,
        ),
        (
            "a window it was recorded before",
            json!({ "TimestampFilter": { "RecordedAfter": 1_835_689_000_i64 } }),
            0,
        ),
    ] {
        let page = listed(&router, &body).await;
        assert_eq!(
            page.len(),
            expected,
            "case {case}: expected {expected} datapoint(s), got {page:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Narrowing and paging
// ---------------------------------------------------------------------------

/// Each criterion the request names narrows the account's statistics and one it leaves out
/// narrows nothing.
///
/// The rows span the criteria the input carries: the profile, the statistic, the two ends of
/// the instant window, a pair of criteria that admit nothing together, and no criterion at
/// all.
#[tokio::test]
async fn the_listing_narrows_by_every_criterion_the_request_names() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "rowcount-ruleset", &["RowCount > 0"]).await;
    store_table(&router, "first", "1,ACTIVE\n").await;
    store_table(&router, "second", ROWS).await;
    let first = given_profile(&router, &engine, "first", &["rowcount-ruleset"]).await;
    let second = given_profile(&router, &engine, "second", &["rowcount-ruleset"]).await;
    make_owed_transitions_due(&engine);

    // Each profile holds the one measurement its run took, and the two tables are different
    // datasets, so the two datapoints are datapoints of different statistics.
    let first_statistic = statistic_ids_in(&listed(&router, &json!({ "ProfileId": &first })).await)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the first profile holds a datapoint"));
    let second_statistic =
        statistic_ids_in(&listed(&router, &json!({ "ProfileId": &second })).await)
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("the second profile holds a datapoint"));
    assert_ne!(
        first_statistic, second_statistic,
        "a measurement of another dataset is another statistic"
    );

    let far_future = SystemTime::now() + Duration::from_secs(3_600);
    let far_future_seconds = far_future
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs() as i64;

    for (case, body, expected) in [
        ("no criterion at all", json!({}), vec![&first, &second]),
        (
            "the first profile",
            json!({ "ProfileId": &first }),
            vec![&first],
        ),
        (
            "the second profile",
            json!({ "ProfileId": &second }),
            vec![&second],
        ),
        (
            "the first statistic",
            json!({ "StatisticId": &first_statistic }),
            vec![&first],
        ),
        (
            "a profile and a statistic recorded in another one",
            json!({ "ProfileId": &second, "StatisticId": &first_statistic }),
            Vec::new(),
        ),
        (
            "a window both were recorded inside",
            json!({ "TimestampFilter": { "RecordedBefore": far_future_seconds } }),
            vec![&first, &second],
        ),
        (
            "a window that ends before either was recorded",
            json!({ "TimestampFilter": { "RecordedBefore": 1_i64 } }),
            Vec::new(),
        ),
        (
            "a window that starts after both were recorded",
            json!({ "TimestampFilter": { "RecordedAfter": far_future_seconds } }),
            Vec::new(),
        ),
    ] {
        let page = listed(&router, &body).await;
        let mut profiles: Vec<String> = page
            .iter()
            .map(|summary| {
                summary
                    .get("ProfileId")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case}: expected a ProfileId, got {summary}"))
                    .to_string()
            })
            .collect();
        profiles.sort();
        let mut wanted: Vec<String> = expected.iter().map(|id| (*id).clone()).collect();
        wanted.sort();
        assert_eq!(
            profiles, wanted,
            "case {case}: expected the datapoints of {wanted:?}, got {page:?}"
        );
    }
}

/// The listing serves ONE `MaxResults`-sized page at a time and resumes where the token it
/// handed back names, so a walk reports every datapoint once, in the order one page of the
/// whole listing reports them.
///
/// The rows are the page sizes a client asks for: one datapoint at a time, several, and more
/// than the listing holds.
#[tokio::test]
async fn a_walk_over_the_pages_reports_every_datapoint_once() {
    let (router, engine) = emulator_with_s3();
    store_table(&router, "paged", ROWS).await;
    store_ruleset(&router, "paged-ruleset", &MEASURING_RULES).await;
    let profile = given_profile(&router, &engine, "paged", &["paged-ruleset"]).await;
    make_owed_transitions_due(&engine);

    let whole = statistic_ids_in(&listed(&router, &json!({ "ProfileId": &profile })).await);
    assert!(
        whole.len() > 1,
        "the staged run measured several things, got {whole:?}"
    );

    for page_size in [1, 2, whole.len(), whole.len() + 1] {
        let mut walked: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        // Bounded by the datapoints there are to report, so a token that failed to advance
        // cannot loop for ever.
        for _ in 0..=whole.len() {
            let mut body = json!({ "ProfileId": &profile, "MaxResults": page_size });
            if let Some(token) = next.as_deref() {
                body["NextToken"] = json!(token);
            }
            let answer = ok(&router, "ListDataQualityStatistics", &body).await;
            let page = answer
                .get("Statistics")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("page size {page_size}: expected a page, got {answer}"))
                .clone();
            assert!(
                page.len() <= page_size,
                "page size {page_size}: a page is at most that long, got {page:?}"
            );
            walked.extend(statistic_ids_in(&page));
            next = answer
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(token) = next.as_deref() {
                // The token is an opaque handle: it discloses neither the profile being paged
                // nor the datapoint the page stopped at.
                assert!(
                    !token.contains(&profile) && !token.contains(&walked[walked.len() - 1]),
                    "page size {page_size}: a token must disclose nothing, got {token}"
                );
            } else {
                break;
            }
        }
        assert_eq!(
            next, None,
            "page size {page_size}: the walk must reach the end of the listing"
        );
        assert_eq!(
            walked, whole,
            "page size {page_size}: a walk reports every datapoint once, in the listing's order"
        );
    }
}

// ---------------------------------------------------------------------------
// The annotation a profile's datapoints carry
// ---------------------------------------------------------------------------

/// Annotating a profile annotates ALL of its datapoints, so the listing reports that
/// annotation on every statistic of that profile and on no other profile's — and a second
/// annotation replaces the first.
///
/// The rows are the values the annotation takes (`EXCLUDE`, then `INCLUDE`), which is what the
/// modelled `InclusionAnnotationValue` admits.
#[tokio::test]
async fn an_annotated_profile_reports_its_annotation_on_every_statistic_it_holds() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "annotated-ruleset", &MEASURING_RULES).await;
    store_table(&router, "annotated", ROWS).await;
    store_table(&router, "untouched", ROWS).await;
    let annotated = given_profile(&router, &engine, "annotated", &["annotated-ruleset"]).await;
    let untouched = given_profile(&router, &engine, "untouched", &["annotated-ruleset"]).await;
    make_owed_transitions_due(&engine);

    for annotation in ["EXCLUDE", "INCLUDE"] {
        ok(
            &router,
            "PutDataQualityProfileAnnotation",
            &json!({ "ProfileId": &annotated, "InclusionAnnotation": annotation }),
        )
        .await;

        let page = listed(&router, &json!({ "ProfileId": &annotated })).await;
        assert!(
            page.len() > 1,
            "case {annotation}: the annotated profile holds several datapoints, got {page:?}"
        );
        for summary in &page {
            assert_eq!(
                summary
                    .pointer("/InclusionAnnotation/Value")
                    .and_then(Value::as_str),
                Some(annotation),
                "case {annotation}: every datapoint of the profile carries it, got {summary}"
            );
            assert!(
                summary
                    .pointer("/InclusionAnnotation/LastModifiedOn")
                    .is_some(),
                "case {annotation}: the annotation states when it was last written, got {summary}"
            );
        }

        // The annotation is the annotated profile's: nothing else is annotated by it.
        let others = listed(&router, &json!({ "ProfileId": &untouched })).await;
        for summary in &others {
            assert_eq!(
                summary.get("InclusionAnnotation"),
                None,
                "case {annotation}: another profile's datapoints are not annotated, got {summary}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// An id outside the grammar the service mints one with names nothing that could ever exist,
/// so the listing refuses it as a MALFORMED request naming the member that failed — never as a
/// page with nothing on it.
///
/// The rows span the forms such a value takes: a bare word, another kind of this service's own
/// id, a prefix that is nearly the right one, and a minted id with its prefix removed.
#[tokio::test]
async fn a_malformed_id_is_the_modelled_input_refusal() {
    let (router, engine) = emulator_with_s3();
    store_table(&router, "grammar", ROWS).await;
    store_ruleset(&router, "grammar-ruleset", &["RowCount > 0"]).await;
    let profile = given_profile(&router, &engine, "grammar", &["grammar-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let profile_without_prefix = profile
        .strip_prefix(DATA_QUALITY_PROFILE_ID_PREFIX)
        .expect("a minted profile id carries the prefix")
        .to_string();

    for (case, malformed) in [
        ("a bare word", "profile-1".to_string()),
        ("another kind of this service's ids", "dqrun-abc123".to_string()),
        (
            "a prefix that is nearly the right one",
            "dqprofil-abc123".to_string(),
        ),
        ("the minted form without its prefix", profile_without_prefix),
        ("an empty-looking id", "-".to_string()),
    ] {
        for (member, body, expected) in [
            (
                "ProfileId",
                json!({ "ProfileId": &malformed }),
                messages::invalid_data_quality_profile_id(),
            ),
            (
                "StatisticId",
                json!({ "StatisticId": &malformed }),
                messages::invalid_data_quality_statistic_id(),
            ),
        ] {
            let (status, answer) = call(&router, "ListDataQualityStatistics", &body).await;
            assert_eq!(
                status, 400,
                "case {case} as {member}: expected 400, got {status} with {answer}"
            );
            assert!(
                error_code(&answer).contains("InvalidInputException"),
                "case {case} as {member}: expected InvalidInputException, got {answer}"
            );
            assert_eq!(
                error_message(&answer),
                expected,
                "case {case} as {member}: expected the refusal naming that member, got {answer}"
            );
        }
    }

    // The profile that exists still lists, so none of the refusals above changed anything.
    let page = listed(&router, &json!({ "ProfileId": &profile })).await;
    assert_eq!(
        page.len(),
        1,
        "the stored profile's datapoint is untouched by the refusals, got {page:?}"
    );
}

/// A well-formed `ProfileId` this account holds no datapoint under names no profile, which is
/// the miss this operation models, naming the profile it could not resolve. A `StatisticId`
/// nothing recorded is no miss: it narrows the listing to nothing.
///
/// The rows span the well-formed ids such a miss takes: one nothing minted, one of another
/// width, and the id of a profile that exists with a character appended.
#[tokio::test]
async fn a_profile_the_account_holds_no_datapoint_under_is_the_modelled_miss() {
    let (router, engine) = emulator_with_s3();
    store_table(&router, "present", ROWS).await;
    store_ruleset(&router, "present-ruleset", &["RowCount > 0"]).await;
    let present = given_profile(&router, &engine, "present", &["present-ruleset"]).await;
    make_owed_transitions_due(&engine);

    for (case, absent) in [
        (
            "a well-formed profile id nothing minted",
            format!("{DATA_QUALITY_PROFILE_ID_PREFIX}0123456789abcdef0123456789abcdef"),
        ),
        (
            "a profile id of another width",
            format!("{DATA_QUALITY_PROFILE_ID_PREFIX}abc123"),
        ),
        (
            "the present profile's id with a character appended",
            format!("{present}0"),
        ),
    ] {
        let (status, answer) = call(
            &router,
            "ListDataQualityStatistics",
            &json!({ "ProfileId": &absent }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).contains("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {answer}"
        );
        assert_eq!(
            error_message(&answer),
            messages::data_quality_profile_not_found(&absent),
            "case {case}: expected the miss naming the profile, got {answer}"
        );
    }

    // A statistic id this account recorded no datapoint of narrows the listing to nothing.
    let page = listed(
        &router,
        &json!({ "StatisticId": format!("{DATA_QUALITY_STATISTIC_ID_PREFIX}ffffffffffffffff") }),
    )
    .await;
    assert!(
        page.is_empty(),
        "a statistic nothing recorded is an empty page, got {page:?}"
    );
}

/// A `NextToken` this store did not issue for THIS listing names no position at all, so it is
/// refused rather than resolved against a position that happens to sort somewhere.
///
/// The rows span the values such a token takes: one a caller assembled, one of the shape an
/// issued handle has, and one this store DID issue — for the same listing narrowed by another
/// profile, which is another listing.
#[tokio::test]
async fn a_token_this_listing_did_not_issue_is_refused() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "token-ruleset", &MEASURING_RULES).await;
    store_table(&router, "tokens", ROWS).await;
    store_table(&router, "others", ROWS).await;
    let paged = given_profile(&router, &engine, "tokens", &["token-ruleset"]).await;
    let other = given_profile(&router, &engine, "others", &["token-ruleset"]).await;
    make_owed_transitions_due(&engine);

    let first_page = ok(
        &router,
        "ListDataQualityStatistics",
        &json!({ "ProfileId": &other, "MaxResults": 1 }),
    )
    .await;
    let issued_elsewhere = first_page
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a page with more behind it hands back a token, got {first_page}"))
        .to_string();

    for (case, token) in [
        ("a value a caller assembled", "the-next-page".to_string()),
        ("the shape of a handle, all zero", "0".repeat(32)),
        (
            "a token issued for the listing of another profile",
            issued_elsewhere,
        ),
    ] {
        let (status, answer) = call(
            &router,
            "ListDataQualityStatistics",
            &json!({ "ProfileId": &paged, "NextToken": &token }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).contains("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {answer}"
        );
        assert_eq!(
            error_message(&answer),
            messages::INVALID_PAGINATION_TOKEN,
            "case {case}: expected the pagination-token refusal, got {answer}"
        );
    }
}

// ---------------------------------------------------------------------------
// A listing changes nothing
// ---------------------------------------------------------------------------

/// The listing REPORTS: a second call answers exactly what the first did, and the stored
/// datapoints a later caller reads are unchanged by having been listed.
#[tokio::test]
async fn listing_the_statistics_changes_nothing_a_later_caller_sees() {
    let (router, engine) = emulator_with_s3();
    store_table(&router, "reread", ROWS).await;
    store_ruleset(&router, "reread-ruleset", &MEASURING_RULES).await;
    let profile = given_profile(&router, &engine, "reread", &["reread-ruleset"]).await;
    make_owed_transitions_due(&engine);

    let first = listed(&router, &json!({ "ProfileId": &profile })).await;
    let again = listed(&router, &json!({ "ProfileId": &profile })).await;
    assert_eq!(
        first, again,
        "a read repeated answers the same way, got {first:?} then {again:?}"
    );
    // Staging more rows and listing again does not re-measure anything: the datapoints are the
    // measurements the RUN took.
    stage_rows(&router, "reread", "1,ACTIVE\n").await;
    let after = listed(&router, &json!({ "ProfileId": &profile })).await;
    assert_eq!(
        first, after,
        "the datapoints are what the run measured, got {after:?}"
    );
}

/// The statistics of a freshly staged run are listable as soon as the clock owed that run its
/// terminal status, without any other call having materialised it: the listing settles what
/// the clock already made due, exactly as the listings of the runs and their results do.
#[tokio::test]
async fn a_listing_reports_the_run_the_clock_had_already_settled() {
    let (router, engine) = emulator_with_s3();
    store_table(&router, "settled", ROWS).await;
    store_ruleset(&router, "settled-ruleset", &["RowCount > 0"]).await;
    let started = ok(
        &router,
        "StartDataQualityRulesetEvaluationRun",
        &json!({
            "DataSource": { "GlueTable": { "DatabaseName": DATABASE, "TableName": "settled" } },
            "Role": ROLE,
            "RulesetNames": ["settled-ruleset"],
        }),
    )
    .await;
    let run_id = started
        .get("RunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start must answer a RunId, got {started}"))
        .to_string();
    // Nothing has read the run yet, so its profile exists only once something materialises the
    // status the clock owed it.
    make_owed_transitions_due(&engine);

    let page = listed(&router, &json!({})).await;
    let listed_run = page
        .first()
        .and_then(|summary| summary.pointer("/RunIdentifier/RunId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the settled run's measurement is listable, got {page:?}"));
    assert_eq!(
        listed_run, run_id,
        "the listing reports the datapoint of the run the clock had settled, got {page:?}"
    );
}
