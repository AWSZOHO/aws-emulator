// SPDX-License-Identifier: CC0-1.0

//! The maintenance ACTIONS a request may name and the maintenance STATUSES it may name, and
//! how a value outside either set is refused.
//!
//! Each set is the SERVICE's rather than the model's. This model's `MaintenanceType` declares
//! three actions (`smithy_query(query="shape",shape="MaintenanceType")`) while the live
//! service also takes the replacement of a node, and the refusal recorded for a value outside
//! the set lists that fourth action among the ones it admits; this model's
//! `MaintenanceStatus` likewise omits the terminal status the service reports a finished
//! action with ([`crate::state::MAINTENANCE_STATUS_SUCCESS`]), which a client reads off a
//! status read and then narrows a listing by — so a request may name it.
//!
//! What a REFUSAL lists is a separate fact, read off the recorded refusal of each member: the
//! actions' clause lists the fourth action beside the three the model declares, and the
//! statuses' clause lists the published TYPE's values alone. So the status set a request is
//! held to and the status set a clause states are stated apart below.
//!
//! That is why the members carrying either are off the request boundary (`skip_validation` in
//! `src/ops/types/`, which can only hold a member to the modelled values) and the operations
//! that take one apply this rule instead, each BEFORE it resolves the domain the request
//! names: a value outside the published set is a bad request whatever the store holds.
//!
//! Stated ONCE for the whole service, so the operation that STARTS a maintenance action and
//! the one that LISTS a domain's actions cannot admit different sets, and the status a record
//! is reported under and the status a filter may name cannot drift apart.

use crate::ops::types::ValidationException;

/// The maintenance actions this service publishes, in the order the model declares the
/// three it carries, with the one it does not declared beside them.
///
/// The ORDER a refusal lists them in is not this one: an enumerated type's value set is
/// stated in the order this front door walks its own hash table over the values
/// (`crate::service::validation`), which is computed from the values themselves.
pub const PUBLISHED_MAINTENANCE_ACTIONS: &[&str] = &[
    "REBOOT_NODE",
    "RESTART_SEARCH_PROCESS",
    "RESTART_DASHBOARD",
    // Not declared by this model's `MaintenanceType`: the live service takes it and lists
    // it among the actions its own refusals admit.
    "REPLACE_NODE",
];

/// Whether `action` is a maintenance action this service takes.
#[must_use]
pub fn maintenance_action(action: &str) -> bool {
    PUBLISHED_MAINTENANCE_ACTIONS.contains(&action)
}

/// The maintenance STATUSES this service publishes: every value the model's
/// `MaintenanceStatus` declares (`smithy_query(query="shape",shape="MaintenanceStatus")`),
/// and the terminal one it does not — the status this service reports a finished action
/// with ([`crate::state::MAINTENANCE_STATUS_SUCCESS`]).
///
/// The set a REQUEST is held to: a value the service ANSWERS is a value a request may name. A
/// client reads the status of an action off `GetDomainMaintenanceStatus` and narrows the
/// listing of the domain's actions by it, so a status the service reports and then refuses as
/// a filter would leave the client unable to ask for the very actions it was just told about —
/// and `ListDomainMaintenances` would be unable to report any finished action at all. What a
/// refusal LISTS is the published type's own values ([`maintenance_status_refusal`]), which is
/// narrower.
///
/// Stated beside the actions, so the status a record is reported under and the status a
/// filter may name cannot drift apart.
pub const PUBLISHED_MAINTENANCE_STATUSES: &[&str] = &[
    "PENDING",
    "IN_PROGRESS",
    "COMPLETED",
    "FAILED",
    "TIMED_OUT",
    // Not declared by this model's `MaintenanceStatus`: the terminal status the live
    // service answers a finished action with, which this service answers too.
    crate::state::MAINTENANCE_STATUS_SUCCESS,
];

/// Whether `status` is a maintenance status this service reports an action under.
#[must_use]
pub fn maintenance_status(status: &str) -> bool {
    PUBLISHED_MAINTENANCE_STATUSES.contains(&status)
}

/// The refusal for a status outside that set at the input member `member`, or `None` for one
/// it admits — the statuses' twin of [`maintenance_action_refusal`], worded by the same
/// place.
///
/// The set the refusal LISTS is the one the model declares
/// (`smithy_query(query="shape",shape="MaintenanceStatus")`), which is narrower than the set a
/// request may name: the sentence states the published TYPE's values, so the terminal status
/// beside them — which the model does not declare — is not among the values a refusal lists
/// even though a request may filter on it. Which values earn a refusal is
/// [`maintenance_status`]; what the sentence lists is the type.
#[must_use]
pub fn maintenance_status_refusal(member: &str, status: &str) -> Option<ValidationException> {
    if maintenance_status(status) {
        return None;
    }
    Some(ValidationException {
        message: Some(crate::service::validation::enum_value_set_report(
            member,
            status,
            crate::ops::types::MAINTENANCE_STATUS_VALUES,
        )),
    })
}

/// The refusal for a value outside that set at the input member `member`, or `None` for one
/// it admits.
///
/// The clause, the member path, the listed set's ORDER and the envelope are the ones this
/// service states for every member outside an enumerated type
/// ([`crate::service::validation::enum_value_set_report`]), so a caller cannot tell this
/// refusal from the one the request boundary would have worded for a modelled value set —
/// only which values earn it differs, which is the point.
#[must_use]
pub fn maintenance_action_refusal(member: &str, action: &str) -> Option<ValidationException> {
    if maintenance_action(action) {
        return None;
    }
    Some(ValidationException {
        message: Some(crate::service::validation::enum_value_set_report(
            member,
            action,
            PUBLISHED_MAINTENANCE_ACTIONS,
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the set a request is held to is the published one — every action the model
    /// declares, and the one it does not.
    #[test]
    fn the_published_set_is_what_a_request_is_held_to() {
        for action in crate::ops::types::MAINTENANCE_TYPE_VALUES {
            assert!(
                maintenance_action(action),
                "case {action:?}: a modelled action must stay admitted"
            );
        }
        // (case, the value, whether the service takes it)
        for (case, action, admitted) in [
            ("the action the model does not declare", "REPLACE_NODE", true),
            ("a near miss of a published action", "REBOOT_DOMAIN", false),
            ("another near miss", "RESTART_DASHBOARDS", false),
            ("a published action in lower case", "replace_node", false),
            ("the empty value", "", false),
        ] {
            assert_eq!(
                maintenance_action(action),
                admitted,
                "case {case}: expected maintenance_action({action:?}) == {admitted}"
            );
        }
    }

    /// RULE: a value outside the set is refused with the published set listed in the order
    /// this front door states an enumerated type's values, and a value inside it earns no
    /// refusal.
    #[test]
    fn a_refusal_lists_the_published_set() {
        assert!(
            maintenance_action_refusal("action", "REPLACE_NODE").is_none(),
            "case an admitted action: expected no refusal"
        );
        let refused = maintenance_action_refusal("action", "REBOOT_CLUSTER")
            .expect("case a value outside the set: expected a refusal");
        let message = refused.message.unwrap_or_default();
        assert_eq!(
            message,
            "1 validation error detected: Value 'REBOOT_CLUSTER' at 'action' failed to satisfy \
             constraint: Member must satisfy enum value set: [RESTART_DASHBOARD, \
             RESTART_SEARCH_PROCESS, REPLACE_NODE, REBOOT_NODE]",
            "case a value outside the set: got {message:?}"
        );
    }

    /// RULE: the STATUSES a request is held to are the published ones too — every value the
    /// model declares, and the terminal one it does not, which is the status this service
    /// reports a finished action with.
    #[test]
    fn the_published_status_set_is_what_a_request_is_held_to() {
        for status in crate::ops::types::MAINTENANCE_STATUS_VALUES {
            assert!(
                maintenance_status(status),
                "case {status:?}: a modelled status must stay admitted"
            );
        }
        // The published set is the modelled one and the terminal status beside it, and
        // nothing else: a model that comes to declare another value, or to drop one, leaves
        // this count wrong rather than leaving the two silently out of step.
        assert_eq!(
            PUBLISHED_MAINTENANCE_STATUSES.len(),
            crate::ops::types::MAINTENANCE_STATUS_VALUES.len() + 1,
            "case the published set: expected every modelled status and the terminal one, got \
             {PUBLISHED_MAINTENANCE_STATUSES:?}"
        );
        // (case, the value, whether a request may name it)
        for (case, status, admitted) in [
            (
                "the terminal status the model does not declare",
                crate::state::MAINTENANCE_STATUS_SUCCESS,
                true,
            ),
            ("a near miss of the terminal status", "SUCCEEDED", false),
            ("a near miss of a modelled status", "IN-PROGRESS", false),
            ("a published status in lower case", "completed", false),
            ("the empty value", "", false),
        ] {
            assert_eq!(
                maintenance_status(status),
                admitted,
                "case {case}: expected maintenance_status({status:?}) == {admitted}"
            );
        }
    }

    /// RULE: a status outside that set earns the same enumerated-value-set refusal an action
    /// outside its own set earns, naming the member the request carried it at and listing the
    /// statuses the model DECLARES — the published type's values, which is what the sentence
    /// states even though a request may also name the terminal status beside them.
    #[test]
    fn a_status_refusal_lists_the_published_statuses() {
        assert!(
            maintenance_status_refusal("Status", crate::state::MAINTENANCE_STATUS_SUCCESS)
                .is_none(),
            "case the terminal status: expected no refusal"
        );
        let refused = maintenance_status_refusal("Status", "SUCCEEDED")
            .expect("case a value outside the set: expected a refusal");
        let message = refused.message.unwrap_or_default();
        assert!(
            message.contains("Value 'SUCCEEDED' at 'status'"),
            "case a value outside the set: the refusal names the member and the value, got \
             {message:?}"
        );
        for declared in crate::ops::types::MAINTENANCE_STATUS_VALUES {
            assert!(
                message.contains(declared),
                "case a value outside the set: the refusal lists {declared}, got {message:?}"
            );
        }
        assert!(
            !message.contains(crate::state::MAINTENANCE_STATUS_SUCCESS),
            "case a value outside the set: the listed set is the published type's, which does \
             not declare the terminal status, got {message:?}"
        );
    }
}
