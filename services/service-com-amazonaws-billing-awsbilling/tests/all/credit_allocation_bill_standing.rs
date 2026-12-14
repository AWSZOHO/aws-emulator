// SPDX-License-Identifier: CC0-1.0

//! Whether a credit application was made to an in-flight bill, end to end over
//! the awsJson1_0 wire.
//!
//! The RULE under test: a bill is IN FLIGHT — "not yet finalized" — while the
//! billing month it covers has not closed, or while the record of that bill
//! states it is not finalized yet; every report of this store answers from that
//! one standing as it answers, so `GetCreditAllocationHistory`'s
//! `isEstimatedBill` ("`true` when the entry was applied to an in-flight bill
//! that has not yet been finalized") and the `isEstimated` of the Support charge
//! reads of the same bill cannot disagree, and an application made while the
//! bill was open draws on the credit's estimated balance alone until the bill is
//! final.
//!
//! The charges come from the entry point a charging service of this emulator
//! hands a charge to (`crate::state::record_usage_charge`), which is how a bill
//! a client's own calls produced comes to exist: the rows differ along where the
//! charged month sits against the clock (the month it is in, the month before
//! it, a year and a month before it, a month that has not begun) and along what
//! the record of the bill states about its standing.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use service_com_amazonaws_billing_awsbilling::state::{
    self as billing_state, caller_account_id, month_period, record_usage_charge, UsageCharge,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use smithy_server_runtime::MultiServiceRouter;

use crate::business_support_account_charges::{call, emulator, month_from_now, units};
use crate::credit_application::{after, before, candidate};
use crate::credits::seed;

/// The account every charge below is billed to and every credit below is owned
/// by — the account this emulator presents.
const ACCOUNT_ID: &str = "000000000000";

/// The id the ledger holds the one seeded credit under.
const CREDIT_ID: &str = "1";

/// The service the charges below are billed under. Any Amazon Web Services
/// service name serves: the rule is about the standing of the bill the charge
/// lands on, not about which service charged it.
const SERVICE: &str = "Amazon Route 53";

/// The currency the charge and the credit are both quoted in, so the credit can
/// pay the charge (`crate::credit_application`'s builders quote USD).
const CURRENCY_CODE: &str = "USD";

/// How far either side of the clock the credit's validity period reaches, in
/// days: wide enough to cover every billing month a row charges, the earliest
/// being a year and a month back and the latest the month after this one.
const VALIDITY_DAYS: u64 = 500;

/// One row: where the charged billing month sits against the clock, what the
/// record of the bill states about its standing, and what the rule owes.
struct Row {
    case: &'static str,
    /// The charged month, as whole calendar months from the one the clock is in.
    month_offset: i32,
    /// Whether the record of the bill is afterwards made to state that the bill
    /// is not finalized yet — what a billing run that has not closed a bill
    /// records, and what no charge of itself states.
    recorded_open: bool,
    /// Whether that bill is IN FLIGHT, which is what the allocation entry and
    /// the Support charge read of the same bill must both report.
    in_flight: bool,
    /// Whether the application the pass recorded drew on the ESTIMATED balance
    /// alone, which it does while the bill it went to is in flight as the pass
    /// runs: the credit's unused balance is then left whole.
    applied_in_flight: bool,
}

/// The rows, spanning the placement of the charged month against the clock and
/// the standing the record of the bill states.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a charge on the month the clock is in",
            month_offset: 0,
            recorded_open: false,
            in_flight: true,
            applied_in_flight: true,
        },
        Row {
            case: "a charge on the billing month before this one",
            month_offset: -1,
            recorded_open: false,
            in_flight: false,
            applied_in_flight: false,
        },
        Row {
            case: "a charge a year and a month back",
            month_offset: -13,
            recorded_open: false,
            in_flight: false,
            applied_in_flight: false,
        },
        Row {
            case: "a charge dated in a month that has not begun",
            month_offset: 1,
            recorded_open: false,
            in_flight: true,
            applied_in_flight: true,
        },
        Row {
            case: "a closed month's bill the record still holds open",
            month_offset: -1,
            recorded_open: true,
            in_flight: true,
            applied_in_flight: false,
        },
    ]
}

/// The first instant of a billing month, as the clock holds one.
fn month_start(billing_month: &str) -> SystemTime {
    let (start, _) = month_period(billing_month).expect("a calendar month has a period");
    UNIX_EPOCH + Duration::from_secs(u64::try_from(start.secs()).expect("an instant after the epoch"))
}

/// The first instant of a billing month, as the epoch seconds a request carries
/// for a modeled `Timestamp`.
fn month_start_secs(billing_month: &str) -> i64 {
    billing_state::date_time_secs(
        &month_period(billing_month)
            .expect("a calendar month has a period")
            .0,
    ) as i64
}

/// Put one charge of `amount_minor` on the account's bill for `billing_month`,
/// through the entry point a charging service's handler calls. The charge is
/// placed at that month's own first instant, so what it turns on is the MONTH it
/// falls in and no assertion depends on how long the test takes to run.
fn charge(engine: &Arc<engine::InMemoryEngine>, case: &str, billing_month: &str, amount_minor: i64) {
    assert!(
        record_usage_charge(
            &**engine,
            UsageCharge {
                account_id: caller_account_id(),
                charged_at: month_start(billing_month),
                contributing_service: SERVICE,
                currency_code: CURRENCY_CODE,
                amount_minor,
            },
        ),
        "case {case:?}: the charge must be recorded on the account's bill"
    );
}

/// Record on the stored bill that it is not finalized yet — what a billing run
/// that has not closed the bill records, which no charge of itself states.
fn record_bill_still_open(engine: &Arc<engine::InMemoryEngine>, case: &str, billing_month: &str) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    let key = billing_state::SupportEligibleSpend::key_of(billing_month, ACCOUNT_ID);
    let bill = state
        .support_eligible_spend
        .get_mut(&key)
        .unwrap_or_else(|| panic!("case {case:?}: the charge must have opened the month's bill"));
    bill.is_estimated_bill = true;
}

/// The allocation entries `GetCreditAllocationHistory` reports for a window wide
/// enough to hold every month these rows charge, as
/// (service, amount, `isEstimatedBill`) triples.
async fn applications(
    router: &MultiServiceRouter,
    case: &str,
) -> Vec<(String, String, bool)> {
    let (status, body) = call(
        router,
        "GetCreditAllocationHistory",
        &json!({
            "accountId": ACCOUNT_ID,
            "startDate": month_start_secs(&month_from_now(-13)),
            "endDate": month_start_secs(&month_from_now(2)),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetCreditAllocationHistory to answer 200, got {status} with \
         {body}"
    );
    body["creditAllocationHistoryList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the history must be a list, got {body}"))
        .iter()
        .map(|entry| {
            (
                entry["appliedServiceName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                entry["creditAmount"]["currencyAmount"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                entry["isEstimatedBill"].as_bool().unwrap_or_default(),
            )
        })
        .collect()
}

/// What the ledger reports of the credit: its unused balance and its estimated
/// balance (absent while the two are the same).
async fn reported_balances(router: &MultiServiceRouter, case: &str) -> (String, Option<String>) {
    let (status, body) = call(router, "GetCredits", &crate::credits::request(ACCOUNT_ID, 30)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetCredits to answer 200, got {status} with {body}"
    );
    let reported = body["credits"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: credits must be a list, got {body}"))
        .iter()
        .find(|credit| credit["creditId"].as_str() == Some(CREDIT_ID))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {CREDIT_ID} must be reported, got {body}"));
    (
        reported["remainingAmount"]["currencyAmount"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        reported["estimatedAmount"]["currencyAmount"]
            .as_str()
            .map(str::to_string),
    )
}

/// What the Support charge read of the same bill answers for `isEstimated`,
/// which the shape documents the current month's charges as and a past month's
/// as finalized. `None` for a month that read does not answer for.
async fn sibling_is_estimated(
    router: &MultiServiceRouter,
    case: &str,
    billing_month: &str,
) -> Option<bool> {
    let (status, body) = call(
        router,
        "ListBusinessSupportAccountCharges",
        &json!({ "billingMonth": billing_month }),
    )
    .await;
    if status != 200 {
        return None;
    }
    Some(body["isEstimated"].as_bool().unwrap_or_else(|| {
        panic!("case {case:?}: the Support charge read must report isEstimated, got {body}")
    }))
}

/// A credit applied to a charge reports the standing of the bill it went to, and
/// that standing is the one every report of the same bill answers.
#[tokio::test]
async fn an_allocation_reports_whether_its_bill_is_still_in_flight() {
    let charge_minor = units(30);
    let balance_minor = units(100);
    for row in rows() {
        let case = row.case;
        let (router, engine) = emulator();
        let now = SystemTime::now();
        seed(
            &engine,
            vec![candidate(
                CREDIT_ID,
                balance_minor,
                before(now, VALIDITY_DAYS),
                Some(after(now, VALIDITY_DAYS)),
                &[],
            )],
        );
        let billing_month = month_from_now(row.month_offset);
        charge(&engine, case, &billing_month, charge_minor);
        if row.recorded_open {
            record_bill_still_open(&engine, case, &billing_month);
        }

        let reported = applications(&router, case).await;
        assert_eq!(
            reported,
            vec![(
                SERVICE.to_string(),
                billing_state::amount(charge_minor),
                row.in_flight,
            )],
            "case {case:?}: expected the charge covered by the credit with isEstimatedBill = {}, \
             got {reported:?}",
            row.in_flight
        );

        let (remaining, estimated) = reported_balances(&router, case).await;
        let expected_remaining = billing_state::amount(if row.applied_in_flight {
            balance_minor
        } else {
            balance_minor - charge_minor
        });
        let expected_estimated = row
            .applied_in_flight
            .then(|| billing_state::amount(balance_minor - charge_minor));
        assert_eq!(
            (remaining.clone(), estimated.clone()),
            (expected_remaining.clone(), expected_estimated.clone()),
            "case {case:?}: expected an unused balance of {expected_remaining} and an estimated \
             balance of {expected_estimated:?}, got {remaining} and {estimated:?}"
        );

        if let Some(is_estimated) = sibling_is_estimated(&router, case, &billing_month).await {
            assert_eq!(
                is_estimated, row.in_flight,
                "case {case:?}: expected the Support charge read of the same bill to report \
                 isEstimated = {}, got {is_estimated}",
                row.in_flight
            );
        }
    }
}

/// The standing an entry reports is the bill's as the READ answers, not one
/// frozen when the application was recorded: a bill of a closed month that is
/// finalized reports a finalized entry, and the same entry reports an in-flight
/// bill once the record of that bill states it is not finalized yet.
#[tokio::test]
async fn an_entry_follows_the_standing_of_the_bill_it_was_applied_to() {
    let case = "the record of a closed month's bill reopened";
    let charge_minor = units(40);
    let (router, engine) = emulator();
    let now = SystemTime::now();
    seed(
        &engine,
        vec![candidate(
            CREDIT_ID,
            units(100),
            before(now, VALIDITY_DAYS),
            Some(after(now, VALIDITY_DAYS)),
            &[],
        )],
    );
    let billing_month = month_from_now(-1);
    charge(&engine, case, &billing_month, charge_minor);

    let finalized = applications(&router, case).await;
    assert_eq!(
        finalized,
        vec![(
            SERVICE.to_string(),
            billing_state::amount(charge_minor),
            false,
        )],
        "case {case:?}: expected a closed month's finalized bill to report a finalized entry, got \
         {finalized:?}"
    );

    record_bill_still_open(&engine, case, &billing_month);
    let in_flight = applications(&router, case).await;
    assert_eq!(
        in_flight,
        vec![(
            SERVICE.to_string(),
            billing_state::amount(charge_minor),
            true,
        )],
        "case {case:?}: expected the entry to report the bill's new standing, got {in_flight:?}"
    );

    let reread = applications(&router, case).await;
    assert_eq!(
        reread, in_flight,
        "case {case:?}: expected reading the history to change nothing, got {reread:?}"
    );
}
