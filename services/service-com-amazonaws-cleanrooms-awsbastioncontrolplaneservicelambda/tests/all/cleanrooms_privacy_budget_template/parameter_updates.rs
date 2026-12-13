// SPDX-License-Identifier: CC0-1.0

//! Editing a stored privacy budget template's PARAMETERS, the rule
//! `UpdatePrivacyBudgetTemplate` follows.
//!
//! Two rules are under test, each asserted over a TABLE whose rows differ along what the
//! rule generalises over (budget type, which members the request states, how many budget
//! parameters it carries, the published bounds of each value) rather than re-running one
//! request:
//!
//! 1. An update applies exactly the parameters it states: a parameter the request carries
//!    replaces the stored one, a parameter it omits — down to an update that carries no
//!    `parameters` at all — keeps the value it had, every member the request declares no
//!    way to move (the identity members, `createTime`, `autoRefresh`, and an access
//!    budget's `resourceArn`) is left as stored, `updateTime` moves to the instant of the
//!    call, and a later read of the template serves exactly the record the update
//!    answered with.
//! 2. A request that names a resource the store does not hold, or a `privacyBudgetType`
//!    that is neither the type the addressed template configures nor the type the
//!    `parameters` union it carries declares, is refused with the modelled error for that
//!    failure and the stored template is left exactly as it was.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses, with the one harness the suites of this crate share
//! ([`crate::cleanrooms_collaboration_lifecycle::Emulator`]).

use serde_json::{json, Value};

use super::{
    access_budget, collaboration_with_membership, create_template, differential_privacy,
    get_template, ABSENT_UUID, ALL_PRIVACY_BUDGET_TYPES,
};
use crate::cleanrooms_collaboration_lifecycle::{
    error_code, error_message, once_the_clock_has_left, Emulator,
};

/// Every `AccessBudgetType` the model declares (shape `AccessBudgetType`).
const ALL_ACCESS_BUDGET_TYPES: [&str; 4] =
    ["CALENDAR_DAY", "CALENDAR_MONTH", "CALENDAR_WEEK", "LIFETIME"];

/// Every `AutoRefreshMode` the model declares (shape `AutoRefreshMode`).
const ALL_AUTO_REFRESH_MODES: [&str; 2] = ["ENABLED", "DISABLED"];

/// The published bounds of `DifferentialPrivacyTemplateUpdateParameters$epsilon` (model
/// shape `Epsilon`, range 1..20).
const EPSILON_MIN: i64 = 1;
const EPSILON_MAX: i64 = 20;

/// The published bounds of
/// `DifferentialPrivacyTemplateUpdateParameters$usersNoisePerQuery` (model shape
/// `UsersNoisePerQuery`, range 10..100).
const USERS_NOISE_MIN: i64 = 10;
const USERS_NOISE_MAX: i64 = 100;

/// The published bounds of `BudgetParameter$budget` (model shape `Budget`, range
/// 0..1000000).
const BUDGET_MIN: i64 = 0;
const BUDGET_MAX: i64 = 1_000_000;

/// `UpdatePrivacyBudgetTemplate` over the wire, as the model binds it
/// (`PATCH /memberships/{membershipIdentifier}/privacybudgettemplates/{privacyBudgetTemplateIdentifier}`).
async fn update_template(
    emulator: &Emulator,
    membership_id: &str,
    template_id: &str,
    body: Value,
) -> (u16, Value) {
    emulator
        .call(
            "PATCH",
            &format!("/memberships/{membership_id}/privacybudgettemplates/{template_id}"),
            Some(body),
        )
        .await
}

/// One row of the partial-update table: what the template is created with, what the update
/// states, and the parameters the template must hold afterwards.
struct UpdateCase {
    label: &'static str,
    privacy_budget_type: &'static str,
    /// The create's `parameters`, built from the membership ARN (an access-budget row
    /// names a resource of that membership).
    created: fn(&str) -> Value,
    /// The update's `parameters`, or `None` for an update that carries none at all.
    update: Option<fn(&str) -> Value>,
    /// The `parameters` the stored template must report once the update is applied.
    expected: fn(&str) -> Value,
}

fn update_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            label: "differential privacy: epsilon alone moves, the noise parameter keeps its value",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            created: |_| differential_privacy(5, 30),
            update: Some(|_| json!({ "differentialPrivacy": { "epsilon": 9 } })),
            expected: |_| differential_privacy(9, 30),
        },
        UpdateCase {
            label: "differential privacy: the noise parameter alone moves, epsilon keeps its value",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            created: |_| differential_privacy(5, 30),
            update: Some(|_| json!({ "differentialPrivacy": { "usersNoisePerQuery": 75 } })),
            expected: |_| differential_privacy(5, 75),
        },
        UpdateCase {
            label: "differential privacy: both members move, to the upper published bounds",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            created: |_| differential_privacy(5, 30),
            update: Some(|_| differential_privacy(EPSILON_MAX, USERS_NOISE_MAX)),
            expected: |_| differential_privacy(EPSILON_MAX, USERS_NOISE_MAX),
        },
        UpdateCase {
            label: "differential privacy: both members move, from the lower published bounds",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            created: |_| differential_privacy(EPSILON_MIN, USERS_NOISE_MIN),
            update: Some(|_| differential_privacy(12, 55)),
            expected: |_| differential_privacy(12, 55),
        },
        UpdateCase {
            label: "differential privacy: an update that states neither member moves neither",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            created: |_| differential_privacy(5, 30),
            update: Some(|_| json!({ "differentialPrivacy": {} })),
            expected: |_| differential_privacy(5, 30),
        },
        UpdateCase {
            label: "differential privacy: an update carrying no parameters moves nothing",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            created: |_| differential_privacy(5, 30),
            update: None,
            expected: |_| differential_privacy(5, 30),
        },
        UpdateCase {
            label: "access budget: one parameter replaced by two, at the budget maximum",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": BUDGET_MIN }]),
                )
            },
            update: Some(|_| {
                json!({
                    "accessBudget": {
                        "budgetParameters": [
                            {
                                "type": ALL_ACCESS_BUDGET_TYPES[0],
                                "budget": BUDGET_MAX,
                                "autoRefresh": ALL_AUTO_REFRESH_MODES[0],
                            },
                            {
                                "type": ALL_ACCESS_BUDGET_TYPES[2],
                                "budget": 7,
                                "autoRefresh": ALL_AUTO_REFRESH_MODES[1],
                            },
                        ]
                    }
                })
            }),
            expected: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([
                        {
                            "type": ALL_ACCESS_BUDGET_TYPES[0],
                            "budget": BUDGET_MAX,
                            "autoRefresh": ALL_AUTO_REFRESH_MODES[0],
                        },
                        {
                            "type": ALL_ACCESS_BUDGET_TYPES[2],
                            "budget": 7,
                            "autoRefresh": ALL_AUTO_REFRESH_MODES[1],
                        },
                    ]),
                )
            },
        },
        UpdateCase {
            label: "access budget: two parameters replaced by one",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([
                        { "type": ALL_ACCESS_BUDGET_TYPES[0], "budget": 10 },
                        { "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 20 },
                    ]),
                )
            },
            update: Some(|_| {
                json!({
                    "accessBudget": {
                        "budgetParameters": [{
                            "type": ALL_ACCESS_BUDGET_TYPES[1],
                            "budget": 500,
                            "autoRefresh": ALL_AUTO_REFRESH_MODES[0],
                        }]
                    }
                })
            }),
            expected: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{
                        "type": ALL_ACCESS_BUDGET_TYPES[1],
                        "budget": 500,
                        "autoRefresh": ALL_AUTO_REFRESH_MODES[0],
                    }]),
                )
            },
        },
        UpdateCase {
            label: "access budget: an update carrying no parameters moves nothing",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[1], "budget": 42 }]),
                )
            },
            update: None,
            expected: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[1], "budget": 42 }]),
                )
            },
        },
    ]
}

#[tokio::test]
async fn an_update_moves_the_parameters_it_states_and_leaves_the_rest() {
    let emulator = Emulator::new();

    for (row, case) in update_cases().into_iter().enumerate() {
        let label = case.label;
        // Each row needs its own collaboration: a collaboration holds one template per
        // budget type.
        let (_, membership) =
            collaboration_with_membership(&emulator, &format!("pbt-update-{row}")).await;
        let membership_id = membership["id"].as_str().expect("membership.id").to_string();
        let membership_arn = membership["arn"].as_str().expect("membership.arn").to_string();

        let (status, created) = create_template(
            &emulator,
            &membership_id,
            json!({
                "privacyBudgetType": case.privacy_budget_type,
                "parameters": (case.created)(&membership_arn),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
        );
        let before = created["privacyBudgetTemplate"].clone();
        let id = before["id"].as_str().expect("template.id").to_string();
        let create_time = before["createTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {label:?}: no createTime in {before}"));

        // So that "the update restamped `updateTime`" is observable: every instant this
        // service reports is stated to the millisecond.
        once_the_clock_has_left(create_time).await;

        let mut body = json!({ "privacyBudgetType": case.privacy_budget_type });
        if let Some(parameters) = case.update {
            body["parameters"] = parameters(&membership_arn);
        }
        let (status, answer) = update_template(&emulator, &membership_id, &id, body).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected UpdatePrivacyBudgetTemplate 200, got {status} with {answer}"
        );
        let updated = answer["privacyBudgetTemplate"].clone();

        assert_eq!(
            updated["parameters"],
            (case.expected)(&membership_arn),
            "case {label:?}: expected parameters {}, got {}",
            (case.expected)(&membership_arn),
            updated["parameters"]
        );

        // Nothing the request declares a way to move is moved.
        for member in [
            "id",
            "arn",
            "membershipId",
            "membershipArn",
            "collaborationId",
            "collaborationArn",
            "privacyBudgetType",
            "autoRefresh",
            "createTime",
        ] {
            assert_eq!(
                updated[member], before[member],
                "case {label:?}: {member} must be left as created ({}), got {}",
                before[member], updated[member]
            );
        }

        let update_time = updated["updateTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {label:?}: no updateTime in {updated}"));
        assert!(
            update_time > create_time,
            "case {label:?}: expected updateTime past the create instant {create_time}, got \
             {update_time}"
        );

        // Answered from the store: a later read serves exactly the record the update
        // answered with.
        let (status, fetched) = get_template(&emulator, &membership_id, &id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetPrivacyBudgetTemplate 200, got {status} with {fetched}"
        );
        assert_eq!(
            fetched["privacyBudgetTemplate"], updated,
            "case {label:?}: the read must serve the updated record {updated}, got {}",
            fetched["privacyBudgetTemplate"]
        );
    }
}

/// One row of the refusal table: how the request is addressed and what it carries, and
/// the modelled failure it must answer with.
struct RefusalCase {
    label: &'static str,
    /// The membership the request addresses: `None` for the one holding the template.
    membership_identifier: Option<&'static str>,
    /// The template the request addresses: `None` for the stored one, `Some(None)` for
    /// the one stored in ANOTHER collaboration.
    template_identifier: Option<Option<&'static str>>,
    privacy_budget_type: &'static str,
    /// The request's `parameters`, built from the membership ARN.
    parameters: fn(&str) -> Value,
    expected_status: u16,
    expected_code: &'static str,
    /// The `resourceType` a `ResourceNotFoundException` must report.
    expected_resource_type: Option<&'static str>,
    /// The member a `ValidationException`'s `fieldList` must name.
    expected_field: Option<&'static str>,
}

fn refusal_cases() -> Vec<RefusalCase> {
    vec![
        RefusalCase {
            label: "a membership the store does not hold",
            membership_identifier: Some(ABSENT_UUID),
            template_identifier: None,
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |_| differential_privacy(9, 40),
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
            expected_resource_type: Some("MEMBERSHIP"),
            expected_field: None,
        },
        RefusalCase {
            label: "a privacy budget template the store does not hold",
            membership_identifier: None,
            template_identifier: Some(Some(ABSENT_UUID)),
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |_| differential_privacy(9, 40),
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
            expected_resource_type: Some("PRIVACY_BUDGET_TEMPLATE"),
            expected_field: None,
        },
        RefusalCase {
            label: "a template of another collaboration, addressed through this membership",
            membership_identifier: None,
            template_identifier: Some(None),
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |_| differential_privacy(9, 40),
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
            expected_resource_type: Some("PRIVACY_BUDGET_TEMPLATE"),
            expected_field: None,
        },
        RefusalCase {
            label: "a privacyBudgetType the addressed template does not configure",
            membership_identifier: None,
            template_identifier: None,
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            parameters: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 11 }]),
                )
            },
            expected_status: 400,
            expected_code: "ValidationException",
            expected_resource_type: None,
            expected_field: Some("privacyBudgetType"),
        },
        RefusalCase {
            label: "parameters of the other budget type than the privacyBudgetType named",
            membership_identifier: None,
            template_identifier: None,
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            parameters: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 11 }]),
                )
            },
            expected_status: 400,
            expected_code: "ValidationException",
            expected_resource_type: None,
            expected_field: Some("parameters"),
        },
    ]
}

/// The template another collaboration holds, with the membership it is reached through:
/// a refused update must leave it where it is, and one row addresses it through the
/// WRONG membership.
struct Elsewhere {
    membership_id: String,
    template_id: String,
    template: Value,
}

#[tokio::test]
async fn an_update_naming_the_wrong_resource_or_budget_type_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();

    for (row, case) in refusal_cases().into_iter().enumerate() {
        let label = case.label;
        let (_, membership) =
            collaboration_with_membership(&emulator, &format!("pbt-refuse-{row}")).await;
        let membership_id = membership["id"].as_str().expect("membership.id").to_string();
        let membership_arn = membership["arn"].as_str().expect("membership.arn").to_string();

        let (status, created) = create_template(
            &emulator,
            &membership_id,
            json!({
                "privacyBudgetType": ALL_PRIVACY_BUDGET_TYPES[0],
                "parameters": differential_privacy(5, 30),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
        );
        let before = created["privacyBudgetTemplate"].clone();
        let id = before["id"].as_str().expect("template.id").to_string();

        // The row that addresses another collaboration's template needs one to exist
        // there: same budget type, reached through a membership of its own.
        let elsewhere = {
            let (_, other_membership) =
                collaboration_with_membership(&emulator, &format!("pbt-refuse-other-{row}")).await;
            let other_membership_id = other_membership["id"]
                .as_str()
                .expect("membership.id")
                .to_string();
            let (status, other_created) = create_template(
                &emulator,
                &other_membership_id,
                json!({
                    "privacyBudgetType": ALL_PRIVACY_BUDGET_TYPES[0],
                    "parameters": differential_privacy(5, 30),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "setup {label:?}: expected the other collaboration's create to answer 200, got \
                 {status} with {other_created}"
            );
            let template = other_created["privacyBudgetTemplate"].clone();
            Elsewhere {
                membership_id: other_membership_id,
                template_id: template["id"].as_str().expect("template.id").to_string(),
                template,
            }
        };

        let addressed_membership = case.membership_identifier.unwrap_or(&membership_id);
        let addressed_template = match case.template_identifier {
            None => id.clone(),
            Some(None) => elsewhere.template_id.clone(),
            Some(Some(identifier)) => identifier.to_string(),
        };

        let (status, answer) = update_template(
            &emulator,
            addressed_membership,
            &addressed_template,
            json!({
                "privacyBudgetType": case.privacy_budget_type,
                "parameters": (case.parameters)(&membership_arn),
            }),
        )
        .await;
        assert_eq!(
            status, case.expected_status,
            "case {label:?}: expected HTTP {}, got {status} with {answer}",
            case.expected_status
        );
        assert_eq!(
            error_code(&answer),
            case.expected_code,
            "case {label:?}: expected {}, got {answer}",
            case.expected_code
        );
        assert!(
            !error_message(&answer).is_empty(),
            "case {label:?}: the refusal must carry a message, got {answer}"
        );
        if let Some(resource_type) = case.expected_resource_type {
            assert_eq!(
                answer["resourceType"].as_str(),
                Some(resource_type),
                "case {label:?}: expected resourceType {resource_type:?}, got {:?}",
                answer["resourceType"]
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(if case.membership_identifier.is_some() {
                    addressed_membership
                } else {
                    addressed_template.as_str()
                }),
                "case {label:?}: the refusal must name the resource that was not found, got {:?}",
                answer["resourceId"]
            );
        }
        if let Some(field) = case.expected_field {
            assert_eq!(
                answer["reason"].as_str(),
                Some("FIELD_VALIDATION_FAILED"),
                "case {label:?}: expected reason FIELD_VALIDATION_FAILED, got {:?}",
                answer["reason"]
            );
            assert_eq!(
                answer["fieldList"][0]["name"].as_str(),
                Some(field),
                "case {label:?}: expected fieldList to name {field:?}, got {:?}",
                answer["fieldList"]
            );
        }

        // A refused update changes nothing: the template this membership holds is exactly
        // as created, and so is the one the other collaboration holds.
        let (status, fetched) = get_template(&emulator, &membership_id, &id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetPrivacyBudgetTemplate 200, got {status} with {fetched}"
        );
        assert_eq!(
            fetched["privacyBudgetTemplate"], before,
            "case {label:?}: a refused update must leave the stored template at {before}, got {}",
            fetched["privacyBudgetTemplate"]
        );
        let (status, fetched) =
            get_template(&emulator, &elsewhere.membership_id, &elsewhere.template_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetPrivacyBudgetTemplate 200 for the other \
             collaboration's template, got {status} with {fetched}"
        );
        assert_eq!(
            fetched["privacyBudgetTemplate"], elsewhere.template,
            "case {label:?}: a refused update must leave another collaboration's template at {}, \
             got {}",
            elsewhere.template, fetched["privacyBudgetTemplate"]
        );
    }
}
