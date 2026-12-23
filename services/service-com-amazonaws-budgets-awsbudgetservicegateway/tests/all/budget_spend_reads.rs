// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the SPEND reads of a budget: `DescribeBudgetSpend` and
//! `DescribeBudgetSpendForPrincipal`, driven over the wire through the same
//! `MultiServiceRouter` the production router serves from.
//!
//! Each test states a RULE and asserts it over a table whose rows differ along what the
//! rule generalises over:
//!
//! 1. A spend read reports the budget's own limit and dimension, the grouping the answer
//!    uses — the `GroupBy` the request named, or the budget's own
//!    `BudgetLimitDimensions` — and the rows of spend under that grouping: one row for the
//!    budget's total spend where the answer is grouped by nothing, and one row per PRINCIPAL
//!    that has spend where it is grouped. Nothing spends behind a budget in this emulator,
//!    so a grouped read reports no rows at all and the one total row reports the attributed
//!    zero in the unit the budget's limit names, `LIMIT_REACHED` exactly where that zero has
//!    reached the limit. Each of those three members is reported as the LIST it is — empty
//!    for a budget with no dimension, an answer grouped by nothing and a grouping with no
//!    rows — beside the instant the spend it reports was last updated.
//! 2. The per-principal read reports an item for a USER-BASED budget of the account — one
//!    whose metric is `PublicOnDemandCost` or `EstimatedContractedCost` — only once the
//!    principal HAS spend in it, which is exactly the budgets whose own grouped read reports
//!    a row keyed by that principal. Nothing spends behind a budget in this emulator, so no
//!    principal has spend in one and the listing is empty, and a listing with no item serves
//!    no page and mints no token.
//! 3. Both are reporting operations: a second call reports the same thing, and the budget
//!    they read is left exactly as it was.
//!
//! The harness (`router`, `call`, `caller_account`, `is_error`, `same`) is the one
//! `tests/all/budget_lifecycle.rs` builds, so every suite in this target drives the service
//! the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::time::SystemTime;

/// The model-derived catalogs and the service's own published constants, so the tables below
/// cannot drift from the model or from the code under test.
use service_com_amazonaws_budgets_awsbudgetservicegateway::ops::types::{
    BUDGET_LIMIT_DIMENSION_TYPE_VALUES, LIMIT_STATUS_VALUES, METRIC_VALUES,
    SPEND_ATTRIBUTION_VALUES, SPEND_PRINCIPAL_TYPE_VALUES,
};
use service_com_amazonaws_budgets_awsbudgetservicegateway::state::{
    ATTRIBUTED_SPEND_AMOUNT, LIMIT_STATUS_LIMIT_REACHED, LIMIT_STATUS_WITHIN_LIMIT,
    USER_BASED_METRICS,
};

use super::budget_lifecycle::{account, call, caller_account, is_error, router, same};

/// The `Metric` a user-based budget below is aggregated by, and a metric that is NOT one
/// (both from the model's own catalog, by way of the service's published list of the two
/// that make a budget user-based).
fn user_based_metric() -> &'static str {
    USER_BASED_METRICS[0]
}

/// A `Metric` the model lists that does NOT make a budget user-based — the rows that must be
/// left out of the per-principal listing and reported without a `SpendSummary`.
fn other_metric() -> &'static str {
    METRIC_VALUES
        .iter()
        .find(|metric| !USER_BASED_METRICS.contains(metric))
        .expect("the model lists a metric that is not one of the two user-based ones")
}

/// The one `BudgetLimitDimensionType` the model lists ("the only valid value is
/// `DIMENSION`").
fn dimension_type() -> &'static str {
    BUDGET_LIMIT_DIMENSION_TYPE_VALUES[0]
}

/// A `CreateBudget` body for a budget named `name`.
///
/// `metric` is the `Metrics` entry the budget is aggregated by, or `None` for a budget that
/// selects no metric at all; `attribution` is the `SpendAttributions` entry whose principals
/// the limit applies to separately, and a budget that names one also carries the
/// `BudgetLimitDimensions` keyed by it — "the dimension key must be the same value as the
/// budget's `SpendAttributions`" (`Budget$BudgetLimitDimensions`).
fn budget_body(
    account_id: &str,
    name: &str,
    time_unit: &str,
    amount: &str,
    metric: Option<&str>,
    attribution: Option<&str>,
) -> Value {
    let mut budget = json!({
        "BudgetName": name,
        "TimeUnit": time_unit,
        "BudgetType": "COST",
        "BudgetLimit": {"Amount": amount, "Unit": "USD"},
    });
    if let Some(metric) = metric {
        budget["Metrics"] = json!([metric]);
    }
    if let Some(attribution) = attribution {
        budget["SpendAttributions"] = json!([attribution]);
        budget["BudgetLimitDimensions"] =
            json!([{"Type": dimension_type(), "Key": attribution}]);
    }
    json!({"AccountId": account_id, "Budget": budget})
}

/// Create one budget, which every row of this suite must be allowed to create.
async fn create(router: &MultiServiceRouter, case: &str, body: &Value) {
    let (status, answered) = call(router, "CreateBudget", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBudget to answer 200, got {status} {answered}"
    );
}

/// One `DescribeBudgetSpend` call.
async fn describe_spend(
    router: &MultiServiceRouter,
    account_id: &str,
    budget_name: &str,
    group_by: Option<Value>,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({"AccountId": account_id, "BudgetName": budget_name});
    if let Some(group_by) = group_by {
        request["GroupBy"] = group_by;
    }
    if let Some(max) = max_results {
        request["MaxResults"] = json!(max);
    }
    if let Some(token) = next_token {
        request["NextToken"] = json!(token);
    }
    call(router, "DescribeBudgetSpend", &request).await
}

/// One `DescribeBudgetSpendForPrincipal` call.
async fn describe_spend_for_principal(
    router: &MultiServiceRouter,
    account_id: &str,
    principal: &Value,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({"AccountId": account_id, "Principal": principal.clone()});
    if let Some(max) = max_results {
        request["MaxResults"] = json!(max);
    }
    if let Some(token) = next_token {
        request["NextToken"] = json!(token);
    }
    call(router, "DescribeBudgetSpendForPrincipal", &request).await
}

/// Whether `period` is a `TimePeriod` that covers `at`: a start at or before it and an end
/// after it, which is what "the current period of the budget" means.
fn covers(period: &Value, at: SystemTime) -> bool {
    let secs = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs_f64())
        .unwrap_or_default();
    let bound = |member: &str| period.get(member).and_then(Value::as_f64);
    matches!((bound("Start"), bound("End")), (Some(start), Some(end)) if start <= secs && secs < end)
}

/// One row of the spend-read table.
struct SpendRow {
    case: &'static str,
    time_unit: &'static str,
    amount: &'static str,
    /// The `Spend$Amount` every read reports that limit as: the value `amount` names, in
    /// decimal form (`tests/all/budget_history_period_amounts.rs`).
    reported_amount: &'static str,
    metric: Option<&'static str>,
    attribution: Option<&'static str>,
    /// The `GroupBy` the request names, or `None` for a request that names none.
    group_by: Option<Value>,
    /// The `LimitStatus` the one total-spend row must carry, or `None` where the answer is
    /// grouped and so reports no row at all.
    limit_status: Option<&'static str>,
}

/// The spend-read table. The rows differ along whether the budget limits each principal
/// separately (and so along the grouping the answer takes from the budget), whether the
/// request names its own `GroupBy`, the metric the budget is aggregated by, the budget's
/// granularity, and whether the attributed zero has reached the budget's limit.
fn spend_rows() -> Vec<SpendRow> {
    vec![
        SpendRow {
            case: "a user-based budget with one limit for the whole budget",
            time_unit: "MONTHLY",
            amount: "500",
            reported_amount: "500.0",
            metric: Some(user_based_metric()),
            attribution: None,
            group_by: None,
            limit_status: Some(LIMIT_STATUS_WITHIN_LIMIT),
        },
        SpendRow {
            case: "the same budget at a limit the attributed zero has reached",
            time_unit: "MONTHLY",
            amount: "0",
            reported_amount: "0.0",
            metric: Some(user_based_metric()),
            attribution: None,
            group_by: None,
            limit_status: Some(LIMIT_STATUS_LIMIT_REACHED),
        },
        SpendRow {
            case: "a budget aggregated by a metric that is not user-based",
            time_unit: "DAILY",
            amount: "12.50",
            reported_amount: "12.5",
            metric: Some(other_metric()),
            attribution: None,
            group_by: None,
            limit_status: Some(LIMIT_STATUS_WITHIN_LIMIT),
        },
        SpendRow {
            case: "a budget that selects no metric at all",
            time_unit: "WEEKLY",
            amount: "250",
            reported_amount: "250.0",
            metric: None,
            attribution: None,
            group_by: None,
            limit_status: Some(LIMIT_STATUS_WITHIN_LIMIT),
        },
        SpendRow {
            case: "a budget with a limit for each IAM principal",
            time_unit: "QUARTERLY",
            amount: "100",
            reported_amount: "100.0",
            metric: Some(user_based_metric()),
            attribution: Some("IAM_PRINCIPAL"),
            group_by: None,
            limit_status: None,
        },
        SpendRow {
            case: "a budget with a limit for each Identity Center user, grouped by that key",
            time_unit: "ANNUALLY",
            amount: "100",
            reported_amount: "100.0",
            metric: Some(user_based_metric()),
            attribution: Some("IDENTITY_CENTER_USER"),
            group_by: Some(json!([{"Type": "DIMENSION", "Key": "IDENTITY_CENTER_USER"}])),
            limit_status: None,
        },
        SpendRow {
            case: "a budget with a limit for each IAM principal, grouped by that key",
            time_unit: "MONTHLY",
            amount: "500",
            reported_amount: "500.0",
            metric: Some(user_based_metric()),
            attribution: Some("IAM_PRINCIPAL"),
            group_by: Some(json!([{"Type": "DIMENSION", "Key": "IAM_PRINCIPAL"}])),
            limit_status: None,
        },
    ]
}

/// RULE 1: a spend read reports the budget's own limit and dimension, the grouping the
/// answer uses, and the rows of spend under that grouping — the budget's total spend where
/// nothing groups it, and one row per principal with spend where something does — each
/// collection as the list it is, beside the instant those figures were last updated.
#[tokio::test]
async fn a_spend_read_reports_the_rows_of_the_grouping_it_uses() {
    let router = router();
    let account_id = caller_account();

    for (index, row) in spend_rows().into_iter().enumerate() {
        let case = row.case;
        let budget_name = format!("spend-{index}");
        create(
            &router,
            case,
            &budget_body(
                &account_id,
                &budget_name,
                row.time_unit,
                row.amount,
                row.metric,
                row.attribution,
            ),
        )
        .await;

        let at = SystemTime::now();
        let (status, body) =
            describe_spend(&router, &account_id, &budget_name, row.group_by.clone(), None, None)
                .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBudgetSpend to answer 200, got {status} {body}"
        );

        // The limit the budget was written with, reported as the budget's own read reports
        // it: the value it names, in the decimal form every answer states an amount in.
        assert!(
            same(&body["BudgetLimit"], &json!({"Amount": row.reported_amount, "Unit": "USD"})),
            "case {case:?}: expected the budget's own limit {}, got {}",
            row.reported_amount,
            body["BudgetLimit"]
        );

        // The dimension the budget carries and the grouping the answer uses, each as the
        // list it is: the `GroupBy` the request named, else the budget's own dimension, and
        // the EMPTY list where the budget has no dimension or the answer is grouped by
        // nothing.
        let dimensions = row
            .attribution
            .map(|key| json!([{"Type": dimension_type(), "Key": key}]))
            .unwrap_or_else(|| json!([]));
        assert!(
            same(&body["BudgetLimitDimensions"], &dimensions),
            "case {case:?}: expected the budget's dimensions {dimensions}, got {}",
            body["BudgetLimitDimensions"]
        );
        let grouping = row
            .group_by
            .clone()
            .unwrap_or_else(|| dimensions.clone());
        assert!(
            same(&body["GroupDefinitions"], &grouping),
            "case {case:?}: expected the grouping {grouping}, got {}",
            body["GroupDefinitions"]
        );

        // The rows themselves — the empty list where no principal has spend under the
        // grouping, since the rows are the operation's paginated items member.
        let expected_rows = match row.limit_status {
            Some(limit_status) => json!([{
                "Keys": [],
                "Spend": {"Amount": ATTRIBUTED_SPEND_AMOUNT, "Unit": "USD"},
                "LimitStatus": limit_status,
            }]),
            None => json!([]),
        };
        assert!(
            same(&body["SpendByGroup"], &expected_rows),
            "case {case:?}: expected the rows {expected_rows}, got {}",
            body["SpendByGroup"]
        );

        // The period in progress, and the instant the spend it reports was last updated,
        // which is the one the budget's own read stamps on the same figures.
        assert!(
            covers(&body["TimePeriod"], at),
            "case {case:?}: expected the period in progress to cover the call, got {}",
            body["TimePeriod"]
        );
        let budget_stamped = call(
            &router,
            "DescribeBudget",
            &json!({"AccountId": &account_id, "BudgetName": &budget_name}),
        )
        .await
        .1["Budget"]["LastUpdatedTime"]
            .clone();
        assert!(
            same(&body["LastUpdatedTime"], &budget_stamped),
            "case {case:?}: expected the spend to be dated {budget_stamped}, got {}",
            body["LastUpdatedTime"]
        );
        assert!(
            body.get("NextToken").is_none(),
            "case {case:?}: expected a single page to carry no token, got {}",
            body["NextToken"]
        );
    }
}

/// RULE 3 for the per-budget read: it reports, and writes nothing — a second call answers
/// the same thing and the budget reads back exactly as it did before.
#[tokio::test]
async fn reading_the_spend_twice_reports_the_same_thing_and_changes_no_budget() {
    let router = router();
    let account_id = caller_account();
    let budget_name = "spend-read-purity";
    create(
        &router,
        "read purity",
        &budget_body(
            &account_id,
            budget_name,
            "MONTHLY",
            "750",
            Some(user_based_metric()),
            Some("IAM_PRINCIPAL"),
        ),
    )
    .await;

    let before = call(
        &router,
        "DescribeBudget",
        &json!({"AccountId": &account_id, "BudgetName": budget_name}),
    )
    .await;
    let (first_status, first) =
        describe_spend(&router, &account_id, budget_name, None, None, None).await;
    let (second_status, second) =
        describe_spend(&router, &account_id, budget_name, None, None, None).await;
    assert_eq!(
        (first_status, second_status),
        (200, 200),
        "expected both spend reads to answer 200, got {first_status} {first} and \
         {second_status} {second}"
    );
    assert!(
        same(&first, &second),
        "expected a repeated spend read to report the same answer, got {second} after {first}"
    );
    let after = call(
        &router,
        "DescribeBudget",
        &json!({"AccountId": &account_id, "BudgetName": budget_name}),
    )
    .await;
    assert!(
        same(&before.1, &after.1),
        "expected the spend reads to leave the budget alone, got {} after {}",
        after.1,
        before.1
    );
}

/// RULE 1's refusals: the budget a spend read names has to be one this account holds, the
/// account has to be the caller's own, and a pagination token this service never minted
/// decodes nowhere.
#[tokio::test]
async fn a_spend_read_refuses_what_it_cannot_report_on() {
    let router = router();
    let account_id = caller_account();
    let budget_name = "spend-refusals";
    create(
        &router,
        "refusals",
        &budget_body(
            &account_id,
            budget_name,
            "MONTHLY",
            "500",
            Some(user_based_metric()),
            None,
        ),
    )
    .await;

    let (status, body) = describe_spend(&router, &account_id, "no-such-budget", None, None, None).await;
    assert_eq!(
        status, 400,
        "expected a budget this account does not hold to be refused, got {status} {body}"
    );
    assert!(
        is_error(&body, "NotFoundException"),
        "expected NotFoundException for a missing budget, got {body}"
    );

    let foreign = account(210_987_654_321);
    let (status, body) = describe_spend(&router, &foreign, budget_name, None, None, None).await;
    assert_eq!(
        status, 400,
        "expected another account's budget to be refused, got {status} {body}"
    );
    assert!(
        is_error(&body, "AccessDeniedException"),
        "expected AccessDeniedException for a foreign account, got {body}"
    );

    for token in ["ZZZZ", "0123456789abcdef"] {
        let (status, body) =
            describe_spend(&router, &account_id, budget_name, None, None, Some(token)).await;
        assert_eq!(
            status, 400,
            "token {token:?}: expected a token this service never minted to be refused with \
             400, got {status} {body}"
        );
        assert!(
            is_error(&body, "InvalidNextTokenException"),
            "token {token:?}: expected InvalidNextTokenException, got {body}"
        );
    }
}

/// The principals a per-principal read asks about: one of each `SpendPrincipalType` the
/// model lists, each id satisfying `SpendPrincipalInputId`'s pattern (an IAM ARN, and the
/// UUID form an Identity Center user is named by).
fn principals() -> Vec<(&'static str, Value)> {
    assert_eq!(
        SPEND_PRINCIPAL_TYPE_VALUES,
        &["IAM_PRINCIPAL", "IDENTITY_CENTER_USER"],
        "the principal-type catalog this table spans changed: {SPEND_PRINCIPAL_TYPE_VALUES:?}"
    );
    vec![
        (
            "an IAM role",
            json!({
                "Type": "IAM_PRINCIPAL",
                "Id": "arn:aws:iam::111122223333:role/app-runtime"
            }),
        ),
        (
            "an Identity Center user",
            json!({
                "Type": "IDENTITY_CENTER_USER",
                "Id": "a1b2c3d4-5e6f-47a8-b9c0-d1e2f3a4b5c6"
            }),
        ),
    ]
}

/// One budget of the per-principal table: the rows differ along whether the budget limits
/// each principal separately and by which kind of principal, the metric it is aggregated by,
/// its granularity, and the limit the spend of a row would be measured against (including a
/// zero limit, which any spend has reached).
struct PerPrincipalBudget {
    name: &'static str,
    time_unit: &'static str,
    amount: &'static str,
    metric: Option<&'static str>,
    attribution: Option<&'static str>,
}

/// The budgets every per-principal read below is served over. Both `SpendAttributions`
/// entries the model lists are covered, since the key a budget limits each principal by is
/// what a row of this listing would be keyed on.
fn per_principal_budgets() -> Vec<PerPrincipalBudget> {
    assert_eq!(
        SPEND_ATTRIBUTION_VALUES,
        &["IAM_PRINCIPAL", "IDENTITY_CENTER_USER"],
        "the attribution catalog this table spans changed: {SPEND_ATTRIBUTION_VALUES:?}"
    );
    vec![
        PerPrincipalBudget {
            name: "a-per-iam-principal",
            time_unit: "QUARTERLY",
            amount: "0",
            metric: Some(user_based_metric()),
            attribution: Some("IAM_PRINCIPAL"),
        },
        PerPrincipalBudget {
            name: "b-per-identity-center-user",
            time_unit: "ANNUALLY",
            amount: "15",
            metric: Some(user_based_metric()),
            attribution: Some("IDENTITY_CENTER_USER"),
        },
        PerPrincipalBudget {
            name: "c-shared",
            time_unit: "MONTHLY",
            amount: "500",
            metric: Some(user_based_metric()),
            attribution: None,
        },
        PerPrincipalBudget {
            name: "d-other-metric",
            time_unit: "DAILY",
            amount: "900",
            metric: Some(other_metric()),
            attribution: None,
        },
        PerPrincipalBudget {
            name: "e-no-metric",
            time_unit: "WEEKLY",
            amount: "250",
            metric: None,
            attribution: None,
        },
    ]
}

/// Create every budget of [`per_principal_budgets`] in `account_id`.
async fn seed_per_principal_budgets(router: &MultiServiceRouter, account_id: &str) {
    for budget in per_principal_budgets() {
        create(
            router,
            budget.name,
            &budget_body(
                account_id,
                budget.name,
                budget.time_unit,
                budget.amount,
                budget.metric,
                budget.attribution,
            ),
        )
        .await;
    }
}

/// Whether any row of `rows` is keyed by `principal_id` — whether that principal is one of
/// the values the grouping reports spend for.
fn keyed_by(rows: &[Value], principal_id: &str) -> bool {
    rows.iter().any(|row| {
        row["Keys"]
            .as_array()
            .is_some_and(|keys| keys.iter().any(|key| key.as_str() == Some(principal_id)))
    })
}

/// RULE 2: the per-principal read reports an item for a user-based budget only once the
/// principal HAS spend in it — exactly the budgets whose own spend read reports a row keyed
/// by that principal — so a budget nothing of the principal's counts toward yields no item at
/// all, not a zero-spend one.
#[tokio::test]
async fn the_per_principal_read_reports_only_budgets_the_principal_has_spend_in() {
    let router = router();
    let account_id = caller_account();
    seed_per_principal_budgets(&router, &account_id).await;

    for (case, principal) in principals() {
        let principal_id = principal["Id"].as_str().unwrap_or_default();

        // The budgets this principal has spend in, read off each budget's own spend read:
        // the rows of a budget's grouping are one per principal that has spend in it, so the
        // budgets with a row keyed by this principal are exactly the items this listing owes.
        let mut owed: Vec<&str> = Vec::new();
        for budget in per_principal_budgets() {
            let (status, body) =
                describe_spend(&router, &account_id, budget.name, None, None, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DescribeBudgetSpend for {:?} to answer 200, got \
                 {status} {body}",
                budget.name
            );
            let rows = body["SpendByGroup"].as_array().cloned().unwrap_or_default();
            if keyed_by(&rows, principal_id) {
                owed.push(budget.name);
            }
        }

        let (status, body) =
            describe_spend_for_principal(&router, &account_id, &principal, None, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBudgetSpendForPrincipal to answer 200, got \
             {status} {body}"
        );
        let items = body["SpendByBudget"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            items
                .iter()
                .map(|item| item["BudgetName"].as_str().unwrap_or_default())
                .collect::<Vec<&str>>(),
            owed,
            "case {case:?}: expected items for exactly the budgets this principal has spend \
             in ({owed:?}), got {body}"
        );
        // Every item that IS reported is a row of this principal's own spend, keyed by it.
        for item in &items {
            assert!(
                keyed_by(std::slice::from_ref(item), principal_id),
                "case {case:?}: expected every item to be keyed by the principal it reports \
                 spend for, got {item}"
            );
        }
        assert!(
            body.get("NextToken").is_none(),
            "case {case:?}: expected a listing of {} item(s) to carry no token, got {}",
            items.len(),
            body["NextToken"]
        );
    }
}

/// RULE 2's pagination: the listing is paged over the items the principal HAS, so a page of
/// it never carries a budget the principal has no spend in and no token is minted for one —
/// whatever page size the request names.
#[tokio::test]
async fn the_per_principal_read_pages_only_the_items_the_principal_has() {
    let router = router();
    let account_id = caller_account();
    seed_per_principal_budgets(&router, &account_id).await;
    let (_, principal) = principals().remove(0);

    // No page size, the smallest page, and the largest the operation can report
    // (`MaxResultsDescribeBudgets` is `@range(min: 1, max: 1000)`).
    for max_results in [None, Some(1), Some(2), Some(1000)] {
        let (status, body) =
            describe_spend_for_principal(&router, &account_id, &principal, max_results, None).await;
        assert_eq!(
            status, 200,
            "page size {max_results:?}: expected the paginated read to answer 200, got \
             {status} {body}"
        );
        let items = body["SpendByBudget"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let names: Vec<&str> = items
            .iter()
            .map(|item| item["BudgetName"].as_str().unwrap_or_default())
            .collect();
        assert!(
            names.is_empty(),
            "page size {max_results:?}: nothing spends behind a budget here, so expected no \
             page of items at all, got {names:?}"
        );
        assert!(
            body.get("NextToken").is_none(),
            "page size {max_results:?}: expected no token where no item remains, got {}",
            body["NextToken"]
        );
    }
}

/// RULE 2's refusals, and RULE 3 for the per-principal read: another account is refused, a
/// token this service never minted decodes nowhere, and an account holding no user-based
/// budget is answered with the empty list the `@required` member must carry.
#[tokio::test]
async fn the_per_principal_read_refuses_what_it_cannot_report_on() {
    let router = router();
    let account_id = caller_account();
    let (_, principal) = principals().remove(0);

    let (status, body) = describe_spend_for_principal(
        &router,
        &account(210_987_654_321),
        &principal,
        None,
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "expected another account to be refused, got {status} {body}"
    );
    assert!(
        is_error(&body, "AccessDeniedException"),
        "expected AccessDeniedException for a foreign account, got {body}"
    );

    for token in ["ZZZZ", "0123456789abcdef"] {
        let (status, body) =
            describe_spend_for_principal(&router, &account_id, &principal, None, Some(token)).await;
        assert_eq!(
            status, 400,
            "token {token:?}: expected a token this service never minted to be refused with \
             400, got {status} {body}"
        );
        assert!(
            is_error(&body, "InvalidNextTokenException"),
            "token {token:?}: expected InvalidNextTokenException, got {body}"
        );
    }

    // An account with no user-based budget at all: the member is `@required`, so the answer
    // carries the empty list rather than leaving it out.
    create(
        &router,
        "no user-based budget",
        &budget_body(
            &account_id,
            "only-legacy",
            "MONTHLY",
            "100",
            Some(other_metric()),
            None,
        ),
    )
    .await;
    let (status, body) =
        describe_spend_for_principal(&router, &account_id, &principal, None, None).await;
    assert_eq!(
        status, 200,
        "expected an account with no user-based budget to be served, got {status} {body}"
    );
    assert!(
        same(&body["SpendByBudget"], &json!([])),
        "expected the required item list to be empty, got {body}"
    );
}

/// RULE: the value sets these reads report are the model's own, so the constants this
/// service publishes for them cannot drift from it.
#[test]
fn the_reported_value_sets_are_the_models_own() {
    for metric in USER_BASED_METRICS {
        assert!(
            METRIC_VALUES.contains(&metric),
            "the model's Metric catalog no longer lists {metric:?}: {METRIC_VALUES:?}"
        );
    }
    assert_eq!(
        LIMIT_STATUS_VALUES,
        &[LIMIT_STATUS_LIMIT_REACHED, LIMIT_STATUS_WITHIN_LIMIT],
        "the LimitStatus catalog changed: {LIMIT_STATUS_VALUES:?}"
    );
    assert_eq!(
        SPEND_ATTRIBUTION_VALUES, SPEND_PRINCIPAL_TYPE_VALUES,
        "a budget attributes spend to the kinds of principal the per-principal read asks \
         about, so the two catalogs must agree: {SPEND_ATTRIBUTION_VALUES:?} and \
         {SPEND_PRINCIPAL_TYPE_VALUES:?}"
    );
    assert_eq!(
        BUDGET_LIMIT_DIMENSION_TYPE_VALUES,
        &["DIMENSION"],
        "the BudgetLimitDimensionType catalog changed: {BUDGET_LIMIT_DIMENSION_TYPE_VALUES:?}"
    );
}
