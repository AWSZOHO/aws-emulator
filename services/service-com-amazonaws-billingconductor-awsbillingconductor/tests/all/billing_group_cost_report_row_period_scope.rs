// SPDX-License-Identifier: CC0-1.0

//! WHICH BILLING PERIODS a single-group margin summary reports ROWS for, end to end over
//! the service's real `restJson1` wire through [`MultiServiceRouter::dispatch`] — the same
//! path the production router serves.
//!
//! RULE: a billing group bills a consolidated family FOR a billing period, so the periods a
//! margin summary reports on are the periods of the request's `BillingPeriodRange` the
//! group was BILLING in — from the period it was created in through the last period before
//! a delete took it — and no others: a breakdown by `BILLING_PERIOD` reports one row per
//! such period, a period the group was not billing in is no row and lends no charge to a
//! row that spans periods, and a range covering none of those periods references a resource
//! that doesn't exist (HTTP 404). ONE rule, so the periods the report answers for are
//! exactly the periods the period-scoped listings report the group in
//! (`ListBillingGroupCostReports`).
//!
//! `tests/all/billing_group_cost_report_period_scope.rs` owns WHETHER a range is served at
//! all and `tests/all/billing_group_cost_report.rs` what a served period's summary
//! CONTAINS; this suite owns which periods of a served range are rows — the straddling
//! ranges, which the all-or-nothing gate alone does not answer.
//!
//! The rows differ along what the rule generalises over: how long the group billed (still
//! live, one period, three, none at all), where that life falls relative to the current
//! billing period, where the range falls relative to that life (before it, straddling its
//! start, inside it, straddling the delete, from the delete on, after it), how many months
//! the range covers (one, two, three, the published maximum of twelve) and whether the
//! caller bounds the page.
//!
//! The wire can neither create nor delete a group in a PAST billing period — a write
//! happens now — so a row writes through the real wire and then backdates the stored
//! instants, the one thing the test cannot ask the service for. The harness, the backdating
//! and the month arithmetic are the ones this crate's period-scoped suites share.

use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::ComAmazonawsBillingconductorAwsbillingconductorState as BillingConductorState;

use crate::billing_group_billing_periods::{current_period, primary_account_id, Emulator};
use crate::pricing_rule_association_periods::{period_start_millis, shift_period};

/// The single-group margin summary under test, the period-scoped listing of the same
/// summary that has to agree with it, and the write that gives a period a charge.
const GET_REPORT_PATH: &str = "/get-billing-group-cost-report";
const LIST_REPORTS_PATH: &str = "/list-billing-group-cost-reports";
const CREATE_ITEM_PATH: &str = "/create-custom-line-item";

/// The smallest page this read can be asked for: the minimum of the modelled
/// `MaxBillingGroupCostReportResults` range (200..300,
/// `smithy_query(query="operation",operation="GetBillingGroupCostReport")`).
const SMALLEST_PAGE: i64 = 200;

/// Backdate `group`'s creation to `period`, as if the creating call had been made in that
/// billing period — the way a world where a group already billed in a closed period is set
/// up, which no request can ask for (a create happens now). The group's only generation
/// starts there too, since nothing has superseded it yet.
///
/// Taken on the ENGINE rather than on one harness, because every suite whose subject is
/// what a report of a PAST period holds needs the group to have been billing then: the
/// cost-report suites share this one backdating
/// (`tests/all/billing_group_cost_report.rs`,
/// `tests/all/custom_line_item_creation_billing_period.rs`).
pub(crate) fn created_in(engine: &::engine::InMemoryEngine, group: &str, period: &str) {
    let at = period_start_millis(period);
    let state = engine.state::<BillingConductorState>();
    let mut state = state.lock();
    let record = state
        .billing_groups
        .get_mut(group)
        .unwrap_or_else(|| panic!("setup created_in: {group} was created above"));
    record.creation_time_millis = at;
    record.last_modified_time_millis = at;
}

/// The value a report REPORTS a billing period as in a breakdown attribute — the month by
/// name and the four-digit year, which
/// `tests/all/billing_group_cost_report_period_attribute.rs` owns; here it is only how a
/// reported row names the period it is for.
fn reported_period(billing_period: &str) -> String {
    service_com_amazonaws_billingconductor_awsbillingconductor::state::reported_billing_period(
        billing_period,
    )
}

/// The wire error code of a failure response (`__type`), without any namespace.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One expected row of a breakdown: its `Attributes` as `(Key, Value)` pairs in response
/// order, and the pro forma cost it carries.
type ExpectedRow = (Vec<(String, String)>, f64);

/// One row of the table: a billing group created `created` months from the current billing
/// period and, when `deleted` names a month, deleted in that one.
struct Row {
    case: &'static str,
    /// Names differ along the characters the modelled `BillingGroupName` pattern
    /// `^[a-zA-Z0-9_\+=\.\-@]+$` allows
    /// (`smithy_query(query="shape",shape="BillingGroupName")`).
    name: &'static str,
    created: i64,
    /// `None` for a group the store still holds, which has no last billing period.
    deleted: Option<i64>,
}

/// The rows differ along how long the group billed and where that life falls relative to the
/// CURRENT billing period: a live group created in it, one created a month back, one created
/// eleven months back, and deleted groups whose life ran for one period, for three, and for
/// no period at all.
const ROWS: &[Row] = &[
    Row {
        case: "a live group created in the current billing period",
        name: "Rows_Now",
        created: 0,
        deleted: None,
    },
    Row {
        case: "a live group created in the previous billing period",
        name: "Rows@Prev",
        created: -1,
        deleted: None,
    },
    Row {
        case: "a live group created eleven months back",
        name: "Rows-Eleven",
        created: -11,
        deleted: None,
    },
    Row {
        case: "a deleted group that billed for one period",
        name: "Rows+One",
        created: -2,
        deleted: Some(-1),
    },
    Row {
        case: "a deleted group that billed for three periods",
        name: "Rows.Three",
        created: -4,
        deleted: Some(-1),
    },
    Row {
        case: "a group created and deleted in one billing period, so it billed in none",
        name: "Rows_Never",
        created: -3,
        deleted: Some(-3),
    },
];

/// Was this row's group BILLING in the period `offset` months from the current one? From the
/// period it was created in through the last period before the delete, and with no end at
/// all while the store still holds it.
fn billing(row: &Row, offset: i64) -> bool {
    offset >= row.created && row.deleted.is_none_or(|deleted| offset < deleted)
}

/// The ranges one row is read over: `(case, the first month as an offset from the current
/// billing period, how many months the half-open range covers)`.
///
/// Every span is named relative to the row's own life rather than by a fixed month, so each
/// case means the same thing whatever month the suite runs in, and none is longer than the
/// twelve months the model publishes ("You can specify up to 12 months",
/// `smithy_query(query="doc",shape="GetBillingGroupCostReportInput",member="BillingPeriodRange")`).
fn probes(row: &Row) -> Vec<(String, i64, i64)> {
    let mut probes = vec![
        (
            "the month before the creation and the creation month".to_string(),
            row.created - 1,
            2,
        ),
        (
            "the two months before the creation and the creation month".to_string(),
            row.created - 2,
            3,
        ),
        ("the creation month alone".to_string(), row.created, 1),
        (
            "the three months from the creation on".to_string(),
            row.created,
            3,
        ),
        (
            "the twelve months around the creation".to_string(),
            row.created - 6,
            12,
        ),
        (
            "the two months after the creation".to_string(),
            row.created + 1,
            2,
        ),
        (
            "the twelve months before the creation".to_string(),
            row.created - 12,
            12,
        ),
    ];
    if let Some(deleted) = row.deleted {
        probes.push((
            "the two months before the delete and the month of it".to_string(),
            deleted - 2,
            3,
        ));
        probes.push((
            "the month of the delete and the one after".to_string(),
            deleted,
            2,
        ));
        probes.push((
            "the twelve months around the delete".to_string(),
            deleted - 6,
            12,
        ));
    }
    probes
}

/// The periods a `BILLING_PERIOD` breakdown reports, read off the `Attributes` of the rows,
/// with every row asserted to name the group it is of.
fn reported_periods(case: &str, group: &str, body: &Value) -> Vec<String> {
    let rows = body["BillingGroupCostReportResults"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        body.get("NextToken"),
        None,
        "case {case}: one page holds every row here, so no NextToken is due; got {body:?}"
    );
    rows.iter()
        .map(|row| {
            assert_eq!(
                row["Arn"].as_str(),
                Some(group),
                "case {case}: expected every row to name the group asked about, got {row:?}"
            );
            let attributes = row["Attributes"].as_array().cloned().unwrap_or_default();
            let keys: Vec<Option<&str>> = attributes
                .iter()
                .map(|attribute| attribute["Key"].as_str())
                .collect();
            assert_eq!(
                keys,
                vec![Some("BILLING_PERIOD")],
                "case {case}: expected the row's one attribute to be the billing period, got \
                 {row:?}"
            );
            attributes[0]["Value"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The pro forma cost of one row, read as the decimal its string carries.
fn proforma(case: &str, row: &Value) -> f64 {
    let text = row["ProformaCost"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a ProformaCost member, got {row:?}"));
    text.parse::<f64>()
        .unwrap_or_else(|_| panic!("case {case}: expected a decimal ProformaCost, got {text:?}"))
}

/// Does `ListBillingGroupCostReports` report an element for `group` in `period` — the
/// sibling report of the same charges, scoped to one period?
async fn listed_in(em: &Emulator, case: &str, group: &str, period: &str) -> bool {
    let (status, body) = em
        .post(
            LIST_REPORTS_PATH,
            &json!({"BillingPeriod": period, "Filters": {"BillingGroupArns": [group]}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: ListBillingGroupCostReports expected 200, got {status} with {body:?}"
    );
    body["BillingGroupCostReports"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|element| element["Arn"].as_str() == Some(group))
}

/// A report request of `group` over the half-open range `[start, end)`, broken down by
/// billing period, with the page bound `max_results` names.
fn period_breakdown(group: &str, start: &str, end: &str, max_results: Option<i64>) -> Value {
    let mut request = json!({
        "Arn": group,
        "BillingPeriodRange": {
            "InclusiveStartBillingPeriod": start,
            "ExclusiveEndBillingPeriod": end,
        },
        "GroupBy": ["BILLING_PERIOD"],
    });
    if let Some(max_results) = max_results {
        request["MaxResults"] = json!(max_results);
    }
    request
}

/// THE RULE: a breakdown by billing period reports one row per period of the range the group
/// was BILLING in and none for a period it was not, whichever side of the group's life the
/// range straddles — and a range covering none of those periods is refused as a resource
/// that doesn't exist.
#[tokio::test]
async fn a_period_breakdown_reports_only_the_periods_the_group_was_billing_in() {
    let em = Emulator::new();
    let plan = em.create_plan("RowPeriodScopePlan").await;
    let now = current_period();

    for (index, row) in ROWS.iter().enumerate() {
        let account = primary_account_id(index);
        let group = em.create_group(row.name, &plan, &account, &json!({})).await;
        em.created_in(&group, &shift_period(&now, row.created));
        if let Some(deleted) = row.deleted {
            em.delete_group(row.case, &group).await;
            em.deleted_in(&group, &shift_period(&now, deleted));
        }

        for (probe, first, months) in probes(row) {
            let case = format!("{} read over {probe}", row.case);
            let start = shift_period(&now, first);
            let end = shift_period(&now, first + months);
            // The periods of this range the group was billing in, in the order the rows run.
            let due: Vec<String> = (first..first + months)
                .filter(|offset| billing(row, *offset))
                .map(|offset| reported_period(&shift_period(&now, offset)))
                .collect();

            let (status, body) = em
                .post(GET_REPORT_PATH, &period_breakdown(&group, &start, &end, None))
                .await;
            if due.is_empty() {
                assert_eq!(
                    status, 404,
                    "case {case}: the range {start}..{end} covers no period the group was \
                     billing in, so HTTP 404 is due; got {status} with {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case}: expected the modelled ResourceNotFoundException, got {body:?}"
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {case}: the range {start}..{end} covers a period the group was billing \
                 in, so HTTP 200 is due; got {status} with {body:?}"
            );
            assert_eq!(
                reported_periods(&case, &group, &body),
                due,
                "case {case}: expected a row for exactly the periods of {start}..{end} the \
                 group was billing in, got {body:?}"
            );

            // A page bound the caller names does not change which periods are rows: the
            // periods that held no such group never occupied the page.
            let (bounded_status, bounded) = em
                .post(
                    GET_REPORT_PATH,
                    &period_breakdown(&group, &start, &end, Some(SMALLEST_PAGE)),
                )
                .await;
            assert_eq!(
                bounded_status, 200,
                "case {case}: expected the bounded page to be served, got {bounded_status} \
                 with {bounded:?}"
            );
            assert_eq!(
                reported_periods(&case, &group, &bounded),
                due,
                "case {case}: expected the bounded page to carry those same rows, got \
                 {bounded:?}"
            );

            // ONE rule: for a short range, the period-scoped sibling report reports the
            // group for a period exactly when that period is a row here.
            if months <= 3 {
                for offset in first..first + months {
                    let period = shift_period(&now, offset);
                    let listed = listed_in(&em, &case, &group, &period).await;
                    let is_row = due.contains(&reported_period(&period));
                    assert_eq!(
                        listed, is_row,
                        "case {case}: ListBillingGroupCostReports reports the group for \
                         {period} = {listed}, but the breakdown has a row for it = {is_row}"
                    );
                }
            }
        }
    }
}

/// THE RULE's reach: a charge an item places in a period the group was NOT billing in is no
/// part of the summary at all — not a row of a breakdown by billing period, not a product of
/// a breakdown by product, and no part of the one row the same range answers with no
/// breakdown, whose amount the period rows still add up to.
#[tokio::test]
async fn a_charge_in_a_period_the_group_was_not_billing_in_is_no_part_of_the_summary() {
    let em = Emulator::new();
    let plan = em.create_plan("RowChargeScopePlan").await;
    let now = current_period();
    // A group created in the CURRENT billing period, so the previous one held no such
    // group, and two custom line items whose own ranges reach back into that period — the
    // earliest period a create may name.
    let group = em
        .create_group("Rows_Charges", &plan, &primary_account_id(0), &json!({}))
        .await;
    let previous = shift_period(&now, -1);
    for (name, charge_value, presentation, end) in [
        ("Rows_Open", 10.0, None, None),
        ("Rows_Closed", 9.0, Some("S3"), Some(now.clone())),
    ] {
        let mut range = json!({ "InclusiveStartBillingPeriod": previous });
        if let Some(end) = end {
            range["ExclusiveEndBillingPeriod"] = json!(end);
        }
        let mut body = json!({
            "Name": name,
            "Description": format!("the {name} custom line item"),
            "BillingGroupArn": group,
            "ChargeDetails": { "Type": "FEE", "Flat": { "ChargeValue": charge_value } },
            "BillingPeriodRange": range,
        });
        if let Some(service) = presentation {
            body["PresentationDetails"] = json!({ "Service": service });
        }
        let (status, answer) = em.post(CREATE_ITEM_PATH, &body).await;
        assert_eq!(
            status, 200,
            "setup CreateCustomLineItem {name}: expected 200, got {status} with {answer:?}"
        );
    }

    // The previous period held no such group, so the sibling report has no element for it.
    let case = "a charge reaching back before the group billed";
    assert!(
        !listed_in(&em, case, &group, &previous).await,
        "case {case}: the previous billing period held no such group, so the period-scoped \
         report must have no element for it"
    );
    assert!(
        listed_in(&em, case, &group, &now).await,
        "case {case}: the current billing period is one the group bills in, so the \
         period-scoped report must have an element for it"
    );

    // (the breakdown, the rows due as (attributes as Key/Value pairs, the pro forma cost))
    let next = shift_period(&now, 1);
    let cases: Vec<(&str, Value, Vec<ExpectedRow>)> = vec![
        (
            "broken down by billing period",
            json!(["BILLING_PERIOD"]),
            vec![(
                vec![("BILLING_PERIOD".to_string(), reported_period(&now))],
                10.0,
            )],
        ),
        (
            "broken down by product name",
            json!(["PRODUCT_NAME"]),
            vec![(
                vec![(
                    "PRODUCT_NAME".to_string(),
                    "AWSBillingConductor".to_string(),
                )],
                10.0,
            )],
        ),
        (
            "broken down by billing period and product name",
            json!(["BILLING_PERIOD", "PRODUCT_NAME"]),
            vec![(
                vec![
                    ("BILLING_PERIOD".to_string(), reported_period(&now)),
                    (
                        "PRODUCT_NAME".to_string(),
                        "AWSBillingConductor".to_string(),
                    ),
                ],
                10.0,
            )],
        ),
        ("broken down by nothing", json!([]), vec![(Vec::new(), 10.0)]),
    ];

    for (breakdown, group_by, due) in cases {
        let case = format!("a charge reaching back before the group billed, {breakdown}");
        let (status, body) = em
            .post(
                GET_REPORT_PATH,
                &json!({
                    "Arn": group,
                    "BillingPeriodRange": {
                        "InclusiveStartBillingPeriod": previous,
                        "ExclusiveEndBillingPeriod": next,
                    },
                    "GroupBy": group_by,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200, got {status} with {body:?}"
        );
        let rows = body["BillingGroupCostReportResults"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            rows.len(),
            due.len(),
            "case {case}: expected {} row(s), got {rows:?}",
            due.len()
        );
        for (reported, (attributes, amount)) in rows.iter().zip(&due) {
            let pairs: Vec<(String, String)> = reported["Attributes"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|attribute| {
                    (
                        attribute["Key"].as_str().unwrap_or_default().to_string(),
                        attribute["Value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                &pairs, attributes,
                "case {case}: expected those attributes in the requested order, got {reported:?}"
            );
            let actual = proforma(&case, reported);
            assert!(
                (actual - amount).abs() < 1e-6,
                "case {case}: expected the pro forma cost {amount}, got {actual} in \
                 {reported:?}"
            );
        }
    }
}
