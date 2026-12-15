// SPDX-License-Identifier: CC0-1.0

//! The authorization gate in front of every read of the Enterprise Support
//! profile, end to end over the awsJson1_0 wire.
//!
//! RULE: Enterprise Support data belongs to the designated primary payer of the
//! Enterprise Support profile, so `GetEnterpriseSupportChargeSummary`,
//! `GetEnterpriseSupportContractDetails` and
//! `ListEnterpriseSupportLinkedAccountCharges` are served only to a caller that
//! is both the payer account of the consolidated billing family the profile
//! covers (`GetEnterpriseSupportChargeSummaryResponse$payerAccountId` is "the
//! payer account ID that is authorized to view Enterprise Support data for all
//! accounts in its Support profile") and subscribed to Enterprise Support, the
//! subscription that makes such a profile exist to be the designated payer of.
//! Every other caller is refused HTTP 403 `AccessDeniedException` with the
//! message `Caller is not a designated primary payer`, before any part of an
//! answer is assembled and without writing anything.
//!
//! The subscription is not the billing service's own fact: it is the Premium
//! Support plan the Amazon Web Services Support emulator holds for the account,
//! bought outside both APIs (that service models no operation that changes one),
//! so the rows below vary the plan in THAT store and the account that pays for
//! the family in this one — never a member of the request, which carries nothing
//! that names the caller.
//!
//! The rows span what the rule generalises over: which Support plan the account
//! holds (none, each plan class the Support service recognises, several
//! spellings of the Enterprise ones, and a name neither service knows), who pays
//! for the consolidated billing family, the operation, and — for the paginated
//! read — a request with and without a `nextToken` and with and without an
//! `accountId` filter.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    caller_account_id, support_plan_name_of, SupportEligibleSpend, SupportServiceSpend,
    NOT_A_DESIGNATED_PRIMARY_PAYER, SPEND_ITEM_TYPE_USAGE, SUPPORT_PLAN_ENTERPRISE,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use smithy_server_runtime::MultiServiceRouter;

// The awsJson1_0 harness — a router over ONE shared engine, the call, the error
// reader and the writer of the account's Support subscription — already exists
// for this crate's suites, so this module reuses it rather than building a
// second one.
use crate::billing_views::{
    call, error_code, set_support_plan, standalone_emulator_with_engine, ACCOUNT_ID,
};

/// A second 12-digit account: the member of the consolidated billing family
/// whose bill the profile covers, and the account some rows make the family's
/// payer instead of the caller.
const MEMBER_ACCOUNT_ID: &str = "111111111111";

/// A billing month far enough in the past that the clock cannot move it out of
/// the months these reads answer for.
const PAST_MONTH: &str = "2024-03";

/// The three reads of the Enterprise Support profile, as
/// `smithy_query(query="digest")` binds them to this service.
const ENTERPRISE_SUPPORT_READS: &[&str] = &[
    "GetEnterpriseSupportChargeSummary",
    "GetEnterpriseSupportContractDetails",
    "ListEnterpriseSupportLinkedAccountCharges",
];

/// One row of the subscription table: the case, the Premium Support plan the
/// Support store holds for the account (`None` for an account that holds none),
/// the account that pays for the consolidated billing family, and whether the
/// three reads must be SERVED to the caller.
struct Row {
    case: &'static str,
    plan: Option<&'static str>,
    payer: &'static str,
    served: bool,
}

/// Every account class the gate decides between.
///
/// The plan names are the classes the Support service's own
/// `normalize_support_plan` reduces, as this crate reads them through
/// `state::support_plan_name_of`: Basic and Developer, Business, the four
/// Enterprise-profile subscriptions (`enterprise`, `enterprisesupport`,
/// `enterpriseonramp`, `unifiedoperations`), and a name neither service
/// recognises, which reads as Basic Support. Several spellings of the
/// Enterprise ones are included because the Support service compares plans
/// after dropping separators and the vendor prefix.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no Premium Support subscription at all",
            plan: None,
            payer: ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "Basic Support",
            plan: Some("basic"),
            payer: ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "Developer Support",
            plan: Some("Developer"),
            payer: ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "Business Support, another profile",
            plan: Some("business"),
            payer: ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "Business Support+, another profile",
            plan: Some("Business Support+"),
            payer: ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "a plan name neither service recognises",
            plan: Some("gold-plated"),
            payer: ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "Enterprise Support",
            plan: Some("enterprise"),
            payer: ACCOUNT_ID,
            served: true,
        },
        Row {
            case: "Enterprise Support, spelled out",
            plan: Some("AWS Enterprise Support"),
            payer: ACCOUNT_ID,
            served: true,
        },
        Row {
            case: "Enterprise On-Ramp",
            plan: Some("Enterprise On-Ramp"),
            payer: ACCOUNT_ID,
            served: true,
        },
        Row {
            case: "Unified Operations",
            plan: Some("Amazon Web Services Unified Operations"),
            payer: ACCOUNT_ID,
            served: true,
        },
        Row {
            case: "Enterprise Support, but another account pays for the family",
            plan: Some("enterprise"),
            payer: MEMBER_ACCOUNT_ID,
            served: false,
        },
        Row {
            case: "no subscription and another account pays for the family",
            plan: None,
            payer: MEMBER_ACCOUNT_ID,
            served: false,
        },
    ]
}

/// One account-month of Support-eligible spend inside the Enterprise Support
/// profile, as this service's store holds one.
fn spend(account_id: &str) -> SupportEligibleSpend {
    SupportEligibleSpend {
        account_id: account_id.to_string(),
        billing_month: PAST_MONTH.to_string(),
        support_plan_name: SUPPORT_PLAN_ENTERPRISE.to_string(),
        currency_code: "USD".to_string(),
        by_service: vec![SupportServiceSpend {
            contributing_service: "Amazon Elastic Compute Cloud".to_string(),
            item_type: SPEND_ITEM_TYPE_USAGE.to_string(),
            description: None,
            charge_amount_minor: 2_000_000,
        }],
        discount: None,
        reserved_instance_spend_minor: 0,
        savings_plan_spend_minor: 0,
        is_estimated_bill: false,
    }
}

/// Put the caller and one member account in the consolidated billing family,
/// each with a bill inside the Enterprise Support profile, so every read below
/// has something to report when it is served at all.
///
/// The emulator runs no billing pipeline, so the spend store is empty on a fresh
/// emulator and the Support suites seed it this way.
fn seed(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    for account_id in [caller_account_id(), MEMBER_ACCOUNT_ID] {
        state
            .consolidated_billing_family
            .insert(account_id.to_string(), "Linked Account".to_string());
        assert!(
            state.record_support_eligible_spend(spend(account_id)),
            "setup: the seeded spend of {account_id:?} must fit in the store"
        );
    }
}

/// Record which account pays for the consolidated billing family — the payer
/// account the profile's data belongs to.
fn set_family_payer(engine: &Arc<engine::InMemoryEngine>, payer: &str) {
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    state.lock().billing_family_management_account_id = payer.to_string();
}

/// An emulator in the world one row describes.
fn emulator_for(row: &Row) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = standalone_emulator_with_engine();
    seed(&engine);
    set_support_plan(&engine, row.plan);
    set_family_payer(&engine, row.payer);
    (router, engine)
}

/// Ask one read for the past month, optionally narrowed and resumed.
async fn read(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    call(router, operation, request).await
}

/// Assert one answer is the modelled refusal: 403, the `AccessDeniedException`
/// shape, the one sentence, and no part of a body.
fn assert_refused(case: &str, operation: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 403,
        "case {case:?} on {operation}: expected HTTP 403, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        "AccessDeniedException",
        "case {case:?} on {operation}: expected an AccessDeniedException, got {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(NOT_A_DESIGNATED_PRIMARY_PAYER),
        "case {case:?} on {operation}: expected the refusal sentence, got {body}"
    );
    for member in ["linkedAccount", "supportCharge", "contractPayerAccountIds", "nextToken"] {
        assert!(
            body.get(member).is_none_or(Value::is_null),
            "case {case:?} on {operation}: a refusal carries no {member}, got {body}"
        );
    }
}

#[tokio::test]
async fn every_enterprise_support_read_serves_only_a_designated_primary_payer() {
    for row in rows() {
        let (router, _engine) = emulator_for(&row);
        for operation in ENTERPRISE_SUPPORT_READS {
            let (status, body) = read(&router, operation, &json!({ "billingMonth": PAST_MONTH })).await;
            if row.served {
                assert_eq!(
                    status, 200,
                    "case {:?} on {operation}: expected the profile's payer to be answered, \
                     got {status} {body}",
                    row.case
                );
                assert!(
                    body.get("message").is_none_or(Value::is_null),
                    "case {:?} on {operation}: an answer carries no refusal message, got {body}",
                    row.case
                );
            } else {
                assert_refused(row.case, operation, status, &body);
            }
        }
    }
}

/// The classification each row asserts over the wire, against the reader this
/// crate derives a bill's Support plan with: a subscription is inside the
/// Enterprise Support profile exactly when `state::support_plan_name_of` reads
/// it as [`SUPPORT_PLAN_ENTERPRISE`]. So the table above cannot drift from the
/// plan a bill of the profile records.
#[test]
fn every_rows_plan_is_classified_the_way_a_bill_records_it() {
    for row in rows() {
        let inside_the_profile = support_plan_name_of(row.plan) == SUPPORT_PLAN_ENTERPRISE;
        let pays_for_the_family = row.payer == ACCOUNT_ID;
        assert_eq!(
            row.served,
            inside_the_profile && pays_for_the_family,
            "case {:?}: expected served={} for a plan read as {:?} and payer {:?}",
            row.case,
            inside_the_profile && pays_for_the_family,
            support_plan_name_of(row.plan),
            row.payer
        );
    }
}

/// The gate runs before the page is assembled, so a paginated request meets it
/// whatever it asks for: with and without a `nextToken` the walk itself minted,
/// and with and without an `accountId` filter.
#[tokio::test]
async fn the_paginated_read_is_refused_on_a_resumed_page_too() {
    let subscribed = Row {
        case: "Enterprise Support",
        plan: Some("enterprise"),
        payer: ACCOUNT_ID,
        served: true,
    };
    let (router, engine) = emulator_for(&subscribed);

    // One entry per page, so the first page of the two seeded bills hands back
    // a cut point to resume from.
    let first = json!({ "billingMonth": PAST_MONTH, "maxResults": 1 });
    let (status, body) = read(&router, "ListEnterpriseSupportLinkedAccountCharges", &first).await;
    assert_eq!(
        status, 200,
        "setup: expected the first page to be answered, got {status} {body}"
    );
    let token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the first page must hand back a cursor, got {body}"))
        .to_string();

    // The same account loses the subscription that made it a designated primary
    // payer: every shape of request is refused from here on.
    set_support_plan(&engine, None);

    let requests: Vec<(&str, Value)> = vec![
        ("a first page", first.clone()),
        (
            "a resumed page",
            json!({ "billingMonth": PAST_MONTH, "maxResults": 1, "nextToken": token }),
        ),
        (
            "a page narrowed to one account",
            json!({ "billingMonth": PAST_MONTH, "accountId": MEMBER_ACCOUNT_ID }),
        ),
        ("the whole month", json!({ "billingMonth": PAST_MONTH })),
    ];
    for (case, request) in requests {
        let (status, body) = read(
            &router,
            "ListEnterpriseSupportLinkedAccountCharges",
            &request,
        )
        .await;
        assert_refused(
            case,
            "ListEnterpriseSupportLinkedAccountCharges",
            status,
            &body,
        );
    }
}

/// A refused read changes nothing a later caller sees: the stores are exactly
/// as they were, and the same request from a caller that IS a designated
/// primary payer is answered in full.
#[tokio::test]
async fn a_refused_read_writes_nothing() {
    let unsubscribed = Row {
        case: "no Premium Support subscription at all",
        plan: None,
        payer: ACCOUNT_ID,
        served: false,
    };
    let (router, engine) = emulator_for(&unsubscribed);
    let resident = |engine: &Arc<engine::InMemoryEngine>| {
        let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let state = state.lock();
        (
            state.support_eligible_spend.len(),
            state.billing_family_management_account_id.clone(),
        )
    };
    let before = resident(&engine);

    for operation in ENTERPRISE_SUPPORT_READS {
        let (status, body) = read(&router, operation, &json!({ "billingMonth": PAST_MONTH })).await;
        assert_refused(unsubscribed.case, operation, status, &body);
    }
    assert_eq!(
        resident(&engine),
        before,
        "case {:?}: a refused read leaves the store exactly as it was",
        unsubscribed.case
    );

    // The refusal is about the caller's standing, not about the request: the
    // same requests are answered once the account holds the subscription.
    set_support_plan(&engine, Some("enterprise"));
    for operation in ENTERPRISE_SUPPORT_READS {
        let (status, body) = read(&router, operation, &json!({ "billingMonth": PAST_MONTH })).await;
        assert_eq!(
            status, 200,
            "case \"subscribed again\" on {operation}: expected HTTP 200, got {status} {body}"
        );
    }
    assert_eq!(
        resident(&engine),
        before,
        "case \"subscribed again\": an answered read leaves the store exactly as it was"
    );
}
