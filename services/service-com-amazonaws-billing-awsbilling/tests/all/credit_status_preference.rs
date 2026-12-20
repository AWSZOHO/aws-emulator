// SPDX-License-Identifier: CC0-1.0

//! The credit-status billing preference, end to end over the awsJson1_0 wire.
//!
//! The RULE under test: a preference key that names an attribute the model
//! records ON the resource the key names SETS that attribute on the resource's
//! own record, so the preference takes effect rather than only being stored.
//! The one such pair this service models is the documented
//! `credit/{creditId}/status` key of `CREDIT_PREFERENCE_OPTIONS` and
//! `CreditData$creditStatus`, "whether the credit participates in billing runs"
//! (`smithy_query(query="doc", shape="CreditData", member="creditStatus")`) —
//! so setting that key moves the named credit's status, which is the status
//! `GetCredits` reports and the fact the credit-application pass decides
//! participation by.
//!
//! The pair is ONE fact, so the rule holds in BOTH directions: an operation
//! that moves the credit's status on its own record leaves the stored
//! `credit/{creditId}/status` key reporting that same status, so the two reads
//! of the fact — `GetCredits` and `GetBillingPreferences` — never answer a
//! caller the opposite of each other. `SplitCredit`, which "cancels the original
//! credit", is such an operation.
//!
//! The rows span what the rule generalises over: both values a
//! `PreferenceValue` has, the status the credit already recorded (none, either
//! value), the spelling of the id the key names the credit with, which credit of
//! the store the key names, which option of the credit the key carries, whether
//! the bill the credit could pay was recorded before or after the preference was
//! set, and — for the write that comes the other way — the status stored before
//! the split, the spelling of the id on each side of it, and how many portions
//! the split divides the balance into.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state as billing_state;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, standalone_emulator_with_engine, ACCOUNT_ID};
use crate::business_support_account_charges::{month_from_now, units};
use crate::credit_application::{
    applications, before, bill, candidate, record_bill, Application, EC2,
};
use crate::credits::seed;

/// The one `BillingFeature` whose keys name a single credit.
const FEATURE: &str = "CREDIT_PREFERENCE_OPTIONS";

/// The credit every key below names, and a second credit no key names.
const NAMED_CREDIT: &str = "7";
const OTHER_CREDIT: &str = "8";

/// The slot a `credit/{creditId}/{option}` key naming [`NAMED_CREDIT`] with the
/// `status` option is stored under, whichever spelling of the id the request
/// used.
const STATUS_SLOT: &str = "credit/7/status";

/// One row of the status table: the case, the status the store already records
/// for the named credit, the key the request names it with, and the value the
/// request sets.
///
/// The values are the whole of `PreferenceValue`, which is also the whole of
/// `CreditStatus`: `ENABLED` and `DISABLED`
/// (`smithy_query(query="shape", shape="PreferenceValue,CreditStatus")`).
type StatusCase = (
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
);

/// `UpdateBillingPreferences` for `FEATURE` and one or more key/value pairs.
async fn update(router: &MultiServiceRouter, pairs: &[(&str, &str)]) -> (u16, Value) {
    let keys: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "key": key, "value": value }))
        .collect();
    call(
        router,
        "UpdateBillingPreferences",
        &json!({ "feature": FEATURE, "billingPreferencesPerKey": keys }),
    )
    .await
}

/// The `(key, value)` pairs `GetBillingPreferences` reports for `FEATURE`.
async fn preferences(router: &MultiServiceRouter, case: &str) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        "GetBillingPreferences",
        &json!({ "features": [FEATURE] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetBillingPreferences to answer 200, got {status} with {body}"
    );
    body["billingPreferences"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the preferences must be a list, got {body}"))
        .iter()
        .map(|entry| {
            (
                entry["key"].as_str().unwrap_or_default().to_string(),
                entry["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The one `CreditData` `GetCredits` reports for `credit_id`.
async fn reported_credit(router: &MultiServiceRouter, case: &str, credit_id: &str) -> Value {
    crate::credit_application::reported_credit(router, case, credit_id).await
}

/// A credit of this emulator's account with `balance_minor` left, valid long
/// before and after every billing month below, restricted to no product.
fn a_credit(credit_id: &str, balance_minor: i64) -> billing_state::Credit {
    candidate(
        credit_id,
        balance_minor,
        before(SystemTime::now(), 400),
        None,
        &[],
    )
}

/// Setting the `status` key writes the named credit's own `creditStatus`, which
/// is what `GetCredits` reports — and the key stays a stored preference the
/// feature reports.
#[tokio::test]
async fn the_status_key_sets_the_named_credits_credit_status() {
    let rows: Vec<StatusCase> = vec![
        (
            "take a credit recording no status out of the billing runs",
            None,
            "credit/7/status",
            "DISABLED",
        ),
        (
            "leave a credit recording no status in the billing runs",
            None,
            "credit/7/status",
            "ENABLED",
        ),
        (
            "take a participating credit out of the billing runs",
            Some("ENABLED"),
            "credit/7/status",
            "DISABLED",
        ),
        (
            "put a credit that participates in none back in them",
            Some("DISABLED"),
            "credit/7/status",
            "ENABLED",
        ),
        (
            "a padded spelling of the credit's id, disabling",
            None,
            "credit/0000007/status",
            "DISABLED",
        ),
        (
            "a padded spelling of the credit's id, enabling",
            Some("DISABLED"),
            "credit/07/status",
            "ENABLED",
        ),
    ];
    for (case, recorded, key, value) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        let mut named = a_credit(NAMED_CREDIT, units(100));
        named.credit_status = recorded.map(str::to_string);
        seed(&engine, vec![named, a_credit(OTHER_CREDIT, units(100))]);

        let (status, body) = update(&router, &[(key, value)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateBillingPreferences to answer 200, got {status} with \
             {body}"
        );

        let named = reported_credit(&router, case, NAMED_CREDIT).await;
        assert_eq!(
            named["creditStatus"].as_str(),
            Some(value),
            "case {case:?}: expected GetCredits to report the status the preference set \
             ({value}), got {named}"
        );
        let other = reported_credit(&router, case, OTHER_CREDIT).await;
        assert!(
            other["creditStatus"].is_null(),
            "case {case:?}: expected the credit no key named to keep the status it recorded, got \
             {other}"
        );
        assert_eq!(
            preferences(&router, case).await,
            vec![(STATUS_SLOT.to_string(), value.to_string())],
            "case {case:?}: expected the feature to report the key that was set"
        );
    }
}

/// A `credit/{creditId}/{option}` key carrying any option OTHER than `status`
/// names no attribute the model records on the credit, so it is stored and the
/// credit's own record is left alone.
#[tokio::test]
async fn an_option_other_than_status_leaves_the_credits_status_alone() {
    // Any `PreferenceKey` matching the documented key form is a key of this
    // feature; these are options the credit's status is not.
    let rows: Vec<(&str, &str)> = vec![
        ("the credit's sharing option", "credit/7/sharing"),
        ("a console-visibility option", "credit/7/consoleVisibility"),
    ];
    for (case, key) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        seed(&engine, vec![a_credit(NAMED_CREDIT, units(100))]);

        let (status, body) = update(&router, &[(key, "DISABLED")]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateBillingPreferences to answer 200, got {status} with \
             {body}"
        );

        let named = reported_credit(&router, case, NAMED_CREDIT).await;
        assert!(
            named["creditStatus"].is_null(),
            "case {case:?}: expected the credit to keep the status it recorded, got {named}"
        );
        assert_eq!(
            preferences(&router, case).await,
            vec![(key.to_string(), "DISABLED".to_string())],
            "case {case:?}: expected the feature to report the key that was set"
        );
    }
}

/// The status the key set decides whether the credit is applied to a bill
/// recorded AFTERWARDS: a credit taken out of the billing runs pays none of its
/// charges, and one left in them pays what it covers.
#[tokio::test]
async fn the_status_the_key_set_decides_what_a_later_bill_takes() {
    let billing_month = month_from_now(-1);
    let charge_minor = units(50);
    // The case, the value the key set, and whether the credit then pays the
    // charge.
    let rows: Vec<(&str, &str, bool)> = vec![
        ("a credit taken out of the billing runs", "DISABLED", false),
        ("a credit left in the billing runs", "ENABLED", true),
    ];
    for (case, value, pays) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        seed(&engine, vec![a_credit(NAMED_CREDIT, charge_minor)]);

        let (status, body) = update(&router, &[(STATUS_SLOT, value)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateBillingPreferences to answer 200, got {status} with \
             {body}"
        );
        record_bill(
            &engine,
            case,
            bill(ACCOUNT_ID, &billing_month, &[(EC2, charge_minor)], false),
        );

        let expected: Vec<Application> = if pays {
            vec![(
                billing_month.clone(),
                NAMED_CREDIT.to_string(),
                EC2.to_string(),
                billing_state::amount(charge_minor),
                false,
            )]
        } else {
            Vec::new()
        };
        assert_eq!(
            applications(&router, case).await,
            expected,
            "case {case:?}: expected the bill recorded after the preference to take {} of the \
             credit",
            if pays { "the charge" } else { "nothing" }
        );
        let named = reported_credit(&router, case, NAMED_CREDIT).await;
        let left = if pays {
            billing_state::amount(0)
        } else {
            billing_state::amount(charge_minor)
        };
        assert_eq!(
            named["remainingAmount"]["currencyAmount"].as_str(),
            Some(left.as_str()),
            "case {case:?}: expected the unused balance to be {left}, got {named}"
        );
    }
}

/// Putting a credit back in the billing runs applies it to the bills this
/// emulator ALREADY records that it covers: the applications the credit owes
/// are made due by the call that re-enables it, not by some later, unrelated
/// write.
#[tokio::test]
async fn re_enabling_a_credit_applies_it_to_the_bills_already_recorded() {
    let case = "a credit disabled before its bill was recorded, then re-enabled";
    let billing_month = month_from_now(-1);
    let charge_minor = units(40);
    let (router, engine) = standalone_emulator_with_engine();
    seed(&engine, vec![a_credit(NAMED_CREDIT, charge_minor)]);

    let (status, body) = update(&router, &[(STATUS_SLOT, "DISABLED")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the disabling update to answer 200, got {status} with {body}"
    );
    record_bill(
        &engine,
        case,
        bill(ACCOUNT_ID, &billing_month, &[(EC2, charge_minor)], false),
    );
    assert_eq!(
        applications(&router, case).await,
        Vec::new(),
        "case {case:?}: expected a credit out of the billing runs to be applied to nothing"
    );

    let (status, body) = update(&router, &[(STATUS_SLOT, "ENABLED")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the enabling update to answer 200, got {status} with {body}"
    );
    assert_eq!(
        applications(&router, case).await,
        vec![(
            billing_month.clone(),
            NAMED_CREDIT.to_string(),
            EC2.to_string(),
            billing_state::amount(charge_minor),
            false,
        )],
        "case {case:?}: expected re-enabling the credit to apply it to the recorded bill"
    );
    let named = reported_credit(&router, case, NAMED_CREDIT).await;
    assert_eq!(
        named["creditStatus"].as_str(),
        Some("ENABLED"),
        "case {case:?}: expected the credit to report the status the preference set, got {named}"
    );
    assert_eq!(
        named["remainingAmount"]["currencyAmount"].as_str(),
        Some(billing_state::amount(0).as_str()),
        "case {case:?}: expected the application to consume the balance it drew on, got {named}"
    );
}

/// A sharing option of the named credit — a key of the same feature that names
/// no attribute of the credit, so no ledger write may move it.
const SHARING_SLOT: &str = "credit/7/sharing";

/// The `status` key of the credit no split below names.
const OTHER_STATUS_SLOT: &str = "credit/8/status";

/// `SplitCredit` of the credit `credit_id`, one portion per amount.
async fn split(
    router: &MultiServiceRouter,
    credit_id: &str,
    amounts: &[&str],
    dry_run: bool,
) -> (u16, Value) {
    let portions: Vec<Value> = amounts
        .iter()
        .map(|amount| json!({ "amount": amount }))
        .collect();
    call(
        router,
        "SplitCredit",
        &json!({ "creditId": credit_id, "portions": portions, "dryRun": dry_run }),
    )
    .await
}

/// Set one key, asserting the update was taken.
async fn set_key(router: &MultiServiceRouter, case: &str, key: &str, value: &str) {
    let (status, body) = update(router, &[(key, value)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update setting {key} to answer 200, got {status} with {body}"
    );
}

/// The `creditId`s a `SplitCredit` answer reports.
fn child_ids(body: &Value) -> Vec<String> {
    body["childCredits"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|child| child["creditId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// One row of the cancellation table: the case, the status the credit's stored
/// `status` key holds when the split runs, the key the request set it with, the
/// id the split names the credit with, and the portions it divides the balance
/// into.
type CancellationCase = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

/// `SplitCredit` "cancels the original credit", and the cancellation reaches
/// BOTH faces of that one fact: the credit's own `creditStatus` and the stored
/// `credit/{creditId}/status` preference of that credit, which
/// `GetBillingPreferences` reports. Every other stored key is left alone, and
/// the credits the split mints keep the status the original recorded.
#[tokio::test]
async fn a_split_cancels_the_original_on_both_faces_of_its_status() {
    // The available balance of the credit each row splits: "the portions must
    // add up to exactly the available balance", and "each portion must be at
    // least 100.00 in the currency of the credit" (the modeled
    // `SplitPortion$amount`), so every row's portions sum to 400.00.
    let balance_minor = units(400);
    let rows: Vec<CancellationCase> = vec![
        (
            "a participating credit, split into two equal portions",
            "ENABLED",
            STATUS_SLOT,
            NAMED_CREDIT,
            &["200.00", "200.00"],
        ),
        (
            "a credit already out of the billing runs",
            "DISABLED",
            STATUS_SLOT,
            NAMED_CREDIT,
            &["200.00", "200.00"],
        ),
        (
            "the status key set with a padded spelling of the credit's id",
            "ENABLED",
            "credit/0000007/status",
            NAMED_CREDIT,
            &["200.00", "200.00"],
        ),
        (
            "the split naming the credit with a padded id",
            "ENABLED",
            STATUS_SLOT,
            "00007",
            &["200.00", "200.00"],
        ),
        (
            "four portions",
            "ENABLED",
            STATUS_SLOT,
            NAMED_CREDIT,
            &["100.00", "100.00", "100.00", "100.00"],
        ),
        (
            "two unequal portions",
            "ENABLED",
            STATUS_SLOT,
            NAMED_CREDIT,
            &["100.00", "300.00"],
        ),
    ];
    for (case, stored_status, key, split_id, portions) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        seed(
            &engine,
            vec![
                a_credit(NAMED_CREDIT, balance_minor),
                a_credit(OTHER_CREDIT, balance_minor),
            ],
        );
        set_key(&router, case, key, stored_status).await;
        set_key(&router, case, SHARING_SLOT, "ENABLED").await;
        set_key(&router, case, OTHER_STATUS_SLOT, "ENABLED").await;

        let (status, body) = split(&router, split_id, portions, false).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected SplitCredit to answer 200, got {status} with {body}"
        );

        let named = reported_credit(&router, case, NAMED_CREDIT).await;
        assert_eq!(
            named["creditStatus"].as_str(),
            Some("DISABLED"),
            "case {case:?}: expected GetCredits to report the split credit as cancelled, got \
             {named}"
        );
        assert_eq!(
            preferences(&router, case).await,
            vec![
                (SHARING_SLOT.to_string(), "ENABLED".to_string()),
                (STATUS_SLOT.to_string(), "DISABLED".to_string()),
                (OTHER_STATUS_SLOT.to_string(), "ENABLED".to_string()),
            ],
            "case {case:?}: expected the cancelled credit's status key to report the status the \
             split wrote and every other key to be left alone"
        );

        let children = child_ids(&body);
        assert_eq!(
            children.len(),
            portions.len(),
            "case {case:?}: expected one new credit per portion, got {body}"
        );
        for child in children {
            let reported = reported_credit(&router, case, &child).await;
            assert_eq!(
                reported["creditStatus"].as_str(),
                Some(stored_status),
                "case {case:?}: expected the new credit {child} to participate in billing runs as \
                 the original did ({stored_status}), got {reported}"
            );
        }
    }
}

/// The carry only moves a key the store already holds: a credit nobody has set a
/// preference for gains no entry from the split that cancels it, and a `dryRun`,
/// which changes nothing, leaves both faces exactly as they stood.
#[tokio::test]
async fn a_split_adds_no_preference_key_and_a_dry_run_moves_neither_face() {
    // The case, whether the split is a dry run, and the status the named credit
    // then reports.
    let rows: Vec<(&str, bool, Option<&str>)> = vec![
        ("a split of a credit no preference names", false, Some("DISABLED")),
        ("a dry run of that same split", true, None),
    ];
    for (case, dry_run, expected_status) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        seed(
            &engine,
            vec![
                a_credit(NAMED_CREDIT, units(400)),
                a_credit(OTHER_CREDIT, units(400)),
            ],
        );
        // Only the OTHER credit's status key is stored, so the feature reports
        // one entry whatever the split does.
        set_key(&router, case, OTHER_STATUS_SLOT, "ENABLED").await;

        let (status, body) = split(&router, NAMED_CREDIT, &["200.00", "200.00"], dry_run).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected SplitCredit to answer 200, got {status} with {body}"
        );

        let named = reported_credit(&router, case, NAMED_CREDIT).await;
        assert_eq!(
            named["creditStatus"].as_str(),
            expected_status,
            "case {case:?}: expected GetCredits to report {expected_status:?} for the credit, got \
             {named}"
        );
        assert_eq!(
            preferences(&router, case).await,
            vec![(OTHER_STATUS_SLOT.to_string(), "ENABLED".to_string())],
            "case {case:?}: expected the feature to report only the key that was set"
        );
    }
}
