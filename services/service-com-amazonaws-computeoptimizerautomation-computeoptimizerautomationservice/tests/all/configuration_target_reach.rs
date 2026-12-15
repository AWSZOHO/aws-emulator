// SPDX-License-Identifier: CC0-1.0

//! BOTH halves of one `PutOrganizationEnrollmentConfiguration` reach the SAME
//! accounts.
//!
//! RULE: a configuration's target reaches an account when that account IS the
//! target, or when the organization places it at or under the target (an OU or
//! the organization root), and it never reaches the organization's management
//! account — one predicate, which both halves of the put's documented sentence
//! resolve: the half that "enables Automation for affected member accounts that
//! have opted in to Compute Optimizer"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`)
//! and the half by which the configuration "take[s] precedence over settings
//! made by `AssociateAccounts` and `DisassociateAccounts`" (same doc), dropping
//! the mode such a setting wrote on each account the target reaches so that
//! deleting the configuration later leaves it with none — "earlier account
//! associations aren't restored"
//! (`smithy_query(query="doc",shape="DeleteOrganizationEnrollmentConfiguration")`).
//!
//! The two halves walk DIFFERENT key sets — the organization's member accounts
//! for the enabling half, the accounts this service holds a setting for for the
//! other — so the accounts each of them writes is the reach of the target
//! intersected with its own key set. Every row below asserts both intersections
//! against ONE expected reach, which is what the predicate being asked once
//! guarantees; the row targeting an account the organization does not hold is
//! where the key sets come apart, the setting of that account being dropped
//! while no member account is enabled.
//!
//! The rows span what the rule generalises over: an account target and both
//! `OrganizationTargetType` node targets (an OU, an OU nested in it, a sibling OU
//! and the organization root), both `OrganizationRuleMode` values, a target one
//! and two levels above an account, an account beside the reached subtree, and
//! an account target the organization does not hold at all.
//!
//! Each account starts from a state in which EITHER half's write would show: not
//! yet enabled, carrying the reason that explains it, and carrying an
//! organization rule mode of its own. The organization itself is a PRECONDITION
//! written where the Organizations control plane writes it (the suite
//! [`crate::organization_configuration_enables_automation`] owns that fixture),
//! because the Organizations operations that place an account under a node are
//! not implemented yet; everything the rule is asserted on goes over this
//! service's own wire.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use super::account_association::{seed_enrollment, stored_enrollment};
use super::automation_rule_lifecycle::{call_ok, member, string_member};
use super::organization_configuration_enables_automation::{
    account_target, emulator_with_an_organization, listed_account, organizational_unit_target, put,
    Organization, ANY_ALLOWED, ENABLED_STATUS, MANAGEMENT_STATUS_REASON, MEMBERS, NONE_ALLOWED,
    NOT_ENABLED_STATUS, OUTSIDE_THE_ORGANIZATION, UNDER_INNER, UNDER_OUTER, UNDER_ROOT,
    UNDER_SIBLING,
};

/// The one `OrganizationEnrollmentConfigurationType` the model declares
/// (`smithy_query(query="shape",shape="OrganizationEnrollmentConfigurationType")`).
const CONFIGURATION_TYPE: &str = "OrganizationRuleMode";

/// The `OrganizationRuleModeSourceType` values this suite reads, from
/// `smithy_query(query="shape",shape="OrganizationRuleModeSourceType")`:
/// `Applied` for the mode the configuration on the account itself supplies,
/// `Inherited` for one a node above it supplies, `Direct` for one set on the
/// account itself — what an association writes and what the put's other half
/// drops — and `Default` for an account nothing has set a mode for.
const SOURCE_APPLIED: &str = "Applied";
const SOURCE_INHERITED: &str = "Inherited";
const SOURCE_DIRECT: &str = "Direct";
const SOURCE_DEFAULT: &str = "Default";

/// The `statusReason` each account's seeded enrollment carries, so that the
/// enabling half's write to it is observable: enabling Automation for an account
/// drops the reason that explained the status it was in.
const SEEDED_STATUS_REASON: &str = "awaiting Automation";

/// The accounts this service holds a setting for when a case's put runs — the
/// key set the rule-mode half walks: every member account of the fixture's
/// organization plus one account the organization does not hold.
const ENROLLED: [&str; 5] = [
    UNDER_OUTER,
    UNDER_INNER,
    UNDER_SIBLING,
    UNDER_ROOT,
    OUTSIDE_THE_ORGANIZATION,
];

/// The id the `OrganizationTarget` of a case names, whichever of the union's two
/// members it is (`smithy_query(query="shape",shape="OrganizationTarget")`).
fn target_id(target: &Value) -> &str {
    target
        .get("accountId")
        .or_else(|| target.get("organizationalUnitId"))
        .and_then(Value::as_str)
        .expect("every case names an account or a node as its target")
}

/// One row: the case name, how the put names its target in the fixture's
/// organization, the organization rule mode it stores, and the accounts that
/// target REACHES.
type Row = (
    &'static str,
    fn(&Organization) -> Value,
    &'static str,
    &'static [&'static str],
);

/// Both halves of one put write to exactly the accounts its target reaches, each
/// over its own key set: the member accounts the target reaches are enabled, the
/// accounts this service holds a setting for that the target reaches lose that
/// setting, and the accounts the target does not reach keep both the status they
/// were in and the mode they carried — the management account included.
#[tokio::test]
async fn both_halves_of_a_put_write_to_the_accounts_its_target_reaches() {
    // (case, how the target is named, the mode, the accounts it reaches)
    let rows: Vec<Row> = vec![
        (
            "an-organizational-unit",
            |organization| organizational_unit_target(&organization.outer),
            ANY_ALLOWED,
            &[UNDER_OUTER, UNDER_INNER],
        ),
        (
            "a-nested-organizational-unit",
            |organization| organizational_unit_target(&organization.inner),
            NONE_ALLOWED,
            &[UNDER_INNER],
        ),
        (
            "a-sibling-organizational-unit",
            |organization| organizational_unit_target(&organization.sibling),
            ANY_ALLOWED,
            &[UNDER_SIBLING],
        ),
        (
            "the-organization-root",
            |organization| organizational_unit_target(&organization.root),
            NONE_ALLOWED,
            &MEMBERS,
        ),
        (
            "a-member-account",
            |_| account_target(UNDER_INNER),
            ANY_ALLOWED,
            &[UNDER_INNER],
        ),
        (
            // The target names an account the organization does not hold: it
            // reaches that account as the target itself, so the setting the
            // account carries is dropped, while the enabling half — which walks
            // the organization's member accounts — enables nobody.
            "an-account-outside-the-organization",
            |_| account_target(OUTSIDE_THE_ORGANIZATION),
            ANY_ALLOWED,
            &[OUTSIDE_THE_ORGANIZATION],
        ),
    ];

    for (case, target_of, mode, reached) in rows {
        // One fresh store per case, so each is judged on the state its own calls
        // put there.
        let (router, engine, organization) = emulator_with_an_organization();
        let management = state::caller_account_id();
        for account_id in ENROLLED {
            seed_enrollment(
                &engine,
                account_id,
                NOT_ENABLED_STATUS,
                Some(SEEDED_STATUS_REASON),
                Some(ANY_ALLOWED),
            );
        }
        // The management account carries both too, so that either half reaching
        // it would show.
        seed_enrollment(
            &engine,
            &management,
            ENABLED_STATUS,
            Some(MANAGEMENT_STATUS_REASON),
            Some(ANY_ALLOWED),
        );

        let target = target_of(&organization);
        put(&router, &target, mode, case).await;

        for account_id in ENROLLED {
            let is_reached = reached.contains(&account_id);
            let is_member = MEMBERS.contains(&account_id);
            let listed = listed_account(&router, account_id, case)
                .await
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {account_id} has a stored enrollment, so it is listed")
                });

            // The enabling half: a member account the target reaches is
            // enabled, and nothing else is.
            let enabled = is_reached && is_member;
            let expected_status = if enabled {
                ENABLED_STATUS
            } else {
                NOT_ENABLED_STATUS
            };
            assert_eq!(
                string_member(&listed, "status"),
                expected_status,
                "case {case:?}: expected {account_id} (reached: {is_reached}, member account: \
                 {is_member}) to report status {expected_status}, got {listed}"
            );
            let expected_reason = if enabled {
                None
            } else {
                Some(SEEDED_STATUS_REASON)
            };
            assert_eq!(
                listed.get("statusReason").and_then(Value::as_str),
                expected_reason,
                "case {case:?}: expected {account_id} to report statusReason \
                 {expected_reason:?}, got {listed}"
            );

            // The rule-mode half: an account the target reaches loses the mode
            // it carried, whether or not the organization holds it as a member
            // account, and an account the target does not reach keeps it.
            let stored = stored_enrollment(&engine, account_id);
            let expected_mode = if is_reached { None } else { Some(ANY_ALLOWED) };
            assert_eq!(
                stored.organization_rule_mode.as_deref(),
                expected_mode,
                "case {case:?}: expected {account_id} (reached: {is_reached}) to carry the \
                 organization rule mode {expected_mode:?} of its own, got {stored:?}"
            );

            // While the configuration stands, every account it reaches reports
            // the configuration's mode, from the target it is stored on; an
            // account it does not reach reports the mode set on the account
            // itself.
            let source = member(&listed, "organizationRuleModeSource");
            let configured_target = target_id(&target);
            let names_the_account = configured_target == account_id;
            let (expected_effective_mode, expected_source, expected_source_target) =
                match (is_reached, names_the_account) {
                    (true, true) => (mode, SOURCE_APPLIED, Some(configured_target)),
                    (true, false) => (mode, SOURCE_INHERITED, Some(configured_target)),
                    (false, _) => (ANY_ALLOWED, SOURCE_DIRECT, None),
                };
            assert_eq!(
                string_member(&listed, "organizationRuleMode"),
                expected_effective_mode,
                "case {case:?}: expected {account_id} to report the effective organization rule \
                 mode {expected_effective_mode}, got {listed}"
            );
            assert_eq!(
                string_member(source, "sourceType"),
                expected_source,
                "case {case:?}: expected {account_id}'s effective mode to come from \
                 {expected_source}, got {listed}"
            );
            assert_eq!(
                source.get("sourceTargetId").and_then(Value::as_str),
                expected_source_target,
                "case {case:?}: expected sourceTargetId {expected_source_target:?} for \
                 {account_id}, got {listed}"
            );
        }

        // Neither half reaches the management account: "Organization enrollment
        // configurations can't be created for the management account", and an
        // account reached through an OU or the organization root is not the
        // management account either — so its status, the reason explaining it
        // and the mode it carries are all left where they were.
        let listed_management = listed_account(&router, &management, case)
            .await
            .expect("the calling account has a stored enrollment, so it is listed");
        assert_eq!(
            string_member(&listed_management, "status"),
            ENABLED_STATUS,
            "case {case:?}: the management account's status is untouched, got {listed_management}"
        );
        assert_eq!(
            listed_management.get("statusReason").and_then(Value::as_str),
            Some(MANAGEMENT_STATUS_REASON),
            "case {case:?}: the enabling half never reaches the management account, so the reason \
             explaining its status stays, got {listed_management}"
        );
        assert_eq!(
            stored_enrollment(&engine, &management)
                .organization_rule_mode
                .as_deref(),
            Some(ANY_ALLOWED),
            "case {case:?}: the rule-mode half never reaches the management account, so the mode \
             set on it stays"
        );

        // With the configuration gone, what each account reports is what the
        // rule-mode half left it: an account the target reached has no mode of
        // its own — "earlier account associations aren't restored" — while one
        // it did not reach still carries the mode set on it.
        call_ok(
            &router,
            "DeleteOrganizationEnrollmentConfiguration",
            &json!({"target": target, "configurationTypes": [CONFIGURATION_TYPE]}),
            case,
        )
        .await;
        for account_id in ENROLLED {
            let is_reached = reached.contains(&account_id);
            let listed = listed_account(&router, account_id, case)
                .await
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {account_id} stays listed after the delete")
                });
            let (expected_mode, expected_source) = if is_reached {
                (NONE_ALLOWED, SOURCE_DEFAULT)
            } else {
                (ANY_ALLOWED, SOURCE_DIRECT)
            };
            assert_eq!(
                string_member(&listed, "organizationRuleMode"),
                expected_mode,
                "case {case:?}: expected {account_id} (reached: {is_reached}) to report \
                 {expected_mode} once the configuration is gone, got {listed}"
            );
            assert_eq!(
                string_member(member(&listed, "organizationRuleModeSource"), "sourceType"),
                expected_source,
                "case {case:?}: expected {account_id}'s mode to come from {expected_source} once \
                 the configuration is gone, got {listed}"
            );
        }
    }
}
