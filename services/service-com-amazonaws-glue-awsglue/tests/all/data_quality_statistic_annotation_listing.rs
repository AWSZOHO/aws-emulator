// SPDX-License-Identifier: CC0-1.0

//! What `ListDataQualityStatisticAnnotations` REPORTS, and how each criterion narrows it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler. The datapoints are staged
//! through `PublishDataQualityResultV2`, which records them under the ids and at the instants
//! the publisher states — so the instant a datapoint was recorded, which is what this listing
//! orders and narrows by, is stated by the test rather than taken from the clock.
//!
//! RULE under test: the listing reports every datapoint of the account that CARRIES an
//! inclusion annotation, each as a `StatisticAnnotation` naming the profile it is held under,
//! the statistic it is a datapoint of, the instant that statistic was recorded
//! (`StatisticAnnotation$StatisticRecordedOn`) and the annotation it carries with the instant
//! that annotation was last modified; the set is ordered newest recorded first, and every
//! criterion the request names NARROWS it — the `ProfileId` and the `StatisticId` to the
//! datapoints recorded under them, the `TimestampFilter` to the instant window it describes —
//! while one the request leaves out narrows nothing. A datapoint nothing has annotated is
//! reported by no listing of annotations.
//!
//! The rows of each table differ along what the rule generalises over: which criterion narrows
//! the listing, how many of them the request names at once, the value annotated, which profile
//! and which statistic a datapoint belongs to, and where the window's bounds sit relative to
//! the instants the datapoints were recorded at.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    DATA_QUALITY_PROFILE_ID_PREFIX, DATA_QUALITY_STATISTIC_ID_PREFIX,
    STATISTIC_EVALUATION_LEVEL_DATASET,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// A `ProfileId` of the grammar this service mints one in
/// ([`DATA_QUALITY_PROFILE_ID_PREFIX`]), so a row is about the datapoint it addresses and never
/// about the form of its ids.
fn profile_id(nonce: usize) -> String {
    format!("{DATA_QUALITY_PROFILE_ID_PREFIX}{nonce:032x}")
}

/// A `StatisticId` of the grammar this service mints one in
/// ([`DATA_QUALITY_STATISTIC_ID_PREFIX`]).
fn statistic_id(nonce: usize) -> String {
    format!("{DATA_QUALITY_STATISTIC_ID_PREFIX}{nonce:032x}")
}

/// One staged datapoint: the address it is held at, the instant it was recorded, and the
/// annotation written over it, if any.
struct Datapoint {
    profile: String,
    statistic: String,
    recorded_on: i64,
    annotation: Option<&'static str>,
}

/// The whole address of one datapoint: the profile it is held under and the statistic it is a
/// datapoint of, which is the pair every entry of a batch annotation write states in full.
type Address = (String, String);

/// One row of the narrowing table below: the case's name, the criteria the request names, and
/// the addresses the listing must report for it, in the order it must report them.
type NarrowingCase = (&'static str, Value, Vec<Address>);

/// The address one reported annotation names.
fn address(reported: &Value) -> Address {
    let member = |name: &str| {
        reported
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("every reported annotation names its {name}, got {reported}"))
            .to_string()
    };
    (member("ProfileId"), member("StatisticId"))
}

/// The addresses a page reports, in the order the listing returned them.
fn addresses(page: &[Value]) -> Vec<Address> {
    page.iter().map(address).collect()
}

/// The `Annotations` `ListDataQualityStatisticAnnotations` reports for `body`.
async fn listed(router: &MultiServiceRouter, body: &Value) -> Vec<Value> {
    let answer = ok(router, "ListDataQualityStatisticAnnotations", body).await;
    answer
        .get("Annotations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing must report an Annotations list, got {answer}"))
        .clone()
}

/// Four datapoints over two profiles and two statistics, recorded at four distinct instants,
/// three of them annotated — so what the listing reports can be told apart by address, by
/// instant and by whether anything annotated it.
async fn given_annotated_datapoints(router: &MultiServiceRouter) -> Vec<Datapoint> {
    let staged = vec![
        Datapoint {
            profile: profile_id(1),
            statistic: statistic_id(1),
            recorded_on: 1_700_000_100,
            annotation: Some("INCLUDE"),
        },
        Datapoint {
            profile: profile_id(1),
            statistic: statistic_id(2),
            recorded_on: 1_700_000_200,
            annotation: Some("EXCLUDE"),
        },
        Datapoint {
            profile: profile_id(2),
            statistic: statistic_id(1),
            recorded_on: 1_700_000_300,
            annotation: Some("INCLUDE"),
        },
        Datapoint {
            profile: profile_id(2),
            statistic: statistic_id(2),
            recorded_on: 1_700_000_400,
            annotation: None,
        },
    ];

    let statistics: Vec<Value> = staged
        .iter()
        .map(|point| {
            json!({
                "StatisticId": &point.statistic,
                "ProfileId": &point.profile,
                "StatisticName": "RowCount",
                "DoubleValue": 3.0,
                "EvaluationLevel": STATISTIC_EVALUATION_LEVEL_DATASET,
                "ColumnsReferenced": ["id"],
                "RecordedOn": point.recorded_on,
            })
        })
        .collect();
    ok(
        router,
        "PublishDataQualityResultV2",
        &json!({
            "Dimensions": { "cluster": "cluster-1" },
            "EvaluationContext": "ctx-annotation-listing",
            "Score": 1.0,
            "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
            "Statistics": statistics,
            "ClientToken": "annotation-listing-publish",
        }),
    )
    .await;

    // "the list must refer to a single statisticId across multiple profileIds"
    // (`BatchPutDataQualityStatisticAnnotationRequest$InclusionAnnotations`), so the staged
    // annotations are written one statistic at a time.
    for statistic in [statistic_id(1), statistic_id(2)] {
        let entries: Vec<Value> = staged
            .iter()
            .filter(|point| point.statistic == statistic)
            .filter_map(|point| {
                point.annotation.map(|value| {
                    json!({
                        "ProfileId": &point.profile,
                        "StatisticId": &point.statistic,
                        "InclusionAnnotation": value,
                    })
                })
            })
            .collect();
        let answer = ok(
            router,
            "BatchPutDataQualityStatisticAnnotation",
            &json!({ "InclusionAnnotations": entries }),
        )
        .await;
        let failed = answer
            .get("FailedInclusionAnnotations")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("the batch must report a FailedInclusionAnnotations list, got {answer}")
            });
        assert!(
            failed.is_empty(),
            "statistic {statistic}: every staged datapoint is one this account holds, got \
             {failed:?}"
        );
    }

    staged
}

/// The listing reports every annotated datapoint, newest recorded first, each carrying its own
/// address, the instant its statistic was recorded and the annotation written over it — and
/// reports the datapoint nothing annotated not at all.
#[tokio::test]
async fn the_annotations_listing_reports_each_annotated_datapoint_newest_recorded_first() {
    let router = emulator();
    let staged = given_annotated_datapoints(&router).await;

    let mut annotated: Vec<&Datapoint> = staged
        .iter()
        .filter(|point| point.annotation.is_some())
        .collect();
    annotated.sort_by_key(|point| std::cmp::Reverse(point.recorded_on));
    let expected: Vec<Address> = annotated
        .iter()
        .map(|point| (point.profile.clone(), point.statistic.clone()))
        .collect();

    let page = listed(&router, &json!({})).await;
    assert_eq!(
        addresses(&page),
        expected,
        "case \"every annotated datapoint\": expected the annotated datapoints newest recorded \
         first, got {page:?}"
    );

    let unannotated: Vec<Address> = staged
        .iter()
        .filter(|point| point.annotation.is_none())
        .map(|point| (point.profile.clone(), point.statistic.clone()))
        .collect();
    for absent in &unannotated {
        assert!(
            !addresses(&page).contains(absent),
            "case \"an unannotated datapoint\": {absent:?} carries no annotation, so no listing \
             of annotations reports it, got {page:?}"
        );
    }

    for (point, reported) in annotated.iter().zip(page.iter()) {
        let case = format!("{}/{}", point.profile, point.statistic);
        assert_eq!(
            reported.get("StatisticRecordedOn").and_then(Value::as_f64),
            Some(point.recorded_on as f64),
            "case {case:?}: expected the instant the statistic was recorded \
             ({}), got {reported}",
            point.recorded_on
        );
        assert_eq!(
            reported
                .pointer("/InclusionAnnotation/Value")
                .and_then(Value::as_str),
            point.annotation,
            "case {case:?}: expected the annotation written over the datapoint ({:?}), got \
             {reported}",
            point.annotation
        );
        // The instant the annotation was last modified is when the WRITE happened, so what is
        // asserted is that the read reports one, not which instant this run wrote at.
        assert!(
            reported
                .pointer("/InclusionAnnotation/LastModifiedOn")
                .and_then(Value::as_f64)
                .is_some(),
            "case {case:?}: every reported annotation states when it was last modified, got \
             {reported}"
        );
    }
}

/// Each criterion the request names narrows what the listing reports, several of them narrow
/// together, and one it leaves out narrows nothing.
///
/// The rows span the criteria a request can name and the places a window's bounds can sit: a
/// bound admits an instant strictly inside the window, so a datapoint recorded exactly ON a
/// bound is not among the rows that bound admits.
#[tokio::test]
async fn each_criterion_the_annotations_listing_names_narrows_what_it_reports() {
    let router = emulator();
    given_annotated_datapoints(&router).await;

    let (first_profile, second_profile) = (profile_id(1), profile_id(2));
    let (first_statistic, second_statistic) = (statistic_id(1), statistic_id(2));
    let held_by_nobody = profile_id(9);

    let rows: Vec<NarrowingCase> = vec![
        (
            "no criterion at all",
            json!({}),
            vec![
                (second_profile.clone(), first_statistic.clone()),
                (first_profile.clone(), second_statistic.clone()),
                (first_profile.clone(), first_statistic.clone()),
            ],
        ),
        (
            "one profile",
            json!({ "ProfileId": &first_profile }),
            vec![
                (first_profile.clone(), second_statistic.clone()),
                (first_profile.clone(), first_statistic.clone()),
            ],
        ),
        (
            "the other profile, which also holds an unannotated datapoint",
            json!({ "ProfileId": &second_profile }),
            vec![(second_profile.clone(), first_statistic.clone())],
        ),
        (
            "one statistic, across both profiles",
            json!({ "StatisticId": &first_statistic }),
            vec![
                (second_profile.clone(), first_statistic.clone()),
                (first_profile.clone(), first_statistic.clone()),
            ],
        ),
        (
            "the other statistic",
            json!({ "StatisticId": &second_statistic }),
            vec![(first_profile.clone(), second_statistic.clone())],
        ),
        (
            "both ids, which address one datapoint",
            json!({ "ProfileId": &first_profile, "StatisticId": &first_statistic }),
            vec![(first_profile.clone(), first_statistic.clone())],
        ),
        (
            "a well-formed profile id this account holds no datapoint under",
            json!({ "ProfileId": &held_by_nobody }),
            vec![],
        ),
        (
            "a window the middle datapoints sit strictly inside",
            json!({
                "TimestampFilter": {
                    "RecordedAfter": 1_700_000_100_i64,
                    "RecordedBefore": 1_700_000_400_i64,
                },
            }),
            vec![
                (second_profile.clone(), first_statistic.clone()),
                (first_profile.clone(), second_statistic.clone()),
            ],
        ),
        (
            "a RecordedBefore sitting on the instant the newest annotated datapoint was recorded",
            json!({ "TimestampFilter": { "RecordedBefore": 1_700_000_300_i64 } }),
            vec![
                (first_profile.clone(), second_statistic.clone()),
                (first_profile.clone(), first_statistic.clone()),
            ],
        ),
        (
            "a window before every datapoint",
            json!({ "TimestampFilter": { "RecordedBefore": 1_700_000_100_i64 } }),
            vec![],
        ),
        (
            "a statistic and a window together",
            json!({
                "StatisticId": &first_statistic,
                "TimestampFilter": { "RecordedAfter": 1_700_000_200_i64 },
            }),
            vec![(second_profile.clone(), first_statistic.clone())],
        ),
        (
            "a statistic and a window that admit nothing together",
            json!({
                "StatisticId": &second_statistic,
                "TimestampFilter": { "RecordedAfter": 1_700_000_300_i64 },
            }),
            vec![],
        ),
    ];

    for (case, body, expected) in rows {
        let page = listed(&router, &body).await;
        assert_eq!(
            addresses(&page),
            expected,
            "case {case:?}: expected {expected:?}, got {page:?}"
        );
    }
}
