// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the INPUT RULES of the spend queries — the cross-member rules
//! `DescribeBudgetSpendForPrincipal` and `DescribeBudgetSpend` document, which no modelled
//! constraint can express, driven over the wire through the same `MultiServiceRouter` the
//! production router serves from.
//!
//! Each test states a RULE and asserts it over a table whose rows differ along what the rule
//! generalises over:
//!
//! 1. The ID of the principal a per-principal read asks about has to be of the form the
//!    `Type` beside it names — the Identity Center user ID for an Identity Center user, the
//!    IAM or STS ARN for an IAM principal — so a pair that disagrees is refused as an invalid
//!    input value, whichever of the two ways round it disagrees.
//! 2. A `GroupBy` has to be `DIMENSION` on the key the named budget attributes its spend by,
//!    so a grouping keyed by anything else is refused, naming the budget's own key.
//!
//! Both refusals leave the budget exactly as it was: a read that was refused reported
//! nothing and wrote nothing.
//!
//! The harness (`router`, `call`, `caller_account`, `is_error`, `same`) is the one
//! `tests/all/budget_lifecycle.rs` builds, and `message` the one
//! `tests/all/client_error_envelopes.rs` reads a refusal's sentence through, so every suite
//! in this target drives the service and reads its refusals the same way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The model-derived catalogs and the service's own published constants, so the tables below
/// cannot drift from the model or from the code under test.
use service_com_amazonaws_budgets_awsbudgetservicegateway::ops::types::{
    BUDGET_LIMIT_DIMENSION_TYPE_VALUES, SPEND_ATTRIBUTION_VALUES, SPEND_PRINCIPAL_TYPE_VALUES,
};
use service_com_amazonaws_budgets_awsbudgetservicegateway::state::{
    GROUP_DEFINITION_TYPE_DIMENSION, SPEND_PRINCIPAL_ID_TYPE_REFUSAL,
    SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL, SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
    USER_BASED_METRICS,
};

use super::budget_lifecycle::{call, caller_account, is_error, router, same};
use super::client_error_envelopes::message;

/// Create one budget of `account_id`, which every row of this suite must be allowed to
/// create. `attribution` is the `SpendAttributions` entry whose principals the limit applies
/// to separately, or `None` for a budget with one limit for the whole budget.
async fn create(
    router: &MultiServiceRouter,
    case: &str,
    account_id: &str,
    name: &str,
    attribution: Option<&str>,
) {
    let mut budget = json!({
        "BudgetName": name,
        "TimeUnit": "MONTHLY",
        "BudgetType": "COST",
        "BudgetLimit": {"Amount": "500", "Unit": "USD"},
        "Metrics": [USER_BASED_METRICS[0]],
    });
    if let Some(attribution) = attribution {
        budget["SpendAttributions"] = json!([attribution]);
    }
    let (status, body) = call(
        router,
        "CreateBudget",
        &json!({"AccountId": account_id, "Budget": budget}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBudget to answer 200, got {status} {body}"
    );
}

/// One row of the principal table: the `SpendPrincipal` a per-principal read asks about, and
/// whether the pair it names is one the service serves.
struct PrincipalRow {
    case: &'static str,
    principal_type: &'static str,
    id: &'static str,
    /// Whether the ID is of the form the type names.
    fits: bool,
}

/// The principal table. Every ID satisfies `SpendPrincipalInputId`'s `@pattern` as a whole —
/// each is a well-formed value of ONE of the two forms the member admits — so each row is
/// about the PAIRING and not about the syntax, which request validation already holds every
/// caller to. The rows differ along the type, along which form the ID takes, and along the
/// variants of that form: the account's root user, an IAM user, an IAM role, an STS assumed
/// role and a federated user for the ARN form (`SpendPrincipal$Id`: "the ARN of the IAM root
/// user, IAM user or role, or the STS assumed-role or federated-user ARN"), a partition other
/// than `aws`, and the Identity Center user ID with and without its identity store's
/// prefix.
fn principal_rows() -> Vec<PrincipalRow> {
    assert_eq!(
        SPEND_PRINCIPAL_TYPE_VALUES,
        &[
            SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER
        ],
        "the principal-type catalog this table spans changed: {SPEND_PRINCIPAL_TYPE_VALUES:?}"
    );
    vec![
        PrincipalRow {
            case: "an IAM role ARN as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "arn:aws:iam::111122223333:role/app-runtime",
            fits: true,
        },
        PrincipalRow {
            case: "an IAM user ARN as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "arn:aws:iam::111122223333:user/analyst",
            fits: true,
        },
        PrincipalRow {
            case: "the account's root user as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "arn:aws:iam::111122223333:root",
            fits: true,
        },
        PrincipalRow {
            case: "an STS assumed-role ARN as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "arn:aws:sts::111122223333:assumed-role/app-runtime/nightly-batch",
            fits: true,
        },
        PrincipalRow {
            case: "an STS federated-user ARN as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "arn:aws:sts::111122223333:federated-user/analyst",
            fits: true,
        },
        PrincipalRow {
            case: "an IAM role ARN of another partition as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "arn:aws-us-gov:iam::111122223333:role/app-runtime",
            fits: true,
        },
        PrincipalRow {
            case: "an Identity Center user ID as an Identity Center user",
            principal_type: SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
            id: "a1b2c3d4-5e6f-47a8-b9c0-d1e2f3a4b5c6",
            fits: true,
        },
        PrincipalRow {
            case: "a store-prefixed Identity Center user ID as an Identity Center user",
            principal_type: SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
            id: "0123456789-A1B2C3D4-5E6F-47A8-B9C0-D1E2F3A4B5C6",
            fits: true,
        },
        PrincipalRow {
            case: "an Identity Center user ID offered as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "a1b2c3d4-5e6f-47a8-b9c0-d1e2f3a4b5c6",
            fits: false,
        },
        PrincipalRow {
            case: "a store-prefixed Identity Center user ID offered as an IAM principal",
            principal_type: SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
            id: "0123456789-a1b2c3d4-5e6f-47a8-b9c0-d1e2f3a4b5c6",
            fits: false,
        },
        PrincipalRow {
            case: "an IAM role ARN offered as an Identity Center user",
            principal_type: SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
            id: "arn:aws:iam::111122223333:role/app-runtime",
            fits: false,
        },
        PrincipalRow {
            case: "an account root ARN offered as an Identity Center user",
            principal_type: SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
            id: "arn:aws:iam::111122223333:root",
            fits: false,
        },
        PrincipalRow {
            case: "an STS federated-user ARN offered as an Identity Center user",
            principal_type: SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
            id: "arn:aws:sts::111122223333:federated-user/analyst",
            fits: false,
        },
    ]
}

/// RULE 1: `DescribeBudgetSpendForPrincipal` serves a principal whose ID is of the form its
/// `Type` names and refuses one whose ID is of the other form, with the client error the
/// operation models for an invalid input value.
#[tokio::test]
async fn a_principal_id_has_to_fit_the_type_beside_it() {
    let router = router();
    let account_id = caller_account();
    create(
        &router,
        "setup",
        &account_id,
        "principal-id-form",
        Some(SPEND_ATTRIBUTION_VALUES[0]),
    )
    .await;

    for row in principal_rows() {
        let case = row.case;
        let (status, body) = call(
            &router,
            "DescribeBudgetSpendForPrincipal",
            &json!({
                "AccountId": &account_id,
                "Principal": {"Type": row.principal_type, "Id": row.id},
            }),
        )
        .await;
        if row.fits {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a principal whose id fits its type to be served, got \
                 {status} {body}"
            );
            assert!(
                body["SpendByBudget"].is_array(),
                "case {case:?}: expected the served answer to carry its item list, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected a principal whose id does not fit its type to be refused \
             with 400, got {status} {body}"
        );
        assert!(
            is_error(&body, "InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {body}"
        );
        assert_eq!(
            message(&body),
            SPEND_PRINCIPAL_ID_TYPE_REFUSAL,
            "case {case:?}: expected the mis-paired-principal sentence, got {body}"
        );
    }
}

/// One row of the grouping table: the budget's own `SpendAttributions` entry, the `GroupBy`
/// the request names, and the sentence the answer is refused with — `None` for a grouping the
/// service serves.
struct GroupingRow {
    case: &'static str,
    attribution: Option<&'static str>,
    /// The `GroupBy` member as the request carries it, or `None` for a request that names
    /// none at all.
    group_by: Option<Value>,
    refusal: Option<String>,
}

/// The grouping table. The rows differ along whether the budget attributes its spend to a
/// kind of principal at all and to which one, along whether the request names a `GroupBy` and
/// how many entries it carries (none, the empty list, one, the two `GroupDefinitions`
/// admits), and along how a named grouping departs from the budget's own key: the other kind
/// of principal, a dimension that is no kind of principal at all, and one good entry beside
/// one bad.
fn grouping_rows() -> Vec<GroupingRow> {
    assert_eq!(
        BUDGET_LIMIT_DIMENSION_TYPE_VALUES,
        &[GROUP_DEFINITION_TYPE_DIMENSION],
        "the group-type catalog changed: {BUDGET_LIMIT_DIMENSION_TYPE_VALUES:?}"
    );
    let group = |key: &str| json!({"Type": GROUP_DEFINITION_TYPE_DIMENSION, "Key": key});
    // The one sentence a refused grouping takes, with the budget's own key interpolated.
    let refusal = |key: &str| {
        Some(format!(
            "GroupBy must be DIMENSION on the budget's SpendAttributions key, {key}."
        ))
    };
    let [iam_principal, identity_center_user] = ["IAM_PRINCIPAL", "IDENTITY_CENTER_USER"];
    assert_eq!(
        SPEND_ATTRIBUTION_VALUES,
        &[iam_principal, identity_center_user],
        "the spend-attribution catalog this table spans changed: {SPEND_ATTRIBUTION_VALUES:?}"
    );
    vec![
        GroupingRow {
            case: "no GroupBy at all over a budget that attributes spend per principal",
            attribution: Some(iam_principal),
            group_by: None,
            refusal: None,
        },
        GroupingRow {
            case: "a GroupBy carrying no entry",
            attribution: Some(iam_principal),
            group_by: Some(json!([])),
            refusal: None,
        },
        GroupingRow {
            case: "the budget's own IAM principal key",
            attribution: Some(iam_principal),
            group_by: Some(json!([group(iam_principal)])),
            refusal: None,
        },
        GroupingRow {
            case: "the budget's own Identity Center user key",
            attribution: Some(identity_center_user),
            group_by: Some(json!([group(identity_center_user)])),
            refusal: None,
        },
        GroupingRow {
            case: "the other kind of principal over an IAM-attributed budget",
            attribution: Some(iam_principal),
            group_by: Some(json!([group(identity_center_user)])),
            refusal: refusal(iam_principal),
        },
        GroupingRow {
            case: "the other kind of principal over an Identity-Center-attributed budget",
            attribution: Some(identity_center_user),
            group_by: Some(json!([group(iam_principal)])),
            refusal: refusal(identity_center_user),
        },
        GroupingRow {
            case: "a dimension that is no kind of principal",
            attribution: Some(iam_principal),
            group_by: Some(json!([group("SERVICE")])),
            refusal: refusal(iam_principal),
        },
        GroupingRow {
            case: "the budget's own key beside a second entry that is not",
            attribution: Some(iam_principal),
            group_by: Some(json!([group(iam_principal), group(identity_center_user)])),
            refusal: refusal(iam_principal),
        },
        GroupingRow {
            case: "a principal key over a budget that attributes spend to no principal",
            attribution: None,
            group_by: Some(json!([group(iam_principal)])),
            refusal: Some(
                "GroupBy must be DIMENSION on the budget's SpendAttributions key.".to_string(),
            ),
        },
    ]
}

/// RULE 2: `DescribeBudgetSpend` groups spend only by the dimension the named budget
/// attributes its spend by, and refuses any other grouping — naming the budget's own key,
/// read from this service's state rather than from the request.
#[tokio::test]
async fn a_group_by_has_to_be_the_budgets_own_spend_attribution() {
    let router = router();
    let account_id = caller_account();

    for (index, row) in grouping_rows().into_iter().enumerate() {
        let case = row.case;
        let budget_name = format!("grouping-{index}");
        create(&router, case, &account_id, &budget_name, row.attribution).await;

        let mut request = json!({"AccountId": &account_id, "BudgetName": &budget_name});
        if let Some(group_by) = &row.group_by {
            request["GroupBy"] = group_by.clone();
        }
        let (status, body) = call(&router, "DescribeBudgetSpend", &request).await;
        let Some(refusal) = row.refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the budget's own grouping to be served, got {status} \
                 {body}"
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {case:?}: expected a grouping the budget does not attribute spend by to be \
             refused with 400, got {status} {body}"
        );
        assert!(
            is_error(&body, "InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {body}"
        );
        assert_eq!(
            message(&body),
            refusal,
            "case {case:?}: expected the refusal to name the budget's own key, got {body}"
        );
    }
}

/// RULE 2's type half: `GroupDefinition$Type` is "the type of the group. The only valid value
/// is `DIMENSION`", and the model states it as an enum of that one value — so a group of any
/// other type is refused at request validation, before the grouping rule is ever asked.
#[tokio::test]
async fn a_group_of_another_type_is_refused_at_request_validation() {
    let router = router();
    let account_id = caller_account();
    let budget_name = "grouping-type";
    create(
        &router,
        "group type",
        &account_id,
        budget_name,
        Some(SPEND_ATTRIBUTION_VALUES[0]),
    )
    .await;

    for group_type in ["TAG", "dimension", ""] {
        let (status, body) = call(
            &router,
            "DescribeBudgetSpend",
            &json!({
                "AccountId": &account_id,
                "BudgetName": budget_name,
                "GroupBy": [{"Type": group_type, "Key": SPEND_ATTRIBUTION_VALUES[0]}],
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "type {group_type:?}: expected a group type outside the modelled catalog to be \
             refused with 400, got {status} {body}"
        );
        assert!(
            is_error(&body, "ValidationException"),
            "type {group_type:?}: expected the enum member to be refused at request \
             validation, got {body}"
        );
    }
}

/// RULE for both: a refused spend query reported nothing and wrote nothing — the budget reads
/// back exactly as it did before, and the query it refused serves the same answer once the
/// request is corrected.
#[tokio::test]
async fn a_refused_spend_query_leaves_the_budget_alone() {
    let router = router();
    let account_id = caller_account();
    let budget_name = "refusal-purity";
    let attribution = SPEND_ATTRIBUTION_VALUES[0];
    create(
        &router,
        "refusal purity",
        &account_id,
        budget_name,
        Some(attribution),
    )
    .await;
    let own_read = json!({"AccountId": &account_id, "BudgetName": budget_name});

    let before = call(&router, "DescribeBudget", &own_read).await;
    let other = SPEND_ATTRIBUTION_VALUES
        .iter()
        .find(|key| **key != attribution)
        .expect("the model lists two kinds of principal a budget can attribute spend to");
    let (refused_status, refused) = call(
        &router,
        "DescribeBudgetSpend",
        &json!({
            "AccountId": &account_id,
            "BudgetName": budget_name,
            "GroupBy": [{"Type": GROUP_DEFINITION_TYPE_DIMENSION, "Key": other}],
        }),
    )
    .await;
    assert_eq!(
        refused_status, 400,
        "expected the mis-keyed grouping to be refused, got {refused_status} {refused}"
    );
    let (principal_status, principal) = call(
        &router,
        "DescribeBudgetSpendForPrincipal",
        &json!({
            "AccountId": &account_id,
            "Principal": {
                "Type": SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER,
                "Id": "arn:aws:iam::111122223333:role/app-runtime",
            },
        }),
    )
    .await;
    assert_eq!(
        principal_status, 400,
        "expected the mis-paired principal to be refused, got {principal_status} {principal}"
    );

    let after = call(&router, "DescribeBudget", &own_read).await;
    assert!(
        same(&before.1, &after.1),
        "expected the refused reads to leave the budget alone, got {} after {}",
        after.1,
        before.1
    );

    // The same two queries, corrected: the service serves what it refused to guess at.
    let (status, body) = call(
        &router,
        "DescribeBudgetSpend",
        &json!({
            "AccountId": &account_id,
            "BudgetName": budget_name,
            "GroupBy": [{"Type": GROUP_DEFINITION_TYPE_DIMENSION, "Key": attribution}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the budget's own grouping to be served, got {status} {body}"
    );
    let (status, body) = call(
        &router,
        "DescribeBudgetSpendForPrincipal",
        &json!({
            "AccountId": &account_id,
            "Principal": {
                "Type": SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL,
                "Id": "arn:aws:iam::111122223333:role/app-runtime",
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the ARN-named IAM principal to be served, got {status} {body}"
    );
}
