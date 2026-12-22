// SPDX-License-Identifier: CC0-1.0

//! The bounds the model puts on a gateway rule's FALLBACK configuration, and the
//! refusal a rule outside them earns.
//!
//! A rule's `actions` carry a route, and a route carries the fallback the gateway
//! takes when its target fails. The model bounds three of that configuration's lists:
//! `FallbackTriggers$errors` is `@length(1..3)` — there are exactly three
//! `FallbackError` values, so a longer list names one twice —
//! `FallbackTriggers$statusCodes` is `@length(1..10)` and `Fallback$targetFallback`
//! is `@length(1..2)` (`smithy_query(query="shape",shape="Fallback,FallbackTriggers")`).
//!
//! Each of those sits on a member nested inside a union inside a list, which the
//! framework's constraint walk does not descend into, so the handler refuses a rule
//! outside them. One reading for both operations that write a rule's actions
//! (`CreateGatewayRule`, `UpdateGatewayRule`), so neither can store a fallback the
//! other refuses — and every read of the rule reports the same shape, so an
//! out-of-range list could not be rendered back either.

use crate::ops::types::{
    Action, Fallback, FallbackTriggers, RouteToTargetAction, ValidationException,
};

use super::field_validation_failed;

/// The member a rule's actions arrive under, as a refusal of one names it.
pub const RULE_ACTIONS_MEMBER: &str = "actions";

/// How many errors one `triggerOn` names at most: `FallbackTriggers$errors` is
/// `@length(1..3)`.
pub const MAX_FALLBACK_ERRORS: usize = 3;

/// How many status codes one `triggerOn` names at most:
/// `FallbackTriggers$statusCodes` is `@length(1..10)`.
pub const MAX_FALLBACK_STATUS_CODES: usize = 10;

/// How many fallback targets one `fallback` names at most:
/// `Fallback$targetFallback` is `@length(1..2)`.
pub const MAX_FALLBACK_TARGETS: usize = 2;

/// The shortest each of those lists may be: every one of the three is `@length(1..)`,
/// so a list the caller carried but left empty names nothing to act on.
const MIN_FALLBACK_LIST: usize = 1;

/// The modelled refusal `actions` earns, or `None` when every fallback they carry is
/// inside the model's own bounds.
///
/// The sentence names the member path that failed, the bound it broke and the count
/// the request carried, so a caller sees which list to shorten.
pub fn refusal_for_rule_actions(actions: &[Action]) -> Option<ValidationException> {
    for action in actions {
        let Action::routeToTarget(route) = action else {
            continue;
        };
        let fallbacks: Vec<&Fallback> = match route {
            RouteToTargetAction::staticRoute(static_route) => {
                static_route.fallback.iter().collect()
            }
            RouteToTargetAction::weightedRoute(weighted) => weighted
                .traffic_split
                .iter()
                .filter_map(|entry| entry.fallback.as_ref())
                .collect(),
        };
        for fallback in fallbacks {
            if let Some(refusal) = refusal_for_fallback(fallback) {
                return Some(refusal);
            }
        }
    }
    None
}

/// The modelled refusal ONE fallback configuration earns: its own trigger lists, the
/// number of fallback targets it names, and each of those targets' own triggers.
fn refusal_for_fallback(fallback: &Fallback) -> Option<ValidationException> {
    if let Some(triggers) = fallback.trigger_on.as_ref() {
        if let Some(refusal) = refusal_for_triggers("fallback.triggerOn", triggers) {
            return Some(refusal);
        }
    }
    if let Some(refusal) = refusal_for_count(
        "fallback.targetFallback",
        fallback.target_fallback.len(),
        MAX_FALLBACK_TARGETS,
    ) {
        return Some(refusal);
    }
    for target in &fallback.target_fallback {
        if let Some(triggers) = target.trigger_on.as_ref() {
            if let Some(refusal) =
                refusal_for_triggers("fallback.targetFallback.triggerOn", triggers)
            {
                return Some(refusal);
            }
        }
    }
    None
}

/// The modelled refusal ONE `triggerOn` earns: a list of errors or of status codes
/// outside the bound the model puts on it.
fn refusal_for_triggers(path: &str, triggers: &FallbackTriggers) -> Option<ValidationException> {
    if let Some(errors) = triggers.errors.as_ref() {
        if let Some(refusal) =
            refusal_for_count(&format!("{path}.errors"), errors.len(), MAX_FALLBACK_ERRORS)
        {
            return Some(refusal);
        }
    }
    if let Some(status_codes) = triggers.status_codes.as_ref() {
        if let Some(refusal) = refusal_for_count(
            &format!("{path}.statusCodes"),
            status_codes.len(),
            MAX_FALLBACK_STATUS_CODES,
        ) {
            return Some(refusal);
        }
    }
    None
}

/// The modelled refusal a list of `named` entries earns under `path` when the model
/// admits between [`MIN_FALLBACK_LIST`] and `maximum` of them; `None` when it is
/// inside that range.
fn refusal_for_count(path: &str, named: usize, maximum: usize) -> Option<ValidationException> {
    (!(MIN_FALLBACK_LIST..=maximum).contains(&named)).then(|| {
        field_validation_failed(
            &format!("{RULE_ACTIONS_MEMBER}.routeToTarget.{path}"),
            &format!(
                "must name between {MIN_FALLBACK_LIST} and {maximum} entries, got {named}"
            ),
        )
    })
}
