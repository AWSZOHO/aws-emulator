// SPDX-License-Identifier: CC0-1.0

//! The privacy budget templates of a COLLABORATION: the same stored templates the
//! membership that created them reads, projected onto the collaboration-scoped shape.
//!
//! A privacy budget template is created under one membership and stored once (the modelled
//! `PrivacyBudgetTemplate`, in `privacy_budget_templates`), but it configures the budget of
//! the COLLABORATION that membership belongs to. A collaboration-scoped read reports that
//! SAME record through `CollaborationPrivacyBudgetTemplate`, which drops the two membership
//! members — the resource is addressed through the collaboration there, not through the
//! membership — and adds the account that created it
//! (`CollaborationPrivacyBudgetTemplate$creatorAccountId`, "the unique identifier of the
//! account that created this collaboration privacy budget template"). That account is read
//! from the membership index ([`CleanRoomsState::membership_owner`]), the one place this
//! service records who holds a membership, so nothing about the projection is stored a
//! second time and a template read through its collaboration cannot drift from the same
//! template read through its membership.
//!
//! The lookup itself is [`CleanRoomsState::privacy_budget_template_in_collaboration`], the
//! one every read of a stored template goes through: the membership-scoped reads resolve
//! the collaboration from the membership in the path first, and a collaboration-scoped read
//! is handed that collaboration by the request, so both reach the same record by the same
//! rule.

use super::*;

use crate::ops::types::{
    CollaborationPrivacyBudgetTemplate, CollaborationPrivacyBudgetTemplateSummary,
    PrivacyBudgetTemplate,
};

/// The one sentence this service states a missing privacy budget template in: the resource
/// class, the identifier that resolved to nothing, and the scope the lookup was taken in
/// (`scope` names the kind of scope, `scope_id` the identifier the request carried for it).
///
/// Shared by every lookup of this resource class, so a membership-scoped and a
/// collaboration-scoped miss differ only in the scope they name rather than being worded
/// two ways. The fixed text is AWS's wording for this refusal class.
pub fn privacy_budget_template_missing_message(
    template_id: &str,
    scope: &str,
    scope_id: &str,
) -> String {
    format!("No privacy budget template found with id {template_id} for {scope} {scope_id}.")
}

/// What a collaboration-scoped privacy-budget-template lookup reports when the identifier
/// names no template of the collaboration in the path.
///
/// The scope is the COLLABORATION the request named: a template belongs to exactly one
/// collaboration, so the refusal names the pair that resolved to nothing rather than
/// claiming the id exists nowhere. Both variable parts are the identifiers the REQUEST
/// carried, verbatim.
pub fn privacy_budget_template_not_found_in_collaboration_message(
    template_id: &str,
    collaboration_id: &str,
) -> String {
    privacy_budget_template_missing_message(template_id, "collaboration", collaboration_id)
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The modelled `CollaborationPrivacyBudgetTemplate` for a stored template: the same
    /// resource projected onto the collaboration-scoped shape, which drops the membership
    /// members and adds the account that created it.
    pub fn collaboration_privacy_budget_template_view(
        &self,
        template: &PrivacyBudgetTemplate,
    ) -> CollaborationPrivacyBudgetTemplate {
        CollaborationPrivacyBudgetTemplate {
            id: template.id.clone(),
            arn: template.arn.clone(),
            collaboration_id: template.collaboration_id.clone(),
            collaboration_arn: template.collaboration_arn.clone(),
            // The member of the collaboration that created the template is the account
            // holding the membership it was created under, which is what the membership
            // index records. A template whose membership is no longer stored is still a
            // template of this account's emulated collaboration, so the one emulated
            // caller is what it reports then — the same fallback the collaboration-scoped
            // view of an analysis template takes
            // ([`Self::collaboration_analysis_template_view`]).
            creator_account_id: match self.membership_owner(&template.membership_id) {
                Some(account_id) => account_id.to_string(),
                None => caller_account_id().to_string(),
            },
            create_time: template.create_time,
            update_time: template.update_time,
            privacy_budget_type: template.privacy_budget_type.clone(),
            auto_refresh: template.auto_refresh.clone(),
            parameters: template.parameters.clone(),
        }
    }

    /// Every privacy budget template of `collaboration_id` in creation order — the order a
    /// listing pages in, so a token handed out by one call resumes at the same row on the
    /// next one.
    ///
    /// The same scope [`Self::privacy_budget_template_in_collaboration`] resolves one
    /// template in, so a listing reports exactly the templates the single reads of that
    /// collaboration serve.
    pub fn privacy_budget_templates_of_collaboration(
        &self,
        collaboration_id: &str,
    ) -> Vec<&PrivacyBudgetTemplate> {
        self.privacy_budget_template_order
            .iter()
            .filter_map(|id| self.privacy_budget_templates.get(id))
            .filter(|template| template.collaboration_id == collaboration_id)
            .collect()
    }

    /// The modelled `CollaborationPrivacyBudgetTemplateSummary` for a stored template — the
    /// same projection as [`Self::collaboration_privacy_budget_template_view`], onto the
    /// summary shape, which carries the template's identity, its creator and its timestamps
    /// without the parameters that configure the budget.
    pub fn collaboration_privacy_budget_template_summary(
        &self,
        template: &PrivacyBudgetTemplate,
    ) -> CollaborationPrivacyBudgetTemplateSummary {
        CollaborationPrivacyBudgetTemplateSummary {
            id: template.id.clone(),
            arn: template.arn.clone(),
            collaboration_id: template.collaboration_id.clone(),
            collaboration_arn: template.collaboration_arn.clone(),
            // Read from the one place this service records who holds a membership, exactly
            // as the full collaboration-scoped view reads it, so a summary cannot report a
            // different creator than the read of the same template.
            creator_account_id: match self.membership_owner(&template.membership_id) {
                Some(account_id) => account_id.to_string(),
                None => caller_account_id().to_string(),
            },
            privacy_budget_type: template.privacy_budget_type.clone(),
            create_time: template.create_time,
            update_time: template.update_time,
        }
    }
}
