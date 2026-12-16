// SPDX-License-Identifier: CC0-1.0

//! Reading a privacy budget template through its COLLABORATION, the rule
//! `GetCollaborationPrivacyBudgetTemplate` follows.
//!
//! A privacy budget template is created under one membership but configures the budget of
//! the collaboration that membership belongs to, so the collaboration-scoped read reports
//! that SAME stored record projected onto `CollaborationPrivacyBudgetTemplate`: every
//! member the membership-scoped read reports except the two membership members, plus the
//! account holding the membership it was created under. Two rules are under test, each
//! asserted over a TABLE whose rows differ along what the rule generalises over (budget
//! type, refresh cadence, the published bounds of the parameters, how many budget
//! parameters, which parameters an update states, and which resource the request
//! addresses):
//!
//! 1. the read reports the stored template the collaboration in the path holds — including
//!    everything a later update applied through the membership changed, since both reads
//!    serve one record and not two copies;
//! 2. an identifier that names no template of THAT collaboration is not found through it,
//!    and a collaboration the caller is not a party to is refused before any template is
//!    looked up.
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
    account_id, error_code, error_message, once_the_clock_has_left, Emulator,
};

/// Every `PrivacyBudgetTemplateAutoRefresh` the model declares (shape
/// `PrivacyBudgetTemplateAutoRefresh`).
const ALL_AUTO_REFRESH: [&str; 2] = ["CALENDAR_MONTH", "NONE"];

/// Every `AccessBudgetType` the model declares (shape `AccessBudgetType`).
const ALL_ACCESS_BUDGET_TYPES: [&str; 4] =
    ["CALENDAR_DAY", "CALENDAR_MONTH", "CALENDAR_WEEK", "LIFETIME"];

/// The published bounds of `DifferentialPrivacyTemplateParametersInput$epsilon` (model
/// shape `Epsilon`, range 1..20).
const EPSILON_MIN: i64 = 1;
const EPSILON_MAX: i64 = 20;

/// The published bounds of
/// `DifferentialPrivacyTemplateParametersInput$usersNoisePerQuery` (model shape
/// `UsersNoisePerQuery`, range 10..100).
const USERS_NOISE_MIN: i64 = 10;
const USERS_NOISE_MAX: i64 = 100;

/// The published bounds of `BudgetParameter$budget` (model shape `Budget`, range
/// 0..1000000).
const BUDGET_MIN: i64 = 0;
const BUDGET_MAX: i64 = 1_000_000;

/// `GetCollaborationPrivacyBudgetTemplate` over the wire, as the model binds it
/// (`GET /collaborations/{collaborationIdentifier}/privacybudgettemplates/{privacyBudgetTemplateIdentifier}`).
async fn get_collaboration_template(
    emulator: &Emulator,
    collaboration_id: &str,
    template_id: &str,
) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/collaborations/{collaboration_id}/privacybudgettemplates/{template_id}"),
            None,
        )
        .await
}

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

/// Builds a `parameters` union from the ARN of the membership the template is created
/// under (an access-budget row names a resource of that membership).
type Parameters = fn(&str) -> Value;

/// One row of the projection table: how the template is created, and the partial update
/// applied to it afterwards with the parameters it must then report.
struct ReadCase {
    label: &'static str,
    privacy_budget_type: &'static str,
    /// The create's `autoRefresh`, if the request states one.
    auto_refresh: Option<&'static str>,
    created: Parameters,
    /// The update's `parameters`, or `None` for an update that carries none at all.
    update: Option<Parameters>,
    /// The `parameters` the template must report once the update is applied.
    expected: Parameters,
}

fn read_cases() -> Vec<ReadCase> {
    vec![
        ReadCase {
            label: "differential privacy at the lower published bounds, refreshing monthly, \
                    epsilon alone updated",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            auto_refresh: Some(ALL_AUTO_REFRESH[0]),
            created: |_| differential_privacy(EPSILON_MIN, USERS_NOISE_MIN),
            update: Some(|_| json!({ "differentialPrivacy": { "epsilon": EPSILON_MAX } })),
            expected: |_| differential_privacy(EPSILON_MAX, USERS_NOISE_MIN),
        },
        ReadCase {
            label: "differential privacy at the upper published bounds, no refresh stated, \
                    the noise parameter alone updated",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            auto_refresh: None,
            created: |_| differential_privacy(EPSILON_MAX, USERS_NOISE_MAX),
            update: Some(|_| {
                json!({ "differentialPrivacy": { "usersNoisePerQuery": USERS_NOISE_MIN } })
            }),
            expected: |_| differential_privacy(EPSILON_MAX, USERS_NOISE_MIN),
        },
        ReadCase {
            label: "differential privacy, an update stating no parameters at all",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[0],
            auto_refresh: Some(ALL_AUTO_REFRESH[1]),
            created: |_| differential_privacy(7, 40),
            update: None,
            expected: |_| differential_privacy(7, 40),
        },
        ReadCase {
            label: "access budget with one parameter at the budget minimum, replaced by the \
                    two the list admits",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            auto_refresh: Some(ALL_AUTO_REFRESH[1]),
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": BUDGET_MIN }]),
                )
            },
            // `BudgetParameterList` admits at most two entries (model shape
            // `BudgetParameterList`, length ..2), so this row carries both.
            update: Some(|_| {
                json!({
                    "accessBudget": {
                        "budgetParameters": [
                            { "type": ALL_ACCESS_BUDGET_TYPES[0], "budget": BUDGET_MAX },
                            { "type": ALL_ACCESS_BUDGET_TYPES[2], "budget": 7 },
                        ]
                    }
                })
            }),
            expected: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([
                        { "type": ALL_ACCESS_BUDGET_TYPES[0], "budget": BUDGET_MAX },
                        { "type": ALL_ACCESS_BUDGET_TYPES[2], "budget": 7 },
                    ]),
                )
            },
        },
        ReadCase {
            label: "access budget with the two parameters the list admits, one of them \
                    updated",
            privacy_budget_type: ALL_PRIVACY_BUDGET_TYPES[1],
            auto_refresh: None,
            created: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([
                        { "type": ALL_ACCESS_BUDGET_TYPES[1], "budget": 250 },
                        { "type": ALL_ACCESS_BUDGET_TYPES[3], "budget": 12 },
                    ]),
                )
            },
            update: Some(|_| {
                json!({
                    "accessBudget": {
                        "budgetParameters": [
                            { "type": ALL_ACCESS_BUDGET_TYPES[1], "budget": 9 },
                        ]
                    }
                })
            }),
            expected: |membership_arn| {
                access_budget(
                    membership_arn,
                    json!([{ "type": ALL_ACCESS_BUDGET_TYPES[1], "budget": 9 }]),
                )
            },
        },
    ]
}

/// RULE: a collaboration-scoped read reports the stored privacy budget template its id
/// names in the collaboration in the path, projected onto the collaboration shape — every
/// member the membership-scoped read reports except the two membership members, plus the
/// account holding the membership it was created under — and it keeps reporting that same
/// record after an update applied through the membership.
#[tokio::test]
async fn a_collaboration_read_reports_the_stored_template_of_that_collaboration() {
    let emulator = Emulator::new();

    for (row, case) in read_cases().into_iter().enumerate() {
        let label = case.label;
        // Each row needs its own collaboration: a collaboration holds one template per
        // budget type.
        let (collaboration_id, membership) =
            collaboration_with_membership(&emulator, &format!("cpbt-read-{row}")).await;
        let membership_id = membership["id"].as_str().expect("membership.id").to_string();
        let membership_arn = membership["arn"].as_str().expect("membership.arn").to_string();

        let mut request = json!({
            "privacyBudgetType": case.privacy_budget_type,
            "parameters": (case.created)(&membership_arn),
        });
        if let Some(auto_refresh) = case.auto_refresh {
            request["autoRefresh"] = json!(auto_refresh);
        }
        let (status, created) = create_template(&emulator, &membership_id, request).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
        );
        let template_id = created["privacyBudgetTemplate"]["id"]
            .as_str()
            .expect("template.id")
            .to_string();

        let (status, body) =
            get_collaboration_template(&emulator, &collaboration_id, &template_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetCollaborationPrivacyBudgetTemplate 200, got {status} \
             with {body}"
        );
        let view = body["collaborationPrivacyBudgetTemplate"].clone();

        // Every member the collaboration shape shares with the stored template is the
        // STORED value, read back through the membership-scoped read.
        let shared = [
            "id",
            "arn",
            "collaborationId",
            "collaborationArn",
            "createTime",
            "updateTime",
            "privacyBudgetType",
            "autoRefresh",
            "parameters",
        ];
        let (status, member_read) = get_template(&emulator, &membership_id, &template_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetPrivacyBudgetTemplate 200, got {status} with {member_read}"
        );
        let stored = member_read["privacyBudgetTemplate"].clone();
        for member in shared {
            assert_eq!(
                view[member], stored[member],
                "case {label:?}: {member} must be the stored {}, got {}",
                stored[member], view[member]
            );
        }

        // The two membership members are not on the collaboration-scoped shape, and the
        // account holding the membership the template was created under is.
        for member in ["membershipId", "membershipArn"] {
            assert!(
                view.get(member).is_none(),
                "case {label:?}: {member} is not a member of the collaboration shape, got {}",
                view[member]
            );
        }
        assert_eq!(
            view["creatorAccountId"].as_str(),
            Some(account_id()),
            "case {label:?}: expected the account holding the membership as creatorAccountId, \
             got {}",
            view["creatorAccountId"]
        );

        // The read is answered from that ONE record, so an update applied through the
        // membership is what the collaboration read reports next.
        let create_time = view["createTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {label:?}: no createTime in {view}"));
        // So that "the update restamped `updateTime`" is observable: every instant this
        // service reports is stated to the millisecond.
        once_the_clock_has_left(create_time).await;

        let mut request = json!({ "privacyBudgetType": case.privacy_budget_type });
        if let Some(parameters) = case.update {
            request["parameters"] = parameters(&membership_arn);
        }
        let (status, updated) =
            update_template(&emulator, &membership_id, &template_id, request).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected UpdatePrivacyBudgetTemplate 200, got {status} with {updated}"
        );

        let (status, body) =
            get_collaboration_template(&emulator, &collaboration_id, &template_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetCollaborationPrivacyBudgetTemplate 200 after the \
             update, got {status} with {body}"
        );
        let after = body["collaborationPrivacyBudgetTemplate"].clone();

        assert_eq!(
            after["parameters"],
            (case.expected)(&membership_arn),
            "case {label:?}: expected parameters {}, got {}",
            (case.expected)(&membership_arn),
            after["parameters"]
        );
        for member in [
            "id",
            "arn",
            "collaborationId",
            "collaborationArn",
            "creatorAccountId",
            "privacyBudgetType",
            "autoRefresh",
            "createTime",
        ] {
            assert_eq!(
                after[member], view[member],
                "case {label:?}: {member} must be left as created ({}), got {}",
                view[member], after[member]
            );
        }
        let update_time = after["updateTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {label:?}: no updateTime in {after}"));
        assert!(
            update_time > create_time,
            "case {label:?}: expected updateTime past the create instant {create_time}, got \
             {update_time}"
        );

        // One record, not two copies: the membership-scoped read serves exactly what the
        // collaboration-scoped one does.
        let (status, member_read) = get_template(&emulator, &membership_id, &template_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetPrivacyBudgetTemplate 200 after the update, got \
             {status} with {member_read}"
        );
        let stored = member_read["privacyBudgetTemplate"].clone();
        for member in shared {
            assert_eq!(
                after[member], stored[member],
                "case {label:?}: {member} must be the stored {}, got {}",
                stored[member], after[member]
            );
        }
    }
}

/// RULE: the read resolves the template in the collaboration the request names, so an
/// identifier that names no template of THAT collaboration — one the store does not hold
/// at all, or one another collaboration holds — is not found through it, and a
/// collaboration the caller is not a party to is refused before any template is looked up.
#[tokio::test]
async fn a_collaboration_read_refuses_a_template_that_collaboration_does_not_hold() {
    let emulator = Emulator::new();

    let (collaboration_id, membership) =
        collaboration_with_membership(&emulator, "cpbt-refuse-here").await;
    let membership_id = membership["id"].as_str().expect("membership.id").to_string();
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
        "setup: expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
    );
    let here = created["privacyBudgetTemplate"].clone();
    let here_id = here["id"].as_str().expect("template.id").to_string();

    let (other_collaboration_id, other_membership) =
        collaboration_with_membership(&emulator, "cpbt-refuse-elsewhere").await;
    let other_membership_id = other_membership["id"]
        .as_str()
        .expect("membership.id")
        .to_string();
    let (status, created) = create_template(
        &emulator,
        &other_membership_id,
        json!({
            "privacyBudgetType": ALL_PRIVACY_BUDGET_TYPES[0],
            "parameters": differential_privacy(11, 70),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected the other collaboration's create to answer 200, got {status} with \
         {created}"
    );
    let elsewhere = created["privacyBudgetTemplate"].clone();
    let elsewhere_id = elsewhere["id"].as_str().expect("template.id").to_string();

    // (row label, the collaboration addressed, the template addressed, the status and the
    // error code the refusal carries).
    let rows: Vec<(&str, &str, &str, u16, &str)> = vec![
        (
            "a template id the store does not hold",
            &collaboration_id,
            ABSENT_UUID,
            404,
            "ResourceNotFoundException",
        ),
        (
            "a template of another collaboration, addressed through this one",
            &collaboration_id,
            &elsewhere_id,
            404,
            "ResourceNotFoundException",
        ),
        (
            "this collaboration's template, addressed through the other collaboration",
            &other_collaboration_id,
            &here_id,
            404,
            "ResourceNotFoundException",
        ),
        (
            "a collaboration the store does not hold",
            ABSENT_UUID,
            &here_id,
            403,
            "AccessDeniedException",
        ),
    ];

    for (case, collaboration, template, expected_status, expected_code) in rows {
        let (status, body) = get_collaboration_template(&emulator, collaboration, template).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code}, got {body}"
        );
        if expected_status == 404 {
            assert_eq!(
                error_message(&body),
                format!(
                    "No privacy budget template found with id {template} for collaboration \
                     {collaboration}."
                ),
                "case {case:?}: the refusal must name the identifiers the request carried, got \
                 {body}"
            );
            assert_eq!(
                body["resourceId"].as_str(),
                Some(template),
                "case {case:?}: the refusal must name the addressed template, got {body}"
            );
            assert_eq!(
                body["resourceType"].as_str(),
                Some("PRIVACY_BUDGET_TEMPLATE"),
                "case {case:?}: expected resourceType PRIVACY_BUDGET_TEMPLATE, got {body}"
            );
        } else {
            assert!(
                !error_message(&body).is_empty(),
                "case {case:?}: the refusal must carry a message, got {body}"
            );
        }
    }

    // The refused reads changed nothing: each template is still served, unchanged, where
    // it lives.
    for (case, collaboration, template, expected) in [
        ("this collaboration", &collaboration_id, &here_id, &here),
        (
            "the other collaboration",
            &other_collaboration_id,
            &elsewhere_id,
            &elsewhere,
        ),
    ] {
        let (status, body) = get_collaboration_template(&emulator, collaboration, template).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stored template to still be served, got {status} with \
             {body}"
        );
        let view = body["collaborationPrivacyBudgetTemplate"].clone();
        for member in ["id", "arn", "createTime", "updateTime", "parameters"] {
            assert_eq!(
                view[member], expected[member],
                "case {case:?}: {member} must still be {}, got {}",
                expected[member], view[member]
            );
        }
    }
}
