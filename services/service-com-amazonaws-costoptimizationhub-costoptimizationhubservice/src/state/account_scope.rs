// SPDX-License-Identifier: CC0-1.0

//! Which accounts a recommendation's figures are calculated over: the
//! `accountScope` a commitment configuration reports.
//!
//! The member takes one of two values its own documentation names
//! (`smithy_query(query="doc", shape="ComputeSavingsPlansConfiguration",
//! member="accountScope")`): recommendations are calculated "including the
//! management account and member accounts" under [`ACCOUNT_SCOPE_PAYER`], and
//! "for individual member accounts only" under [`ACCOUNT_SCOPE_LINKED`]. So the
//! value is decided by the organization role of the account the recommendation
//! BELONGS to: an account that pays for the spend being analysed — one with no
//! organization above it, and the management account of an organization — is
//! that spend's payer, while a member account of an organization another account
//! manages has only its own usage analysed.
//!
//! Resolved where every recommendation reader is served its rows
//! (`ComAmazonawsCostoptimizationhubCostoptimizationhubserviceState::view_over`),
//! so the scope one reader reports cannot be the organization's role and
//! another's the catalog's seed.

use super::*;

/// The `accountScope` of a recommendation calculated over the account that pays
/// an organization's bill together with the member accounts it pays for.
///
/// The model types the member as a plain string, so the two values are named
/// here from the member's documentation rather than read off an enum.
pub const ACCOUNT_SCOPE_PAYER: &str = "PAYER";

/// The `accountScope` of a recommendation calculated for one member account's
/// own usage alone.
pub const ACCOUNT_SCOPE_LINKED: &str = "LINKED";

impl ComAmazonawsCostoptimizationhubCostoptimizationhubserviceState {
    /// The scope the recommendations of `account_id` are calculated over.
    ///
    /// The account pays for the spend its own recommendations are about unless
    /// this store records it as a member of an organization that another
    /// account manages — so the payer's scope where no organization is recorded
    /// at all, and where the account is the recorded management account
    /// ([`Self::is_management_account`]); the linked scope for any other
    /// account of a recorded organization.
    pub fn commitment_account_scope(&self, account_id: &str) -> &'static str {
        match &self.organization_management_account_id {
            None => ACCOUNT_SCOPE_PAYER,
            Some(_) if self.is_management_account(account_id) => ACCOUNT_SCOPE_PAYER,
            Some(_) => ACCOUNT_SCOPE_LINKED,
        }
    }
}

/// `recommendation` as a read served from this store reports it: calculated over
/// `scope`, which both halves of its detail view then report, the configuration
/// a resource has today and the one the recommendation proposes being two views
/// of the same opportunity for the same account.
pub fn in_account_scope(recommendation: StoredRecommendation, scope: &str) -> StoredRecommendation {
    let mut row = recommendation;
    row.account_scope = scope.to_string();
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A member account of this service's data — twelve digits, which is what
    /// the `AccountId` shape's `^[0-9]{12}$` pattern admits, and not the account
    /// the emulator presents.
    const MEMBER: &str = "111122223333";
    const OTHER_MEMBER: &str = "444455556666";

    /// The scope follows the owning account's organization role, over every
    /// state this store records an organization in: none at all, one the
    /// account manages, and one another account manages.
    #[test]
    fn the_scope_follows_the_owning_accounts_organization_role() {
        let caller = caller_account_id().to_string();
        // (case, the management account the store records, the owning account,
        // the scope its recommendations are calculated over)
        let cases = [
            (
                "no organization recorded",
                None,
                caller.clone(),
                ACCOUNT_SCOPE_PAYER,
            ),
            (
                "no organization recorded, another account's row",
                None,
                MEMBER.to_string(),
                ACCOUNT_SCOPE_PAYER,
            ),
            (
                "the caller manages the organization",
                Some(caller.clone()),
                caller.clone(),
                ACCOUNT_SCOPE_PAYER,
            ),
            (
                "a member of the organization the caller manages",
                Some(caller.clone()),
                MEMBER.to_string(),
                ACCOUNT_SCOPE_LINKED,
            ),
            (
                "the caller is a member of an organization it does not manage",
                Some(MEMBER.to_string()),
                caller.clone(),
                ACCOUNT_SCOPE_LINKED,
            ),
            (
                "another member of that organization",
                Some(MEMBER.to_string()),
                OTHER_MEMBER.to_string(),
                ACCOUNT_SCOPE_LINKED,
            ),
            (
                "the account that manages it",
                Some(MEMBER.to_string()),
                MEMBER.to_string(),
                ACCOUNT_SCOPE_PAYER,
            ),
        ];

        for (case, management, owner, expected) in cases {
            let state = ComAmazonawsCostoptimizationhubCostoptimizationhubserviceState {
                organization_management_account_id: management,
                ..Default::default()
            };
            let actual = state.commitment_account_scope(&owner);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the scope of {owner} to be {expected}, got {actual}"
            );
        }
    }

    /// The scope a read resolves reaches the modelled configuration of BOTH
    /// halves of the detail view, and nothing but one of the two documented
    /// values ever does.
    #[test]
    fn both_halves_of_a_commitment_detail_report_the_resolved_scope() {
        let state = ComAmazonawsCostoptimizationhubCostoptimizationhubserviceState::default();
        let commitment_rows: Vec<StoredRecommendation> = state
            .recommendation_order
            .iter()
            .filter_map(|id| state.recommendations.get(id))
            .filter(|row| {
                matches!(
                    row.recommended_resource_config,
                    ResourceConfig::ComputeSavingsPlans { .. }
                )
            })
            .cloned()
            .collect();
        assert!(
            !commitment_rows.is_empty(),
            "case setup: expected the catalog to hold a commitment-purchase row"
        );

        for scope in [ACCOUNT_SCOPE_PAYER, ACCOUNT_SCOPE_LINKED] {
            for row in &commitment_rows {
                let row = in_account_scope(row.clone(), scope);
                for (half, details) in [
                    ("current", row.current_resource_details()),
                    ("recommended", row.recommended_resource_details()),
                ] {
                    let ResourceDetails::computeSavingsPlans(plan) = details else {
                        panic!(
                            "case {scope} {half} {}: expected a Savings Plans detail",
                            row.recommendation_id
                        );
                    };
                    let reported = plan
                        .configuration
                        .and_then(|configuration| configuration.account_scope);
                    assert_eq!(
                        reported.as_deref(),
                        Some(scope),
                        "case {scope} {half} {}: expected the resolved scope, got {reported:?}",
                        row.recommendation_id
                    );
                }
            }
        }
    }
}
