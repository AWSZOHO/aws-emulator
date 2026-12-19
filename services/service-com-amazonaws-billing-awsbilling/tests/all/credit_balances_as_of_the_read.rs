// SPDX-License-Identifier: CC0-1.0

//! What `GetCredits` reports of a credit's consumption once the billing month of
//! a bill that credit paid for has CLOSED, end to end over the awsJson1_0 wire.
//!
//! The RULE under test: a reporting read answers from the standing of the store
//! AT THE INSTANT IT ANSWERS, materialising what the clock has already made due
//! before it reads, so a credit's `remainingAmount` ("the unused balance"),
//! `estimatedAmount` ("including in-flight (open) bills that have not yet been
//! finalized") and `exhaustDate` ("the date the credit balance reached zero")
//! are what the applications of that credit owe at that instant rather than what
//! the last write to this store happened to leave. A bill is finalized once its
//! billing month has closed, whatever ran then, and the application a credit
//! made to that bill while it was in flight comes out of the credit's unused
//! balance when it is — so this read and `GetCreditAllocationHistory`, which
//! reports the same bill's standing as of the instant IT answers, cannot
//! disagree about whether one application is final. Each change is dated at the
//! instant it FELL DUE — the close of the bill's billing month — not at this
//! reading of the clock, and nothing else is written: reading again reports the
//! same credits.
//!
//! The rows span what the rule generalises over: how much of the balance the
//! finalized applications take (part of it, the whole of it, the smallest amount
//! a currency has), how many of the bill's services the credit paid for, and a
//! bill whose month has NOT closed, which owes nothing and must leave the
//! in-flight reading of the balance exactly as it was.
//!
//! The clock cannot be moved in a test, so each row is put in the state the
//! credit-application pass leaves behind when a month closes with no further
//! call to this service: the bill is recorded while the billing run still has it
//! open — which is what makes the application an in-flight one — and the record
//! is then closed in state, without running the pass, the way the month's own
//! closing makes a past month's bill final.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::Value;
use service_com_amazonaws_billing_awsbilling::state as billing_state;
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{standalone_emulator_with_engine, ACCOUNT_ID};
use crate::business_support_account_charges::{month_from_now, units};
use crate::credit_application::{
    after, applications, before, bill, candidate, record_bill, reported_credit, EC2, S3,
};
use crate::credits::seed;

/// The id the ledger holds the one seeded credit under.
const CREDIT_ID: &str = "1";

/// How far either side of the clock the credit's validity period reaches, in
/// days: wide enough to cover the billing month every row charges.
const VALIDITY_DAYS: u64 = 400;

/// One row: the balance the credit held when the applications were made, the
/// bill's charges, and whether that bill's billing month has closed.
struct Row {
    case: &'static str,
    balance_minor: i64,
    lines: Vec<(&'static str, i64)>,
    month_closed: bool,
}

/// The rows, spanning how much of the balance the applications take, how many
/// services of the bill they pay for, and whether the month has closed.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a closed month's bill that took part of the credit",
            balance_minor: units(100),
            lines: vec![(EC2, units(20))],
            month_closed: true,
        },
        Row {
            case: "a closed month's bill that took the whole credit",
            balance_minor: units(20),
            lines: vec![(EC2, units(20))],
            month_closed: true,
        },
        Row {
            case: "a closed month's bill charging two services",
            balance_minor: units(100),
            lines: vec![(EC2, units(20)), (S3, units(30))],
            month_closed: true,
        },
        Row {
            // The smallest amount a currency has, so the arithmetic is checked
            // at the scale the store holds money on rather than on whole units.
            case: "a closed month's bill of the smallest amount a currency has",
            balance_minor: 2,
            lines: vec![(EC2, 1)],
            month_closed: true,
        },
        Row {
            case: "a bill of the month the clock is in, still accruing spend",
            balance_minor: units(100),
            lines: vec![(EC2, units(20))],
            month_closed: false,
        },
    ]
}

/// What the applications of one balance take out of one bill: the charges are
/// paid in ascending service order, each up to what is left of the balance, and
/// the lines of one service are one charge.
fn applied_minor(lines: &[(&str, i64)], balance_minor: i64) -> i64 {
    let mut charges: BTreeMap<&str, i64> = BTreeMap::new();
    for (service, charge_minor) in lines {
        *charges.entry(service).or_default() += *charge_minor;
    }
    let mut left = balance_minor;
    let mut paid = 0;
    for (_, charge_minor) in charges {
        let payment = charge_minor.min(left);
        if payment <= 0 {
            continue;
        }
        left -= payment;
        paid += payment;
    }
    paid
}

/// Close the record of the account's bill for `billing_month` — what a billing
/// run that has finalized a month's bill leaves — WITHOUT running the
/// credit-application pass, so what the read under test finds is the state the
/// pass left before the month closed.
fn close_the_bill_record(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    billing_month: &str,
) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    let key = billing_state::SupportEligibleSpend::key_of(billing_month, ACCOUNT_ID);
    let recorded = state
        .support_eligible_spend
        .get_mut(&key)
        .unwrap_or_else(|| panic!("case {case:?}: the seeded bill must be in the store"));
    recorded.is_estimated_bill = false;
}

/// The first instant of the month AFTER `billing_month`, as the epoch seconds a
/// modeled `Timestamp` travels on: the instant that month's charges stopped
/// accruing, and so the instant a bill of it became final.
fn month_close_secs(billing_month: &str) -> f64 {
    let (_, end) = billing_state::month_period(billing_month).expect("a calendar month");
    billing_state::date_time_secs(&end)
}

/// The three members of one reported credit this rule is about.
fn consumption(reported: &Value) -> (Option<String>, Option<String>, Option<f64>) {
    (
        reported["remainingAmount"]["currencyAmount"]
            .as_str()
            .map(str::to_string),
        reported["estimatedAmount"]["currencyAmount"]
            .as_str()
            .map(str::to_string),
        reported["exhaustDate"].as_f64(),
    )
}

/// The amounts `GetCreditAllocationHistory` reports for this credit, with the
/// standing of the bill each went to.
async fn reported_applications(router: &MultiServiceRouter, case: &str) -> Vec<(String, bool)> {
    applications(router, case)
        .await
        .into_iter()
        .map(|(_, _, _, amount, in_flight)| (amount, in_flight))
        .collect()
}

/// `GetCredits` reports the balances the credit's applications owe at the
/// instant it answers: an application made while the bill was in flight has come
/// out of the unused balance once that bill's billing month has closed, with no
/// write to this store in between.
#[tokio::test]
async fn get_credits_reports_the_balances_the_applications_owe_as_the_read_answers() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = standalone_emulator_with_engine();
        let now = SystemTime::now();
        seed(
            &engine,
            vec![candidate(
                CREDIT_ID,
                row.balance_minor,
                before(now, VALIDITY_DAYS),
                Some(after(now, VALIDITY_DAYS)),
                &[],
            )],
        );
        let billing_month = month_from_now(if row.month_closed { -1 } else { 0 });
        // Recorded while the billing run still has the bill open, which is the
        // standing a month's bill is in while that month is accruing spend: the
        // pass this record runs therefore makes an IN-FLIGHT application, out of
        // the estimated balance alone.
        record_bill(
            &engine,
            case,
            bill(ACCOUNT_ID, &billing_month, &row.lines, true),
        );
        if row.month_closed {
            close_the_bill_record(&engine, case, &billing_month);
        }

        let taken_minor = applied_minor(&row.lines, row.balance_minor);
        let expected = if row.month_closed {
            (
                Some(billing_state::amount(row.balance_minor - taken_minor)),
                None,
                (row.balance_minor == taken_minor).then(|| month_close_secs(&billing_month)),
            )
        } else {
            (
                Some(billing_state::amount(row.balance_minor)),
                Some(billing_state::amount(row.balance_minor - taken_minor)),
                None,
            )
        };

        let reported = consumption(&reported_credit(&router, case, CREDIT_ID).await);
        assert_eq!(
            (reported.0.clone(), reported.1.clone()),
            (expected.0.clone(), expected.1.clone()),
            "case {case:?}: expected an unused balance of {:?} and an estimated balance of {:?}, \
             got {:?} and {:?}",
            expected.0,
            expected.1,
            reported.0,
            reported.1
        );
        match (expected.2, reported.2) {
            (None, got) => assert!(
                got.is_none(),
                "case {case:?}: expected no exhaustDate while the credit has a balance left, got \
                 {got:?}"
            ),
            (Some(due), got) => {
                let got = got.unwrap_or_else(|| {
                    panic!("case {case:?}: expected an exhaustDate of {due}, got none")
                });
                assert!(
                    (got - due).abs() < 1.0,
                    "case {case:?}: expected the credit to have reached zero when the bill became \
                     final, at {due}, got {got}"
                );
            }
        }

        // The two reads of this one store agree about whether the application is
        // final, and the amount applied is unchanged by its finalization.
        let history = reported_applications(&router, case).await;
        let mut expected_history: Vec<(String, bool)> = row
            .lines
            .iter()
            // Every row's balance pays each of its charges in full, so the
            // entry of a service is that service's charge.
            .map(|(_, charge_minor)| (billing_state::amount(*charge_minor), !row.month_closed))
            .collect();
        // One billing month's entries are reported in descending service order.
        expected_history.reverse();
        assert_eq!(
            history, expected_history,
            "case {case:?}: expected the history to report {expected_history:?}, got {history:?}"
        );

        // Reading again reports the same credit: the pass the read runs is
        // convergent, so nothing the first read materialised is applied twice.
        let reread = consumption(&reported_credit(&router, case, CREDIT_ID).await);
        assert_eq!(
            reread, reported,
            "case {case:?}: expected a second read to report the same credit, got {reread:?} after \
             {reported:?}"
        );
    }
}
