// SPDX-License-Identifier: CC0-1.0

//! The INPUT RULES the spend queries hold a request to — the cross-member rules
//! `DescribeBudgetSpend` and `DescribeBudgetSpendForPrincipal` document, which no Smithy
//! constraint trait can express, so no boundary walk can enforce them.
//!
//! Each rule ties one member of a request to another, or to the budget the request names:
//!
//! * the ID of the principal a per-principal read asks about has to be of the form the
//!   `Type` beside it implies — "the value depends on the principal type: for an Identity
//!   Center user, specify the user ID; for an IAM principal, specify the ARN of the IAM root
//!   user, IAM user or role, or the STS assumed-role or federated-user ARN"
//!   (`SpendPrincipal$Id`) — [`spend_principal_violation`];
//! * the grouping a per-budget read asks for has to be the dimension the budget itself
//!   attributes spend by — "the key must be the same value as the budget's
//!   `SpendAttributions`" (`GroupDefinition$Key`) — [`group_by_violation`].
//!
//! Both are client errors in the shape the operations model for an invalid input value, and
//! each is judged before anything is reported: a request outside a rule is refused rather
//! than served an answer to a question it did not ask.

use crate::ops::types::{Budget, GroupDefinition, SpendPrincipal};

/// `SpendPrincipalType$IDENTITY_CENTER_USER` — the kind of principal an IAM Identity Center
/// user is, named by its user ID.
pub const SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER: &str = "IDENTITY_CENTER_USER";

/// `SpendPrincipalType$IAM_PRINCIPAL` — the kind of principal an IAM user or role is, named
/// by an ARN.
pub const SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL: &str = "IAM_PRINCIPAL";

/// The IDENTITY CENTER branch of `SpendPrincipalInputId`'s modelled `@pattern`
/// (`smithy_query(query="shape",shape="SpendPrincipalInputId")`), pinned to the whole value.
///
/// That pattern is one alternation of exactly two branches, one per kind of principal the
/// member can name, and this is the branch an Identity Center user ID takes: the UUID form,
/// optionally prefixed with the identity store's own segment.
pub const IDENTITY_CENTER_USER_ID_PATTERN: &str = r"^([0-9a-f]{10}-)?[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$";

/// The IAM branch of that same pattern, pinned the same way: the ARN of the account's root
/// user, of an IAM user or role, or of an STS assumed role or federated user.
pub const IAM_PRINCIPAL_ID_PATTERN: &str = r"^arn:aws(-[a-z]+)*:(iam::[0-9]{12}:(root|(role|user)/([\x21-\x7E]{1,510}/)?[A-Za-z0-9+=,.@_-]{1,64})|sts::[0-9]{12}:(assumed-role/[A-Za-z0-9+=,.@_-]{1,64}/[A-Za-z0-9+=,.@_-]{2,64}|federated-user/[A-Za-z0-9+=,.@_-]{2,32}))$";

/// The form a `SpendPrincipal$Id` has to take for the `SpendPrincipalType` beside it, as the
/// branch of the member's own `@pattern` that names it.
///
/// `None` for a type the model does not declare (`SPEND_PRINCIPAL_TYPE_VALUES`, generated
/// from it): nothing is known about the form such a value implies, and a value outside an
/// enum's catalog is refused as the request-validation failure it is, before this rule is
/// ever asked.
pub fn spend_principal_id_pattern(principal_type: &str) -> Option<&'static str> {
    match principal_type {
        SPEND_PRINCIPAL_TYPE_IDENTITY_CENTER_USER => Some(IDENTITY_CENTER_USER_ID_PATTERN),
        SPEND_PRINCIPAL_TYPE_IAM_PRINCIPAL => Some(IAM_PRINCIPAL_ID_PATTERN),
        _ => None,
    }
}

/// The sentence refusing a principal whose ID is not of the form its `Type` implies — an ARN
/// offered as an Identity Center user ID, or a user ID offered as an IAM principal.
///
/// Wholly fixed text: both members are in the request the caller is holding, and
/// `SpendPrincipal$Id` is `@sensitive`, so neither the ID nor the form expected of it is
/// echoed back.
pub const SPEND_PRINCIPAL_ID_TYPE_REFUSAL: &str = "Principal id does not fit its type.";

/// The refusal a `SpendPrincipal` whose `Id` does not fit its `Type` takes, or `None` when
/// the pair agrees.
///
/// The form each type implies is the branch of the member's own modelled `@pattern` that
/// names it ([`spend_principal_id_pattern`]), matched with the engine every request of this
/// tree is held to a `@pattern` by
/// ([`::service_common::unapplied_patterns::modelled_pattern_admits`]) rather than by a
/// hand-rolled restatement of the expression. The pattern as a WHOLE is enforced upstream at
/// request validation — what cannot be expressed there, and so is asked here, is which of its
/// two branches the value has to take.
///
/// Each branch is a MODEL CONSTANT compiled once and held, never anything a caller wrote, and
/// neither uses look-around, so both are decided by the same linear-time engine the request
/// boundary validates a `@pattern` with.
pub fn spend_principal_violation(principal: &SpendPrincipal) -> Option<&'static str> {
    let pattern = spend_principal_id_pattern(&principal.r#type)?;
    (!::service_common::unapplied_patterns::modelled_pattern_admits(pattern, &principal.id))
        .then_some(SPEND_PRINCIPAL_ID_TYPE_REFUSAL)
}

/// `BudgetLimitDimensionType$DIMENSION` — "the type of the group. The only valid value is
/// `DIMENSION`" (`GroupDefinition$Type`), which is the same single-member catalog
/// `BudgetLimitDimension$Type` is drawn from.
pub const GROUP_DEFINITION_TYPE_DIMENSION: &str = "DIMENSION";

/// The kind of principal `budget` attributes its spend to — "the kind of principal whose
/// spend counts toward the budget. You can specify exactly one value"
/// (`Budget$SpendAttributions`), so the one entry of that list is the budget's key.
///
/// `None` for a budget that attributes its spend to no kind of principal: such a budget
/// measures its spend as a whole and has no per-principal dimension to group by.
pub fn spend_attribution_key(budget: &Budget) -> Option<&str> {
    budget
        .spend_attributions
        .as_deref()
        .unwrap_or_default()
        .first()
        .map(String::as_str)
}

/// The refusal a `GroupBy` that is not the budget's own dimension takes, or `None` when every
/// entry it carries is.
///
/// "To get one row for each principal, specify one `DIMENSION` entry whose key is the
/// budget's `SpendAttributions` value" (`DescribeBudgetSpendRequest$GroupBy`), and the same
/// sentence on the entry itself: "the type of the group. The only valid value is `DIMENSION`"
/// and "the key to group by. The key must be the same value as the budget's
/// `SpendAttributions`" (`GroupDefinition`). The values of a grouping key are the principals
/// the budget has attributed spend to, so a grouping keyed by anything else names values the
/// budget holds no spend under at all — which is why it is refused rather than answered with
/// rows of some other grouping.
///
/// The rule is judged over the grouping the request NAMED: a request that names none is
/// grouped by the budget's own dimension ([`super::group_definitions`]), which satisfies it by
/// construction. A request that names one is held to it entry by entry, so neither entry of a
/// two-entry `GroupBy` escapes it.
///
/// The sentence names the budget's OWN key, read from this service's state
/// ([`spend_attribution_key`]) — the one key a grouping of that budget may carry — and
/// nothing of the grouping the request asked for. A budget that attributes its spend to no
/// kind of principal has no such key, so for it the sentence states the requirement and names
/// none.
pub fn group_by_violation(budget: &Budget, group_by: Option<&[GroupDefinition]>) -> Option<String> {
    let grouping = group_by.filter(|named| !named.is_empty())?;
    let attributed_to = spend_attribution_key(budget);
    let groups_by_attribution = |group: &GroupDefinition| {
        group.r#type == GROUP_DEFINITION_TYPE_DIMENSION
            && attributed_to.is_some_and(|attribution| attribution == group.key)
    };
    if grouping.iter().all(groups_by_attribution) {
        return None;
    }
    Some(match attributed_to {
        Some(attribution) => format!(
            "GroupBy must be DIMENSION on the budget's SpendAttributions key, {attribution}."
        ),
        None => "GroupBy must be DIMENSION on the budget's SpendAttributions key.".to_string(),
    })
}
