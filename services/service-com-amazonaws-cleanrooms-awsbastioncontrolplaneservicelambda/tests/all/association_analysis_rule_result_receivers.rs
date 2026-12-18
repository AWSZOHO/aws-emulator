// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESULT RECEIVERS a collaboration analysis rule configures.
//!
//! The rule under test: `allowedResultReceivers` is "the list of collaboration members who
//! are allowed to receive results of queries run with this configured table", and the
//! member is optional — a policy that leaves it out configures no receiver list of its own,
//! while one that carries an EMPTY list states that no member may receive results, which is
//! not a collaboration analysis rule the service accepts. Such a policy is refused with the
//! modelled 400 `ValidationException` and nothing is stored, on
//! `CreateConfiguredTableAssociationAnalysisRule` and
//! `UpdateConfiguredTableAssociationAnalysisRule` alike; a policy that names at least one
//! receiver, and one that leaves the member out, are accepted.
//!
//! The rows vary what the rule generalises over: every
//! `ConfiguredTableAssociationAnalysisRuleType` in the model's catalog (so every member of
//! the policy union, each of which carries the same member), and for the accepted shapes the
//! member absent and the member naming one receiver and two. Every request goes over the
//! wire through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{account_id, error_code, error_message, Emulator};
use super::configured_table_association_analysis_rules::{
    association, association_policy, ALL_RULE_TYPES,
};

/// An account id that is not the caller's, twelve digits as `AccountId` declares.
const OTHER_RESULT_RECEIVER: &str = "210987654321";

/// The sentence the service refuses a receiver-less collaboration analysis rule with: the
/// whole of it is fixed text, with nothing of the request interpolated.
const NO_RESULT_RECEIVER_MESSAGE: &str =
    "You must specify at least one result receiver in the collaboration analysis rule.";

/// Assert that `body` is the modelled refusal of a policy that names no result receiver.
fn assert_refusal(label: &str, status: u16, error_type: &str, body: &Value) {
    assert_eq!(
        status, 400,
        "case {label:?}: a policy whose allowedResultReceivers is empty is refused, got \
         {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {label:?}: expected a ValidationException, got {body}"
    );
    assert!(
        error_type.contains("ValidationException"),
        "case {label:?}: expected x-amzn-errortype to name ValidationException, got \
         {error_type:?}"
    );
    assert_eq!(
        error_message(body),
        NO_RESULT_RECEIVER_MESSAGE,
        "case {label:?}: expected the result-receiver sentence, got {body}"
    );
}

#[tokio::test]
async fn creating_a_collaboration_analysis_rule_with_no_result_receiver_is_refused() {
    for (row, rule_type) in ALL_RULE_TYPES.iter().enumerate() {
        let label = format!("analysisRuleType={rule_type}");
        let emulator = Emulator::new();
        let stored = association(&emulator, &format!("norecvcreate{row}")).await;

        let (status, error_type, created) = emulator
            .call_with_error_type(
                "POST",
                &format!(
                    "/memberships/{}/configuredTableAssociations/{}/analysisRule",
                    stored.membership_id, stored.id
                ),
                Some(json!({
                    "analysisRuleType": rule_type,
                    "analysisRulePolicy": association_policy(rule_type, Some(&[]), None),
                })),
            )
            .await;
        assert_refusal(&label, status, &error_type, &created);

        // A refused create mints nothing: the association holds no rule of that type, and
        // reports none at all.
        let (status, read) = emulator
            .get_association_analysis_rule(&stored.membership_id, &stored.id, rule_type)
            .await;
        assert_eq!(
            status, 404,
            "case {label:?}: a refused create leaves no rule to read, got {status} with {read}"
        );
        let (status, association_read) = emulator
            .read_association(&stored.membership_id, &stored.id)
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetConfiguredTableAssociation 200, got {status} with \
             {association_read}"
        );
        assert_eq!(
            association_read["configuredTableAssociation"]["analysisRuleTypes"],
            json!([]),
            "case {label:?}: a refused create leaves analysisRuleTypes empty, got \
             {association_read}"
        );
    }
}

#[tokio::test]
async fn updating_a_collaboration_analysis_rule_to_no_result_receiver_is_refused() {
    for (row, rule_type) in ALL_RULE_TYPES.iter().enumerate() {
        let label = format!("analysisRuleType={rule_type}");
        let emulator = Emulator::new();
        let stored = association(&emulator, &format!("norecvupdate{row}")).await;

        // The rule the update would replace names two receivers, so the refusal is about
        // the policy the request carried and the stored one is what a later read serves.
        let before = association_policy(
            rule_type,
            Some(&[OTHER_RESULT_RECEIVER, account_id()]),
            None,
        );
        let (status, created) = emulator
            .create_association_analysis_rule(
                &stored.membership_id,
                &stored.id,
                rule_type,
                before.clone(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateConfiguredTableAssociationAnalysisRule must succeed to set \
             up the row, got {status} with {created}"
        );

        let (status, error_type, updated) = emulator
            .call_with_error_type(
                "PATCH",
                &format!(
                    "/memberships/{}/configuredTableAssociations/{}/analysisRule/{rule_type}",
                    stored.membership_id, stored.id
                ),
                Some(json!({
                    "analysisRulePolicy": association_policy(rule_type, Some(&[]), None),
                })),
            )
            .await;
        assert_refusal(&label, status, &error_type, &updated);

        // A refused update writes nothing: the read still serves the stored policy.
        let (status, read) = emulator
            .get_association_analysis_rule(&stored.membership_id, &stored.id, rule_type)
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetConfiguredTableAssociationAnalysisRule 200, got \
             {status} with {read}"
        );
        assert_eq!(
            read["analysisRule"]["policy"], before,
            "case {label:?}: a refused update must leave the stored policy alone, got {read}"
        );
    }
}

#[tokio::test]
async fn a_policy_that_names_a_result_receiver_or_none_at_all_is_accepted() {
    // The shapes a policy may take beside the empty list: the member left out, one
    // receiver, and two.
    let shapes: [(&str, Option<Vec<&str>>); 3] = [
        ("the member left out", None),
        ("one result receiver", Some(vec![OTHER_RESULT_RECEIVER])),
        (
            "two result receivers",
            Some(vec![OTHER_RESULT_RECEIVER, account_id()]),
        ),
    ];
    for (row, rule_type) in ALL_RULE_TYPES.iter().enumerate() {
        for (shape, (shape_label, receivers)) in shapes.iter().enumerate() {
            let label = format!("analysisRuleType={rule_type}, {shape_label}");
            let emulator = Emulator::new();
            let stored = association(&emulator, &format!("recv{row}{shape}")).await;
            let policy = association_policy(rule_type, receivers.as_deref(), None);

            let (status, created) = emulator
                .create_association_analysis_rule(
                    &stored.membership_id,
                    &stored.id,
                    rule_type,
                    policy.clone(),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected CreateConfiguredTableAssociationAnalysisRule 200, got \
                 {status} with {created}"
            );
            assert_eq!(
                created["analysisRule"]["policy"], policy,
                "case {label:?}: the create must persist the policy it carried, got {created}"
            );

            let (status, read) = emulator
                .get_association_analysis_rule(&stored.membership_id, &stored.id, rule_type)
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected GetConfiguredTableAssociationAnalysisRule 200, got \
                 {status} with {read}"
            );
            assert_eq!(
                read["analysisRule"]["policy"], policy,
                "case {label:?}: the read must report the stored policy, got {read}"
            );
        }
    }
}
