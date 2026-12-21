// SPDX-License-Identifier: CC0-1.0

//! Which INSTANT the credit-application pass runs at when a charge lands on a
//! bill that already exists, end to end over the awsJson1_0 wire.
//!
//! The RULE under test: the credit-application pass is placed against the CLOCK
//! — whether each bill it walks is still in flight or already finalized is that
//! bill's standing at the instant the pass RUNS — so every write and read of
//! this store that triggers it hands it the current instant. An instant a
//! RECORD carries is not that instant: the instant a charge was incurred places
//! the billing month the charge falls in and nothing else. A month's second and
//! later charges therefore leave the account's credits exactly where one charge
//! of the same total leaves them, however far in the past the charges are
//! dated, and reading the ledger again changes nothing.
//!
//! The charges come from the entry point a charging service of this emulator
//! hands a charge to (`crate::state::record_usage_charge`), which is the only
//! way a bill grows: the rows differ along how many charges land on the month
//! (one, two, three), whether they are for one service or several, where the
//! charged month sits against the clock (the month it is in, the month before
//! it, a year and a month before it, a month that has not begun), where inside
//! that month each charge is dated, and whether the charges run past the
//! credit's balance.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use service_com_amazonaws_billing_awsbilling::state::{
    self as billing_state, caller_account_id, month_period, record_usage_charge, UsageCharge,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::ACCOUNT_ID;
use crate::business_support_account_charges::{call, emulator, month_from_now, units};
use crate::credit_application::{after, before, candidate, EC2, S3};
use crate::credits::seed;

/// The id the ledger holds the one seeded credit under.
const CREDIT_ID: &str = "1";

/// The currency the charges and the credit are quoted in, so the credit can pay
/// the charges (`crate::credit_application`'s builders quote USD).
const CURRENCY_CODE: &str = "USD";

/// How far either side of the clock the credit's validity period reaches, in
/// days: wide enough to cover every billing month a row charges, the earliest
/// being a year and a month back and the latest the month after this one.
const VALIDITY_DAYS: u64 = 500;

/// Seconds in a day, for dating a charge inside the month it falls in.
const DAY: u64 = 24 * 60 * 60;

/// The balance the one seeded credit carries, in minor units.
const BALANCE_MINOR: i64 = 10_000;

/// One charge: the service it is billed under, the amount in minor units, and
/// how many whole days after the first instant of the billing month it is dated
/// — kept small so every charge stays inside the month it is meant to fall in.
type Charge = (&'static str, i64, u64);

/// One row: where the charged month sits against the clock, the charges that
/// land on it in order, and whether that month's bill is still in flight as the
/// reads below run.
struct Row {
    case: &'static str,
    /// The charged month, as whole calendar months from the one the clock is in.
    month_offset: i32,
    charges: Vec<Charge>,
    /// Whether the bill of that month is IN FLIGHT — "not yet finalized" — at
    /// the clock, which is what every report of it answers.
    in_flight: bool,
}

/// The rows, spanning how many charges land on one month, how many services
/// they are for, where the month sits against the clock, and a credit the
/// charges run past.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one charge on a closed month",
            month_offset: -1,
            charges: vec![(S3, units(30), 0)],
            in_flight: false,
        },
        Row {
            case: "a second charge grows a closed month's bill",
            month_offset: -1,
            charges: vec![(S3, units(30), 0), (S3, units(20), 2)],
            in_flight: false,
        },
        Row {
            case: "three charges grow a closed month's bill",
            month_offset: -1,
            charges: vec![(S3, units(30), 0), (S3, units(20), 1), (S3, units(10), 3)],
            in_flight: false,
        },
        Row {
            case: "a second charge for another service on a closed month's bill",
            month_offset: -1,
            charges: vec![(S3, units(30), 0), (EC2, units(20), 2)],
            in_flight: false,
        },
        Row {
            case: "a second charge a year and a month back",
            month_offset: -13,
            charges: vec![(S3, units(30), 0), (S3, units(20), 5)],
            in_flight: false,
        },
        Row {
            case: "a second charge on the month the clock is in",
            month_offset: 0,
            charges: vec![(S3, units(30), 0), (S3, units(20), 1)],
            in_flight: true,
        },
        Row {
            case: "a second charge on a month that has not begun",
            month_offset: 1,
            charges: vec![(S3, units(30), 0), (S3, units(20), 2)],
            in_flight: true,
        },
        Row {
            case: "charges past the credit's balance on a closed month",
            month_offset: -1,
            charges: vec![(S3, units(70), 0), (S3, units(60), 2)],
            in_flight: false,
        },
        Row {
            case: "charges past the credit's balance on the month the clock is in",
            month_offset: 0,
            charges: vec![(S3, units(70), 0), (S3, units(60), 2)],
            in_flight: true,
        },
    ]
}

/// The first instant of a billing month, as the clock holds one.
fn month_start(billing_month: &str) -> SystemTime {
    let (start, _) = month_period(billing_month).expect("a calendar month has a period");
    UNIX_EPOCH
        + Duration::from_secs(u64::try_from(start.secs()).expect("an instant after the epoch"))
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

/// Hand one charge over through the entry point a charging service's handler
/// calls, dated inside `billing_month` so what it turns on is the MONTH it falls
/// in and no assertion depends on how long the test takes to run.
fn charge(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    billing_month: &str,
    (service, amount_minor, day): Charge,
) {
    assert!(
        record_usage_charge(
            &**engine,
            UsageCharge {
                account_id: caller_account_id(),
                charged_at: month_start(billing_month) + Duration::from_secs(day * DAY),
                contributing_service: service,
                currency_code: CURRENCY_CODE,
                amount_minor,
            },
        ),
        "case {case:?}: the charge of {amount_minor} for {service} must be recorded on the \
         account's bill"
    );
}

/// What the ledger reports of the credit: its unused balance and its estimated
/// balance (absent while the two are the same).
async fn reported_balances(router: &MultiServiceRouter, case: &str) -> (String, Option<String>) {
    let (status, body) = call(router, "GetCredits", &crate::credits::request(ACCOUNT_ID, 30)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetCredits to answer 200, got {status} with {body}"
    );
    let reported = crate::credits::reported(&body, case, CREDIT_ID);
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

/// The allocation entries `GetCreditAllocationHistory` reports over a window
/// wide enough to hold every month these rows charge, as
/// (service, amount, `isEstimatedBill`) triples.
async fn applications(router: &MultiServiceRouter, case: &str) -> Vec<(String, String, bool)> {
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

/// What the rule owes for one row: the applications the one credit makes to the
/// month's charges, and what it has left — the same answer a single charge of
/// the month's total would leave, because the pass is about the store as it
/// stands, not about when each charge was incurred.
///
/// The pass walks a bill's services in ascending name order and applies up to
/// the balance the credit has left, so a credit smaller than the bill covers
/// the earlier service's charge first.
fn expected(row: &Row) -> (Vec<(String, String, bool)>, String, Option<String>) {
    let mut lines: BTreeMap<&str, i64> = BTreeMap::new();
    for (service, amount_minor, _) in &row.charges {
        *lines.entry(service).or_default() += amount_minor;
    }
    let mut left_minor = BALANCE_MINOR;
    let mut entries = Vec::new();
    for (service, charged_minor) in lines {
        let applied_minor = charged_minor.min(left_minor);
        if applied_minor == 0 {
            continue;
        }
        left_minor -= applied_minor;
        entries.push((
            service.to_string(),
            billing_state::amount(applied_minor),
            row.in_flight,
        ));
    }
    // An application to a bill still in flight draws on the estimated balance
    // alone — the bill is not final, so the unused balance is not spent yet —
    // and `estimatedAmount` is reported only while it differs from the unused
    // balance.
    let (remaining_minor, estimated_minor) = if row.in_flight {
        (BALANCE_MINOR, left_minor)
    } else {
        (left_minor, left_minor)
    };
    (
        entries,
        billing_state::amount(remaining_minor),
        (estimated_minor != remaining_minor).then(|| billing_state::amount(estimated_minor)),
    )
}

/// A charge that grows a month's bill leaves the account's credits where the
/// same total charged at once leaves them, whichever month the charges fall in.
#[tokio::test]
async fn a_charge_that_grows_a_bill_applies_credits_as_of_the_clock() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = emulator();
        let now = SystemTime::now();
        seed(
            &engine,
            vec![candidate(
                CREDIT_ID,
                BALANCE_MINOR,
                before(now, VALIDITY_DAYS),
                Some(after(now, VALIDITY_DAYS)),
                &[],
            )],
        );
        let billing_month = month_from_now(row.month_offset);
        for one in &row.charges {
            charge(&engine, case, &billing_month, *one);
        }

        let (expected_entries, expected_remaining, expected_estimated) = expected(&row);

        // Sorted by service: which order the HISTORY reports its entries in is
        // another suite's rule, so this one pins the SET of applications.
        let mut reported = applications(&router, case).await;
        reported.sort();
        assert_eq!(
            reported, expected_entries,
            "case {case:?}: expected the applications {expected_entries:?}, got {reported:?}"
        );

        let (remaining, estimated) = reported_balances(&router, case).await;
        assert_eq!(
            (remaining.clone(), estimated.clone()),
            (expected_remaining.clone(), expected_estimated.clone()),
            "case {case:?}: expected an unused balance of {expected_remaining} and an estimated \
             balance of {expected_estimated:?}, got {remaining} and {estimated:?}"
        );

        // "The estimated remaining balance, including in-flight (open) bills
        // that have not yet been finalized": an estimate that counts further
        // spend can never be above the unused balance it is an estimate of.
        let remaining_minor = billing_state::amount_minor(&remaining)
            .unwrap_or_else(|| panic!("case {case:?}: {remaining} must be an amount"));
        // An absent `estimatedAmount` is an estimate equal to the unused
        // balance: nothing is in flight to estimate further spend from.
        let estimated_minor = estimated
            .as_deref()
            .map(|reported| {
                billing_state::amount_minor(reported)
                    .unwrap_or_else(|| panic!("case {case:?}: {reported} must be an amount"))
            })
            .unwrap_or(remaining_minor);
        assert!(
            estimated_minor <= remaining_minor,
            "case {case:?}: expected the estimated balance to be at most the unused balance, got \
             {estimated:?} against {remaining}"
        );

        // The pass is convergent and reading the ledger runs it, so a second
        // read reports what the first one did.
        let (reread_remaining, reread_estimated) = reported_balances(&router, case).await;
        assert_eq!(
            (reread_remaining.clone(), reread_estimated.clone()),
            (remaining.clone(), estimated.clone()),
            "case {case:?}: expected reading the ledger again to report {remaining} and \
             {estimated:?}, got {reread_remaining} and {reread_estimated:?}"
        );
        let mut reread_entries = applications(&router, case).await;
        reread_entries.sort();
        assert_eq!(
            reread_entries, reported,
            "case {case:?}: expected reading the history again to report {reported:?}, got \
             {reread_entries:?}"
        );
    }
}
