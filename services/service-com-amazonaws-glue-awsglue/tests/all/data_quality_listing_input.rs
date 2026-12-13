// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a Glue DATA QUALITY LISTING reads out of its input before it
//! reports a page: the window its filter criteria describe, the data source they filter by,
//! and the continuation token they resume from.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test, over the four data quality listings that filter by a time window and
//! page over the same order (`ListDataQualityResults`, `ListDataQualityResultsV2`,
//! `ListDataQualityRuleRecommendationRuns`, `ListDataQualityRulesetEvaluationRuns`):
//!
//! * criteria naming BOTH bounds of their window describe the span between them, so an
//!   `…After` bound that is not strictly before the `…Before` bound describes a span no
//!   instant can sit in and is refused as bad input, naming the two members and the two
//!   instants the request submitted; criteria naming one bound or none narrow by a window
//!   every instant can sit in and are served;
//! * criteria have to name the data source they filter by: the V2 results listing filters by
//!   a plain `GlueTable` and admits that member alone, the other three take either kind of
//!   Glue table, and criteria naming no table at all are refused — each listing wording its
//!   own refusal;
//! * a `NextToken` is an opaque handle this store issued for THAT listing: the one a listing
//!   handed out resumes its own walk, and a value the store did not issue for it — one a
//!   caller assembled, and one issued for another listing — names no position at all and is
//!   refused rather than read as a place in the order.
//!
//! Every refusal is the listing's own modelled `InvalidInputException` (HTTP 400).

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::{
    DATA_SOURCE_MUST_CONTAIN_ONLY_GLUE_TABLE, DATA_SOURCE_REQUIRES_A_TABLE,
    GLUE_TABLE_REQUIRED_WITH_FILTER_CRITERIA, INVALID_DATA_QUALITY_PAGINATION_TOKEN,
};

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The IAM role a recommendation-run start names.
const ROLE: &str = "arn:aws:iam::000000000000:role/glue-data-quality-role";

/// The database the tables below live in.
const DATABASE: &str = "dq_listing_db";

/// The table every filter below addresses.
const TABLE: &str = "listing_table";

/// A second table, so two recommendation runs can be in flight at once: a start for a table
/// one run is already covering is the service's own `ConflictException`.
const OTHER_TABLE: &str = "other_listing_table";

/// The four data quality listings this suite drives, each with the members its own filter
/// criteria state the window's bounds at: the `…After` bound, then the `…Before` bound.
const WINDOWED_LISTINGS: [(&str, &str, &str); 4] = [
    ("ListDataQualityResults", "StartedAfter", "StartedBefore"),
    (
        "ListDataQualityResultsV2",
        "PublishedAfter",
        "PublishedBefore",
    ),
    (
        "ListDataQualityRuleRecommendationRuns",
        "StartedAfter",
        "StartedBefore",
    ),
    (
        "ListDataQualityRulesetEvaluationRuns",
        "StartedAfter",
        "StartedBefore",
    ),
];

/// Whether `listing`'s filter criteria REQUIRE the data source — the two run listings model
/// `DataSource` as `@required` of their filter, so criteria for them always carry one.
fn requires_a_data_source(listing: &str) -> bool {
    matches!(
        listing,
        "ListDataQualityRuleRecommendationRuns" | "ListDataQualityRulesetEvaluationRuns"
    )
}

/// A `DataSource` addressing [`DATABASE`].[`TABLE`] through its plain `GlueTable` member.
fn glue_table_source() -> Value {
    json!({ "GlueTable": { "DatabaseName": DATABASE, "TableName": TABLE } })
}

/// The filter criteria `listing` takes, carrying `window` and — where that listing's criteria
/// require one — the plain Glue table above.
fn filter_for(listing: &str, window: Value) -> Value {
    let mut filter = window;
    if requires_a_data_source(listing) {
        filter["DataSource"] = glue_table_source();
    }
    filter
}

/// One instant as a refusal of this service renders it, and the epoch second it stands for:
/// the day of the week, the month, the day, the time of day, the zone and the year, in UTC.
/// Each pair below is computed by hand, so the rendering a refusal has to produce is stated
/// here rather than read back off the service.
const LEAP_DAY: (i64, &str) = (1_709_168_523, "Thu Feb 29 01:02:03 UTC 2024");

/// See [`LEAP_DAY`]: the first instant of the year 2000.
const MILLENNIUM: (i64, &str) = (946_684_800, "Sat Jan 01 00:00:00 UTC 2000");

/// See [`LEAP_DAY`]: the epoch itself.
const EPOCH: (i64, &str) = (0, "Thu Jan 01 00:00:00 UTC 1970");

/// One row of the window table: the listing, the bounds its criteria name, and whether the
/// window they describe can hold an instant.
struct WindowCase {
    case: &'static str,
    listing: &'static str,
    /// The `…After` bound, where the criteria name one.
    after: Option<(i64, &'static str)>,
    /// The `…Before` bound, where the criteria name one.
    before: Option<(i64, &'static str)>,
    /// Whether the pair describes a window an instant can sit in.
    ordered: bool,
}

/// Criteria whose window can hold no instant are refused, naming both bounds as the request
/// submitted them; criteria whose window can hold one are served.
///
/// The rows differ along which listing is asked, how far apart the bounds are, whether they
/// name the same instant, whether the pair is inverted, and whether the criteria name one
/// bound or none at all.
#[tokio::test]
async fn a_filter_window_that_can_hold_no_instant_is_refused() {
    let router = emulator();

    let mut cases: Vec<WindowCase> = Vec::new();
    for (listing, _, _) in WINDOWED_LISTINGS {
        cases.push(WindowCase {
            case: "the bounds inverted by years",
            listing,
            after: Some(LEAP_DAY),
            before: Some(MILLENNIUM),
            ordered: false,
        });
        cases.push(WindowCase {
            case: "both bounds naming the same instant",
            listing,
            after: Some(EPOCH),
            before: Some(EPOCH),
            ordered: false,
        });
        cases.push(WindowCase {
            case: "the bounds in order",
            listing,
            after: Some(MILLENNIUM),
            before: Some(LEAP_DAY),
            ordered: true,
        });
        cases.push(WindowCase {
            case: "the lower bound alone",
            listing,
            after: Some(LEAP_DAY),
            before: None,
            ordered: true,
        });
        cases.push(WindowCase {
            case: "the upper bound alone",
            listing,
            after: None,
            before: Some(EPOCH),
            ordered: true,
        });
        cases.push(WindowCase {
            case: "neither bound",
            listing,
            after: None,
            before: None,
            ordered: true,
        });
    }

    for WindowCase {
        case,
        listing,
        after,
        before,
        ordered,
    } in cases
    {
        let (_, after_member, before_member) = WINDOWED_LISTINGS
            .iter()
            .find(|(name, _, _)| *name == listing)
            .copied()
            .unwrap_or_else(|| panic!("case {case:?}: {listing} must be one of the listings"));
        let mut window = json!({});
        if let Some((seconds, _)) = after {
            window[after_member] = json!(seconds);
        }
        if let Some((seconds, _)) = before {
            window[before_member] = json!(seconds);
        }
        let body = json!({ "Filter": filter_for(listing, window) });
        let (status, answer) = call(&router, listing, &body).await;

        if ordered {
            assert_eq!(
                status, 200,
                "case {case:?} on {listing}: a window an instant can sit in is served, got \
                 {status} with {answer}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?} on {listing}: a window no instant can sit in is refused, got \
             {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("InvalidInputException"),
            "case {case:?} on {listing}: expected InvalidInputException, got {} in {answer}",
            error_code(&answer)
        );
        let (_, rendered_after) = after.unwrap_or(EPOCH);
        let (_, rendered_before) = before.unwrap_or(EPOCH);
        assert_eq!(
            error_message(&answer),
            format!(
                "{after_member} {rendered_after} must be before {before_member} \
                 {rendered_before}"
            ),
            "case {case:?} on {listing}: the refusal names both members and both submitted \
             instants, got {:?}",
            error_message(&answer)
        );
    }
}

/// One row of the data-source table: the listing, the `DataSource` its criteria carry, and the
/// message it is refused with — or `None` where the criteria are served.
struct DataSourceCase {
    case: &'static str,
    listing: &'static str,
    /// The `DataSource` the criteria carry, exactly as the request sends it.
    data_source: Value,
    /// The sentence the refusal must carry, or `None` for criteria the listing serves.
    refusal: Option<&'static str>,
}

/// The data source a filtered data quality listing admits: the V2 results listing filters by a
/// plain `GlueTable` and admits that member alone, the other three take either kind of Glue
/// table, and criteria addressing no table at all are refused — each listing wording its own
/// refusal.
///
/// The rows differ along which listing is asked, which of the two members of a `DataSource`
/// the criteria carry, whether they carry both, and whether they carry neither.
#[tokio::test]
async fn a_filtered_listing_admits_the_data_source_it_filters_by() {
    let router = emulator();
    let data_quality_table =
        json!({ "DataQualityGlueTable": { "DatabaseName": DATABASE, "TableName": TABLE } });
    let both = json!({
        "GlueTable": { "DatabaseName": DATABASE, "TableName": TABLE },
        "DataQualityGlueTable": { "DatabaseName": DATABASE, "TableName": TABLE },
    });

    let cases: Vec<DataSourceCase> = vec![
        DataSourceCase {
            case: "the plain table on the V2 results listing",
            listing: "ListDataQualityResultsV2",
            data_source: glue_table_source(),
            refusal: None,
        },
        DataSourceCase {
            case: "the data quality table on the V2 results listing",
            listing: "ListDataQualityResultsV2",
            data_source: data_quality_table.clone(),
            refusal: Some(DATA_SOURCE_MUST_CONTAIN_ONLY_GLUE_TABLE),
        },
        DataSourceCase {
            case: "both tables on the V2 results listing",
            listing: "ListDataQualityResultsV2",
            data_source: both.clone(),
            refusal: Some(DATA_SOURCE_MUST_CONTAIN_ONLY_GLUE_TABLE),
        },
        DataSourceCase {
            case: "no table at all on the V2 results listing",
            listing: "ListDataQualityResultsV2",
            data_source: json!({}),
            refusal: Some(DATA_SOURCE_MUST_CONTAIN_ONLY_GLUE_TABLE),
        },
        DataSourceCase {
            case: "the plain table on the recommendation run listing",
            listing: "ListDataQualityRuleRecommendationRuns",
            data_source: glue_table_source(),
            refusal: None,
        },
        DataSourceCase {
            case: "the data quality table on the recommendation run listing",
            listing: "ListDataQualityRuleRecommendationRuns",
            data_source: data_quality_table.clone(),
            refusal: None,
        },
        DataSourceCase {
            case: "no table at all on the recommendation run listing",
            listing: "ListDataQualityRuleRecommendationRuns",
            data_source: json!({}),
            refusal: Some(GLUE_TABLE_REQUIRED_WITH_FILTER_CRITERIA),
        },
        DataSourceCase {
            case: "the data quality table on the V1 results listing",
            listing: "ListDataQualityResults",
            data_source: data_quality_table.clone(),
            refusal: None,
        },
        DataSourceCase {
            case: "no table at all on the V1 results listing",
            listing: "ListDataQualityResults",
            data_source: json!({}),
            refusal: Some(DATA_SOURCE_REQUIRES_A_TABLE),
        },
        DataSourceCase {
            case: "the data quality table on the evaluation run listing",
            listing: "ListDataQualityRulesetEvaluationRuns",
            data_source: data_quality_table,
            refusal: None,
        },
        DataSourceCase {
            case: "no table at all on the evaluation run listing",
            listing: "ListDataQualityRulesetEvaluationRuns",
            data_source: json!({}),
            refusal: Some(DATA_SOURCE_REQUIRES_A_TABLE),
        },
    ];

    for DataSourceCase {
        case,
        listing,
        data_source,
        refusal,
    } in cases
    {
        let body = json!({ "Filter": { "DataSource": data_source } });
        let (status, answer) = call(&router, listing, &body).await;
        match refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?}: the criteria name a data source the listing filters by, got \
                 {status} with {answer}"
            ),
            Some(message) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: the criteria name no data source the listing filters by, so \
                     they are refused, got {status} with {answer}"
                );
                assert!(
                    error_code(&answer).ends_with("InvalidInputException"),
                    "case {case:?}: expected InvalidInputException, got {} in {answer}",
                    error_code(&answer)
                );
                assert_eq!(
                    error_message(&answer),
                    message,
                    "case {case:?}: expected the listing's own refusal, got {:?}",
                    error_message(&answer)
                );
            }
        }
    }
}

/// A `NextToken` a listing did not issue names no position and is refused; the one it issued
/// resumes its own walk.
///
/// The forged values below span what a caller can assemble — a plain name, a value shaped like
/// an ordering key, an empty-looking handle, a handle of the right width — plus the one case
/// no caller assembles: a token this store issued for ANOTHER of its listings.
#[tokio::test]
async fn a_pagination_token_a_listing_did_not_issue_is_refused() {
    let router = emulator();
    // Two recommendation runs, each over its own table, so the listing of them has a second
    // page and hands out a token to resume at. (Two runs over ONE table at once is the
    // service's own conflict, which is not what this test is about.)
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    for table in [TABLE, OTHER_TABLE] {
        ok(
            &router,
            "CreateTable",
            &json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": table,
                    "TableType": "EXTERNAL_TABLE",
                    "StorageDescriptor": {
                        "Location": format!("s3://bucket/{table}/"),
                        "Columns": [{ "Name": "id", "Type": "string" }],
                    },
                },
            }),
        )
        .await;
        ok(
            &router,
            "StartDataQualityRuleRecommendationRun",
            &json!({
                "DataSource": { "GlueTable": { "DatabaseName": DATABASE, "TableName": table } },
                "Role": ROLE,
            }),
        )
        .await;
    }

    // The first page of the recommendation runs, which is where the token under test comes
    // from.
    let first = ok(
        &router,
        "ListDataQualityRuleRecommendationRuns",
        &json!({ "MaxResults": 1 }),
    )
    .await;
    let issued = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a page that is not the last hands out a NextToken, got {first}"))
        .to_string();
    assert_eq!(
        first.get("Runs").and_then(Value::as_array).map(Vec::len),
        Some(1),
        "a page of one holds one run, got {first}"
    );

    // The token the listing issued resumes its own walk.
    let resumed = ok(
        &router,
        "ListDataQualityRuleRecommendationRuns",
        &json!({ "MaxResults": 1, "NextToken": &issued }),
    )
    .await;
    assert_eq!(
        resumed.get("Runs").and_then(Value::as_array).map(Vec::len),
        Some(1),
        "the issued token resumes at the next run, got {resumed}"
    );
    assert_ne!(
        resumed.get("Runs"),
        first.get("Runs"),
        "the page the token resumes at is not the page it was issued on, got {resumed}"
    );

    // A token one listing issued is honoured by that listing alone.
    for (listing, _, _) in WINDOWED_LISTINGS {
        if listing == "ListDataQualityRuleRecommendationRuns" {
            continue;
        }
        let (status, answer) = call(
            &router,
            listing,
            &json!({ "Filter": filter_for(listing, json!({})), "NextToken": &issued }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {listing}: a token another listing issued names no position in this one, got \
             {status} with {answer}"
        );
    }

    let forged = [
        ("a plain name", "listing_table".to_string()),
        (
            "a value shaped like an ordering key",
            "00000000001700000000:dqrun-0123456789abcdef".to_string(),
        ),
        ("a single character", "x".to_string()),
        (
            "a handle of the issued width, all zero",
            "0".repeat(issued.chars().count()),
        ),
        (
            "the issued handle with its last character dropped",
            issued[..issued.len() - 1].to_string(),
        ),
    ];
    for (listing, _, _) in WINDOWED_LISTINGS {
        for (case, token) in &forged {
            let (status, answer) = call(
                &router,
                listing,
                &json!({ "Filter": filter_for(listing, json!({})), "NextToken": token }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?} on {listing}: a token this store did not issue is refused, got \
                 {status} with {answer}"
            );
            assert!(
                error_code(&answer).ends_with("InvalidInputException"),
                "case {case:?} on {listing}: expected InvalidInputException, got {} in {answer}",
                error_code(&answer)
            );
            assert_eq!(
                error_message(&answer),
                INVALID_DATA_QUALITY_PAGINATION_TOKEN,
                "case {case:?} on {listing}: the refusal states the token is invalid and echoes \
                 nothing of it, got {:?}",
                error_message(&answer)
            );
        }
    }
}
