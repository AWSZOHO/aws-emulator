// SPDX-License-Identifier: CC0-1.0

//! `ListPrivacyBudgets`: the privacy budgets a membership's collaboration holds.
//!
//! The rules under test:
//!
//! * the listing reports one summary per OPEN privacy budget of the requested
//!   `privacyBudgetType` in the collaboration the membership in the path belongs to — the
//!   budget each of that collaboration's privacy budget templates opened — with the
//!   budget's own identity and instants, the template that configures it, and the
//!   membership and collaboration that hold it;
//! * it reports the SAME budgets the collaboration-scoped listing reports for that
//!   collaboration, narrowed to the shape that also names the membership;
//! * `accessBudgetResourceArn` narrows the listing to the budgets of that resource, and a
//!   differential-privacy budget, which budgets no single resource, is none of them;
//! * it follows state: no template means an empty list, a create adds exactly its own row,
//!   a delete removes it, and another collaboration's budgets are never reported;
//! * a membership the store does not hold, a `maxResults` outside the declared range and a
//!   `nextToken` the service never handed out are refused with the modelled error for that
//!   failure, and the read changes nothing a later caller sees.
//!
//! The tables vary what those rules generalise over: both `PrivacyBudgetType` values, the
//! published bounds of the differential-privacy parameters, every `AccessBudgetType` the
//! model declares (shape `AccessBudgetType`: CALENDAR_DAY | CALENDAR_WEEK | CALENDAR_MONTH
//! | LIFETIME), one and two budget parameters, both page sizes at the published bounds of
//! `maxResults`, and collaborations holding a budget and holding none. Every request goes
//! over the wire through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, is_model_uuid, minimal_collaboration, Emulator,
    ALL_LOG_STATUSES,
};
// The create call, the budget-type catalog and the never-minted identifier are the ones
// `cleanrooms_privacy_budget_template` already defines; this suite imports them rather than
// keeping a second copy.
use super::cleanrooms_privacy_budget_template::{
    create_template, ABSENT_UUID, ALL_PRIVACY_BUDGET_TYPES,
};

/// The published bounds of `ListPrivacyBudgetsInput$maxResults` (model shape `MaxResults`,
/// range 1..100).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The members `PrivacyBudgetSummary` declares (model shape `PrivacyBudgetSummary`), every
/// one of them required.
const SUMMARY_MEMBERS: [&str; 11] = [
    "id",
    "privacyBudgetTemplateId",
    "privacyBudgetTemplateArn",
    "membershipId",
    "membershipArn",
    "collaborationId",
    "collaborationArn",
    "type",
    "createTime",
    "updateTime",
    "budget",
];

/// A collaboration and the caller's membership in it.
struct Party {
    collaboration_id: String,
    collaboration_arn: String,
    membership_id: String,
    membership_arn: String,
}

async fn party(emulator: &Emulator, name: &str) -> Party {
    let (status, created) = emulator
        .create_collaboration(minimal_collaboration(name))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateCollaboration 200, got {status} with {created}"
    );
    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": created["collaboration"]["id"],
            "queryLogStatus": ALL_LOG_STATUSES[0],
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateMembership 200, got {status} with {joined}"
    );
    Party {
        collaboration_id: string_at(&created, &["collaboration", "id"], name),
        collaboration_arn: string_at(&created, &["collaboration", "arn"], name),
        membership_id: string_at(&joined, &["membership", "id"], name),
        membership_arn: string_at(&joined, &["membership", "arn"], name),
    }
}

/// The string at `path` in `body`, or a panic naming the case.
fn string_at(body: &Value, path: &[&str], case: &str) -> String {
    let mut at = body;
    for segment in path {
        at = &at[*segment];
    }
    at.as_str()
        .unwrap_or_else(|| panic!("case {case}: no {} in {body}", path.join(".")))
        .to_string()
}

/// `ListPrivacyBudgets` for one membership. `query` carries at least the required
/// `privacyBudgetType`.
async fn list_budgets(emulator: &Emulator, membership_id: &str, query: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/memberships/{membership_id}/privacybudgets?{query}"),
            None,
        )
        .await
}

/// `ListCollaborationPrivacyBudgets`, the collaboration-scoped view of the same budgets.
async fn list_collaboration_budgets(
    emulator: &Emulator,
    collaboration_id: &str,
    query: &str,
) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/collaborations/{collaboration_id}/privacybudgets?{query}"),
            None,
        )
        .await
}

/// The summaries one `ListPrivacyBudgets` page carries, with the required member asserted
/// present.
async fn summaries(emulator: &Emulator, membership_id: &str, query: &str, case: &str) -> Vec<Value> {
    let (status, body) = list_budgets(emulator, membership_id, query).await;
    assert_eq!(
        status, 200,
        "case {case}: expected ListPrivacyBudgets 200, got {status} with {body}"
    );
    body["privacyBudgetSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: no privacyBudgetSummaries array in {body}"))
        .clone()
}

/// Differential-privacy parameters.
fn differential_privacy(epsilon: i64, users_noise_per_query: i64) -> Value {
    json!({
        "differentialPrivacy": {
            "epsilon": epsilon,
            "usersNoisePerQuery": users_noise_per_query,
        }
    })
}

/// The resource an access budget of this membership budgets, in the form the model's
/// `BudgetedResourceArn` pattern declares.
fn budgeted_resource(membership_arn: &str) -> String {
    format!("{membership_arn}/configuredtableassociation/0a1b2c3d")
}

/// Access-budget parameters for that resource.
fn access_budget(membership_arn: &str, budget_parameters: Value) -> Value {
    json!({
        "accessBudget": {
            "budgetParameters": budget_parameters,
            "resourceArn": budgeted_resource(membership_arn),
        }
    })
}

/// One row of the "a template opens the budget this listing reports" table.
struct BudgetCase {
    label: &'static str,
    privacy_budget_type: &'static str,
    /// Builds the template's `parameters` from the membership ARN (the access-budget rows
    /// budget a resource of that membership).
    parameters: fn(&str) -> Value,
}

/// The rows span what the rule generalises over: both `PrivacyBudgetType` values, the
/// published bounds of the differential-privacy parameters, every `AccessBudgetType` the
/// model declares, and one and two budget parameters.
fn budget_cases() -> Vec<BudgetCase> {
    vec![
        BudgetCase {
            label: "differential privacy at the lower published bounds",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |_| differential_privacy(1, 10),
        },
        BudgetCase {
            label: "differential privacy mid-range",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |_| differential_privacy(9, 55),
        },
        BudgetCase {
            label: "differential privacy at the upper published bounds",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |_| differential_privacy(20, 100),
        },
        BudgetCase {
            label: "access budget: one LIFETIME parameter",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            parameters: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": "LIFETIME", "budget": 1_000 }]),
                )
            },
        },
        BudgetCase {
            label: "access budget: a daily and a weekly parameter",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            parameters: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([
                        { "type": "CALENDAR_DAY", "budget": 11, "autoRefresh": "ENABLED" },
                        { "type": "CALENDAR_WEEK", "budget": 7, "autoRefresh": "DISABLED" },
                    ]),
                )
            },
        },
        BudgetCase {
            label: "access budget: one monthly parameter",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            parameters: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": "CALENDAR_MONTH", "budget": 25 }]),
                )
            },
        },
    ]
}

/// The `privacyBudgetType` of the catalog that `privacy_budget_type` is not.
fn other_budget_type(privacy_budget_type: &str) -> &'static str {
    ALL_PRIVACY_BUDGET_TYPES
        .into_iter()
        .find(|known| *known != privacy_budget_type)
        .expect("the budget-type catalog holds more than one value")
}

#[tokio::test]
async fn each_template_opens_the_budget_the_membership_listing_reports() {
    let emulator = Emulator::new();

    for (row, case) in budget_cases().into_iter().enumerate() {
        let label = case.label;
        let party = party(&emulator, &format!("membership-budget-{row}")).await;

        // Before any template the collaboration holds no budget of either type.
        for budget_type in ALL_PRIVACY_BUDGET_TYPES {
            let seen = summaries(
                &emulator,
                &party.membership_id,
                &format!("privacyBudgetType={budget_type}"),
                &format!("{label} before the create, {budget_type}"),
            )
            .await;
            assert!(
                seen.is_empty(),
                "case {label}: a collaboration with no template must report no {budget_type} \
                 budget, got {seen:?}"
            );
        }

        let (status, created) = create_template(
            &emulator,
            &party.membership_id,
            json!({
                "privacyBudgetType": case.privacy_budget_type,
                "parameters": (case.parameters)(&party.membership_arn),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup {label}: CreatePrivacyBudgetTemplate answered {status} with {created}"
        );
        let template_id = string_at(&created, &["privacyBudgetTemplate", "id"], label);
        let template_arn = string_at(&created, &["privacyBudgetTemplate", "arn"], label);

        let seen = summaries(
            &emulator,
            &party.membership_id,
            &format!("privacyBudgetType={}", case.privacy_budget_type),
            label,
        )
        .await;
        assert_eq!(
            seen.len(),
            1,
            "case {label}: a template opens exactly one budget, got {seen:?}"
        );
        let summary = &seen[0];
        for member in SUMMARY_MEMBERS {
            assert!(
                summary.get(member).is_some(),
                "case {label}: the summary must carry the required {member}, got {summary}"
            );
        }
        let budget_id = summary["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label}: the summary carried no id: {summary}"));
        assert!(
            is_model_uuid(budget_id),
            "case {label}: the budget id must have the modelled form, got {budget_id:?}"
        );
        assert_ne!(
            budget_id, template_id,
            "case {label}: the budget has an identity of its own, not the template's"
        );
        assert_eq!(
            summary["privacyBudgetTemplateId"].as_str(),
            Some(template_id.as_str()),
            "case {label}: expected privacyBudgetTemplateId {template_id}, got {summary}"
        );
        assert_eq!(
            summary["privacyBudgetTemplateArn"].as_str(),
            Some(template_arn.as_str()),
            "case {label}: expected privacyBudgetTemplateArn {template_arn}, got {summary}"
        );
        assert_eq!(
            summary["membershipId"].as_str(),
            Some(party.membership_id.as_str()),
            "case {label}: expected membershipId {}, got {summary}",
            party.membership_id
        );
        assert_eq!(
            summary["membershipArn"].as_str(),
            Some(party.membership_arn.as_str()),
            "case {label}: expected membershipArn {}, got {summary}",
            party.membership_arn
        );
        assert_eq!(
            summary["collaborationId"].as_str(),
            Some(party.collaboration_id.as_str()),
            "case {label}: expected collaborationId {}, got {summary}",
            party.collaboration_id
        );
        assert_eq!(
            summary["collaborationArn"].as_str(),
            Some(party.collaboration_arn.as_str()),
            "case {label}: expected collaborationArn {}, got {summary}",
            party.collaboration_arn
        );
        assert_eq!(
            summary["type"].as_str(),
            Some(case.privacy_budget_type),
            "case {label}: expected type {}, got {summary}",
            case.privacy_budget_type
        );

        // The same budget read through the collaboration: the two listings report one
        // resource, so every member both shapes declare agrees.
        let (status, collaboration_view) = list_collaboration_budgets(
            &emulator,
            &party.collaboration_id,
            &format!("privacyBudgetType={}", case.privacy_budget_type),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label}: ListCollaborationPrivacyBudgets answered {status} with \
             {collaboration_view}"
        );
        let collaboration_summaries = collaboration_view["collaborationPrivacyBudgetSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label}: no summaries in {collaboration_view}"));
        assert_eq!(
            collaboration_summaries.len(),
            1,
            "case {label}: the collaboration must report the same one budget, got \
             {collaboration_view}"
        );
        let shared = &collaboration_summaries[0];
        for member in [
            "id",
            "privacyBudgetTemplateId",
            "privacyBudgetTemplateArn",
            "collaborationId",
            "collaborationArn",
            "type",
            "createTime",
            "updateTime",
            "budget",
        ] {
            assert_eq!(
                summary.get(member),
                shared.get(member),
                "case {label}: {member} must be the same budget's in both listings, got {:?} vs \
                 {:?}",
                summary.get(member),
                shared.get(member)
            );
        }

        // A template configures the budget of ONE type, so the other type's listing is
        // empty for the same membership.
        let other = other_budget_type(case.privacy_budget_type);
        let seen = summaries(
            &emulator,
            &party.membership_id,
            &format!("privacyBudgetType={other}"),
            &format!("{label} filtered to {other}"),
        )
        .await;
        assert!(
            seen.is_empty(),
            "case {label}: a {} template opens no {other} budget, got {seen:?}",
            case.privacy_budget_type
        );
    }
}

#[tokio::test]
async fn the_access_budget_resource_filter_narrows_the_listing_to_that_resource() {
    let emulator = Emulator::new();
    let party = party(&emulator, "budget-resource-filter").await;

    // One collaboration holds a budget of each type: only the access budget names a
    // resource.
    let parameters = [
        (
            ALL_PRIVACY_BUDGET_TYPES[0],
            differential_privacy(3, 15),
        ),
        (
            ALL_PRIVACY_BUDGET_TYPES[1],
            access_budget(
                &party.membership_arn,
                json!([{ "type": "CALENDAR_DAY", "budget": 42 }]),
            ),
        ),
    ];
    for (budget_type, parameters) in parameters {
        let (status, created) = create_template(
            &emulator,
            &party.membership_id,
            json!({
                "privacyBudgetType": budget_type,
                "parameters": parameters,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup {budget_type}: create answered {status} with {created}"
        );
    }

    let budgeted = budgeted_resource(&party.membership_arn);
    let other_resource = format!("{}/intermediatetable/9f8e7d6c", party.membership_arn);

    // Rows: each budget type, crossed with the resource the access budget names, a
    // resource of the same membership it does not name, and no filter at all.
    let cases: [(&str, Option<&str>, usize); 6] = [
        (ALL_PRIVACY_BUDGET_TYPES[1], None, 1),
        (ALL_PRIVACY_BUDGET_TYPES[1], Some(&budgeted), 1),
        (ALL_PRIVACY_BUDGET_TYPES[1], Some(&other_resource), 0),
        (ALL_PRIVACY_BUDGET_TYPES[0], None, 1),
        // A differential-privacy budget budgets no single resource, so no resource filter
        // selects it.
        (ALL_PRIVACY_BUDGET_TYPES[0], Some(&budgeted), 0),
        (ALL_PRIVACY_BUDGET_TYPES[0], Some(&other_resource), 0),
    ];
    for (budget_type, filter, expected) in cases {
        let label = format!("{budget_type} filtered by {filter:?}");
        let mut query = format!("privacyBudgetType={budget_type}");
        if let Some(arn) = filter {
            query.push_str(&format!("&accessBudgetResourceArn={arn}"));
        }
        let seen = summaries(&emulator, &party.membership_id, &query, &label).await;
        assert_eq!(
            seen.len(),
            expected,
            "case {label}: expected {expected} summaries, got {seen:?}"
        );
        for summary in &seen {
            assert_eq!(
                summary["type"].as_str(),
                Some(budget_type),
                "case {label}: a reported budget must be of the requested type, got {summary}"
            );
            if budget_type == ALL_PRIVACY_BUDGET_TYPES[1] {
                assert_eq!(
                    summary["budget"]["accessBudget"]["resourceArn"].as_str(),
                    Some(budgeted.as_str()),
                    "case {label}: expected the budgeted resource {budgeted}, got {summary}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_listing_follows_state_and_reports_no_other_collaborations_budget() {
    let emulator = Emulator::new();
    let budget_type = ALL_PRIVACY_BUDGET_TYPES[0];
    let query = format!("privacyBudgetType={budget_type}");

    let mine = party(&emulator, "budgets-mine").await;
    let theirs = party(&emulator, "budgets-theirs").await;

    let mut opened: Vec<(String, String)> = Vec::new();
    for (label, party) in [("mine", &mine), ("theirs", &theirs)] {
        let (status, created) = create_template(
            &emulator,
            &party.membership_id,
            json!({
                "privacyBudgetType": budget_type,
                "parameters": differential_privacy(4, 20),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup {label}: create answered {status} with {created}"
        );
        let template_id = string_at(&created, &["privacyBudgetTemplate", "id"], label);
        let seen = summaries(&emulator, &party.membership_id, &query, label).await;
        assert_eq!(
            seen.len(),
            1,
            "case {label}: the collaboration must report its own budget, got {seen:?}"
        );
        opened.push((
            template_id,
            seen[0]["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {label}: no budget id in {:?}", seen[0]))
                .to_string(),
        ));
    }

    // Each membership reports only the budget of its own collaboration.
    assert_ne!(
        opened[0].1, opened[1].1,
        "two collaborations hold two budgets, not one: {opened:?}"
    );
    for (label, party, expected) in [
        ("mine", &mine, &opened[0].1),
        ("theirs", &theirs, &opened[1].1),
    ] {
        let seen = summaries(&emulator, &party.membership_id, &query, label).await;
        assert_eq!(
            seen.iter().map(|s| s["id"].as_str()).collect::<Vec<_>>(),
            vec![Some(expected.as_str())],
            "case {label}: a membership must report only its own collaboration's budget"
        );
    }

    // Deleting the template that opened a budget closes it, and leaves the other
    // collaboration's alone.
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!(
                "/memberships/{}/privacybudgettemplates/{}",
                mine.membership_id, opened[0].0
            ),
            None,
        )
        .await;
    assert_eq!(
        status, 204,
        "setup delete: DeletePrivacyBudgetTemplate answered {status} with {body}"
    );
    let seen = summaries(&emulator, &mine.membership_id, &query, "after the delete").await;
    assert!(
        seen.is_empty(),
        "case after the delete: a closed budget must leave the listing, got {seen:?}"
    );
    let seen = summaries(&emulator, &theirs.membership_id, &query, "untouched").await;
    assert_eq!(
        seen.iter().map(|s| s["id"].as_str()).collect::<Vec<_>>(),
        vec![Some(opened[1].1.as_str())],
        "case untouched: another collaboration's budget must survive the delete"
    );
}

#[tokio::test]
async fn the_listing_pages_within_the_published_bounds_and_refuses_what_state_cannot_satisfy() {
    let emulator = Emulator::new();
    let party = party(&emulator, "budget-listing-refusals").await;
    let budget_type = ALL_PRIVACY_BUDGET_TYPES[0];
    let (status, created) = create_template(
        &emulator,
        &party.membership_id,
        json!({
            "privacyBudgetType": budget_type,
            "parameters": differential_privacy(6, 30),
        }),
    )
    .await;
    assert_eq!(status, 200, "setup: create answered {status} with {created}");

    // Each published bound of `maxResults` is accepted, and a complete page carries no
    // token.
    for max_results in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        let (status, body) = list_budgets(
            &emulator,
            &party.membership_id,
            &format!("privacyBudgetType={budget_type}&maxResults={max_results}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case maxResults={max_results}: a published bound must be accepted, got {status} \
             with {body}"
        );
        let page = body["privacyBudgetSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case maxResults={max_results}: no summaries in {body}"));
        assert!(
            page.len() as i64 <= max_results,
            "case maxResults={max_results}: page carried {} rows, more than asked",
            page.len()
        );
        assert!(
            body.get("nextToken").is_none(),
            "case maxResults={max_results}: a complete page must carry no nextToken, got {:?}",
            body.get("nextToken")
        );
    }

    // One past each published bound.
    for max_results in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1] {
        let (status, refused) = list_budgets(
            &emulator,
            &party.membership_id,
            &format!("privacyBudgetType={budget_type}&maxResults={max_results}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case maxResults={max_results}: expected a 400 refusal, got {status} with {refused}"
        );
    }

    // A token the service never handed out.
    for token in ["not-hex", "6e6f742d612d6b6e6f776e2d6964", ""] {
        let (status, refused) = list_budgets(
            &emulator,
            &party.membership_id,
            &format!("privacyBudgetType={budget_type}&nextToken={token}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case nextToken={token:?}: expected a 400 refusal, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case nextToken={token:?}: expected ValidationException, got {refused}"
        );
    }

    // A membership the store does not hold resolves no collaboration to read budgets from.
    let (status, refused) = list_budgets(
        &emulator,
        ABSENT_UUID,
        &format!("privacyBudgetType={budget_type}"),
    )
    .await;
    assert_eq!(
        status, 404,
        "case absent membership: expected 404, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case absent membership: expected ResourceNotFoundException, got {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!(
            "No such membership: {ABSENT_UUID} for account {}",
            account_id()
        ),
        "case absent membership: unexpected message in {refused}"
    );
    assert_eq!(
        refused["resourceId"].as_str(),
        Some(ABSENT_UUID),
        "case absent membership: expected resourceId {ABSENT_UUID}, got {refused}"
    );
    assert_eq!(
        refused["resourceType"].as_str(),
        Some("MEMBERSHIP"),
        "case absent membership: expected resourceType MEMBERSHIP, got {refused}"
    );
}

#[tokio::test]
async fn listing_privacy_budgets_does_not_change_what_a_later_caller_sees() {
    let emulator = Emulator::new();
    let party = party(&emulator, "budget-listing-is-a-read").await;
    for case in budget_cases() {
        // One collaboration holds at most one template per type, so only the first row of
        // each type is created here.
        let (status, created) = create_template(
            &emulator,
            &party.membership_id,
            json!({
                "privacyBudgetType": case.privacy_budget_type,
                "parameters": (case.parameters)(&party.membership_arn),
            }),
        )
        .await;
        assert!(
            status == 200 || status == 409,
            "setup {}: create answered {status} with {created}",
            case.label
        );
    }

    // Rows: both budget types, each read repeatedly and at each published page size.
    for budget_type in ALL_PRIVACY_BUDGET_TYPES {
        for max_results in [Some(MAX_RESULTS_MIN), Some(MAX_RESULTS_MAX), None] {
            let mut query = format!("privacyBudgetType={budget_type}");
            if let Some(max) = max_results {
                query.push_str(&format!("&maxResults={max}"));
            }
            let (_, first) = list_budgets(&emulator, &party.membership_id, &query).await;
            let (_, again) = list_budgets(&emulator, &party.membership_id, &query).await;
            assert_eq!(
                first, again,
                "case {budget_type} maxResults={max_results:?}: a read must answer the same twice"
            );
        }
    }
}
