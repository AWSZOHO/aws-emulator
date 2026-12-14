// SPDX-License-Identifier: CC0-1.0

//! The fingerprint a preview page token binds its walk to, and the reading of a
//! preview selection it digests: one concern, so one file — and one home, so the
//! two preview operations cannot drift apart over which requests continue one
//! walk. Re-exported, so a handler reaches it under `crate::state::…` exactly
//! like everything else there.

use super::*;

/// The fingerprint a preview page token carries: the operation that issued it
/// and the whole selection it was taken with.
///
/// Bound into the token ([`PageCursor::filter_fingerprint`]) so that resuming a
/// walk with a different account scope, action-type list or criteria — or with
/// the other preview operation's token — is refused instead of answered with a
/// page of a different result set.
///
/// What it digests is the selection as [`previewed_actions`] PERFORMS it: the
/// accounts the rule type and `organizationScope` derive to
/// ([`preview_account_scope`]) as the SET of accounts they cover, the requested
/// action types as the SET the selection tests membership of
/// ([`canonical_membership`] for both), and the criteria as the conditions it
/// applies rather than as the request spells them ([`canonical_criteria`]) —
/// never the raw optional request members. Two spellings of one selection
/// therefore digest to one fingerprint and continue one walk (`criteria` absent,
/// `criteria: {}` and a criterion holding no condition all constrain nothing; a
/// scope carrying no `accountIds` covers the same accounts as no scope at all; a
/// reordered or repeat-carrying action-type, account or condition-value list
/// covers the same accounts, types and comparands, and so do two conditions of
/// one criterion in either order), while a selection that
/// really is different digests differently. The two preview operations are
/// handed the same values they select by, so they cannot disagree about which
/// requests continue one walk, and the normalisation matches every other
/// paginated listing of this service, which digests its optional query member
/// after `unwrap_or_default` and its filter list as the selection it performs
/// ([`canonical_filters`]).
pub fn preview_selection_fingerprint(
    operation: &str,
    scope: &AccountScope,
    recommended_action_types: &[String],
    criteria: &Criteria,
) -> String {
    page_fingerprint(
        operation,
        &(
            scope.canonical(),
            canonical_membership(recommended_action_types),
            canonical_criteria(criteria),
        ),
    )
}

/// `criteria` as the SELECTION it performs, which is what a page token digests:
/// every criterion that constrains nothing spelled the ONE way the selection
/// reads it (absent), every criterion's conditions as the SET of conditions it
/// ANDs ([`canonical_conditions`]) and every condition's values as the SET its
/// comparison reads them by ([`canonical_condition_values`]).
///
/// A criterion the caller left out and a criterion present but holding no
/// condition select identically — [`action_matches_criteria`] requires every
/// condition of a criterion to hold, and a criterion with no condition has
/// nothing to fail — so the two spellings name one selection and digest to one
/// fingerprint. A condition compared without regard to case reads two differently
/// cased values as one comparand, which is the same reading a filter's values are
/// digested under ([`canonical_filter_value`]), so those values are digested
/// case-folded. Nothing else about a condition is normalised: its comparison
/// operator, the tag key a `resourceTag` condition names and the values it really
/// compares are digested as the request names them, so a selection that
/// constrains anything differently is still a different fingerprint — two
/// conditions offering one alternative each stay two conditions beside one
/// condition offering both.
fn canonical_criteria(criteria: &Criteria) -> Criteria {
    let mut canonical = criteria.clone();
    // Destructured exhaustively, so a criterion the model gains has to be read
    // here rather than silently digested as the request spells it.
    let Criteria {
        region,
        resource_arn,
        ebs_volume_type,
        ebs_volume_size_in_gib,
        estimated_monthly_savings,
        resource_tag,
        look_back_period_in_days,
        restart_needed,
    } = &mut canonical;
    for criterion in [region, resource_arn, ebs_volume_type, restart_needed] {
        for condition in criterion.iter_mut().flatten() {
            fold_case_insensitive_values(
                condition.comparison.as_deref(),
                condition.values.as_deref_mut(),
            );
            canonical_condition_values(&mut condition.values, String::cmp);
        }
        canonical_conditions(criterion);
    }
    for condition in resource_tag.iter_mut().flatten() {
        fold_case_insensitive_values(
            condition.comparison.as_deref(),
            condition.values.as_deref_mut(),
        );
        canonical_condition_values(&mut condition.values, String::cmp);
    }
    canonical_conditions(resource_tag);
    for criterion in [ebs_volume_size_in_gib, look_back_period_in_days] {
        for condition in criterion.iter_mut().flatten() {
            canonical_condition_values(&mut condition.values, i32::cmp);
        }
        canonical_conditions(criterion);
    }
    for condition in estimated_monthly_savings.iter_mut().flatten() {
        canonical_condition_values(&mut condition.values, f64::total_cmp);
    }
    canonical_conditions(estimated_monthly_savings);
    canonical
}

/// One criterion's conditions as the SET of conditions the selection ANDs: each
/// distinct condition once, in one order — and a criterion left holding none
/// spelled the way an absent one is.
///
/// [`action_matches_criteria`] requires ALL of a criterion's conditions to hold,
/// so neither the order the request lists them in nor a condition it spells twice
/// can change which actions the selection covers or the order the store serves
/// them in. Each condition is ordered and compared by its own debug rendering —
/// the rendering [`fingerprint`] digests, so two conditions that render alike
/// digest alike — computed once per condition and carried beside it. Conditions
/// are ordered only AFTER each one's values are read as the set they are, so the
/// ordering cannot depend on a value list's spelling either.
fn canonical_conditions<T: std::fmt::Debug>(criterion: &mut Option<Vec<T>>) {
    if let Some(conditions) = criterion.as_mut() {
        let mut keyed: Vec<(String, T)> = conditions
            .drain(..)
            .map(|condition| (format!("{condition:?}"), condition))
            .collect();
        keyed.sort_by(|(left, _), (right, _)| left.cmp(right));
        keyed.dedup_by(|(left, _), (right, _)| left == right);
        conditions.extend(keyed.into_iter().map(|(_, condition)| condition));
    }
    drop_unconstraining(criterion);
}

/// One condition's `values` as the SET its comparison reads them by: every
/// distinct comparand once, in the order `order` puts them in.
///
/// Every comparison this service evaluates reads a condition's values purely by
/// MEMBERSHIP — `contains`, or `any` over the entries ([`string_comparison_holds`],
/// [`numeric_comparison_holds`]) — so the values name a set of alternatives and
/// not a sequence: neither their order nor a value repeated among them changes
/// which actions a walk previews or the order it previews them in. That is the
/// reading every other paginated listing of this service digests a
/// membership-read value list under, so it is taken from the one home of it
/// ([`canonical_value_set`], which [`canonical_membership`] reads a string list
/// by), here over each of the three comparand types a criteria condition carries:
/// strings, whole numbers and savings figures.
fn canonical_condition_values<T: PartialEq>(
    values: &mut Option<Vec<T>>,
    order: impl FnMut(&T, &T) -> std::cmp::Ordering,
) {
    let Some(values) = values.as_mut() else {
        return;
    };
    canonical_value_set(values, order);
}

/// Spell a criterion that holds no condition the way an absent one is spelled.
fn drop_unconstraining<T>(criterion: &mut Option<Vec<T>>) {
    if criterion
        .as_ref()
        .is_some_and(|conditions| conditions.is_empty())
    {
        *criterion = None;
    }
}

/// Case-fold `values` when `comparison` is one of the operators that compares
/// without regard to case ([`string_comparison_holds`], which compares those by
/// `eq_ignore_ascii_case`), so a page token digests the comparand rather than its
/// spelling. Every other operator compares the value as written and leaves it
/// alone.
fn fold_case_insensitive_values(comparison: Option<&str>, values: Option<&mut [String]>) {
    let Some(values) = values else {
        return;
    };
    if !matches!(
        split_comparison(comparison.unwrap_or_default()).0,
        "StringEqualsIgnoreCase" | "StringNotEqualsIgnoreCase"
    ) {
        return;
    }
    for value in values {
        *value = value.to_ascii_lowercase();
    }
}
