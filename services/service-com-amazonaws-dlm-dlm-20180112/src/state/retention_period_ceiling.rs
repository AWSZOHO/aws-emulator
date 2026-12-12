// SPDX-License-Identifier: CC0-1.0

//! The longest period a policy may keep what it created: the ceiling each of the
//! members below publishes on the span of time it states.
//!
//! Three members state a period that one sentence bounds, word for word, at one
//! hundred years:
//!
//! * `RetainRule$Interval` — "The amount of time to retain each snapshot. The
//!   maximum is 100 years. This is equivalent to 1200 months, 5200 weeks, or
//!   36500 days." (`smithy_query(query="doc", shape="RetainRule",
//!   member="Interval")`).
//! * `FastRestoreRule$Interval` — "The amount of time to enable fast snapshot
//!   restore. The maximum is 100 years. This is equivalent to 1200 months, 5200
//!   weeks, or 36500 days." (`smithy_query(query="doc", shape="FastRestoreRule",
//!   member="Interval")`).
//! * `CrossRegionCopyRetainRule$Interval` — "The amount of time to retain a
//!   cross-Region snapshot or AMI copy. The maximum is 100 years. This is
//!   equivalent to 1200 months, 5200 weeks, or 36500 days."
//!   (`smithy_query(query="doc", shape="CrossRegionCopyRetainRule",
//!   member="Interval")`).
//!
//! The sentence is the MEMBER's, so it is judged wherever a configuration carries
//! that member: in each element of `Schedules` (`@length(min: 1, max: 4)`), in
//! each of a schedule's `CrossRegionCopyRules` (`@length(min: 0, max: 3)`), and —
//! the same `CrossRegionCopyRetainRule`, reached through the other member that
//! targets it — in each `CrossRegionCopyAction` of an event-based policy's
//! `Actions`.
//!
//! Nothing in the model expresses the ceiling: all three members are
//! `@range(min: 0)` or `@range(min: 1)`, a floor and nothing more — the same
//! reason the sibling ceiling on a deprecation period is enforced in this crate
//! ([`super::deprecate_magnitude`]) — so it is enforced here.
//!
//! A period is judged as a span of time rather than as a member value, so one
//! stated in any member of `RetentionIntervalUnitValues` is comparable with the
//! ceiling the sentence states in years ([`super::documented_period`]).

use super::documented_period::{stated_period, Period, YEAR};
use super::*;

/// The longest period these members may state, in YEARS: each of them documents
/// "The maximum is 100 years".
pub const RETENTION_PERIOD_MAX_YEARS: i64 = 100;

/// Why Amazon Data Lifecycle Manager refuses one of the periods `details`
/// states, or `None` when every one of them falls within the ceiling its own
/// member publishes.
///
/// Both write paths run it before their first write, after the rules that judge
/// which FORM each nested rule states — a period is read from the interval form,
/// so a rule whose form is refused has no period to judge — so no stored policy
/// carries a period the documentation rules out and no read reports one.
pub fn retention_period_ceiling_violation(
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    let details = details?;
    schedule_period_violation(details).or_else(|| action_period_violation(details))
}

/// Why one of the periods a configuration's schedules state is above the
/// ceiling, or `None` when the configuration states no schedule carrying one.
///
/// A refusal names the member relative to the schedule carrying it and names that
/// schedule as every other schedule refusal does ([`schedule_label`]).
fn schedule_period_violation(details: &PolicyDetails) -> Option<InvalidRequestException> {
    details
        .schedules
        .as_ref()?
        .iter()
        .enumerate()
        .find_map(|(position, schedule)| {
            let label = schedule_label(position, schedule);
            retain_period_violation(&label, schedule)
                .or_else(|| fast_restore_period_violation(&label, schedule))
                .or_else(|| copy_rule_period_violation(&label, schedule))
        })
}

/// Why the schedule's own retention period is above the ceiling, or `None` when
/// the schedule retains by a count, states no retention or retains within it.
fn retain_period_violation(label: &str, schedule: &Schedule) -> Option<InvalidRequestException> {
    let rule: &RetainRule = schedule.retain_rule.as_ref()?;
    let retained = stated_period(rule.interval, rule.interval_unit.as_deref())?;
    above_maximum_period(
        Some(label),
        &member_path("RetainRule", "Interval"),
        &retained,
    )
}

/// Why the period the schedule enables fast snapshot restore for is above the
/// ceiling, or `None` when the schedule carries no such rule, enables it by a
/// count, or enables it within the ceiling.
fn fast_restore_period_violation(
    label: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    let rule: &FastRestoreRule = schedule.fast_restore_rule.as_ref()?;
    let enabled = stated_period(rule.interval, rule.interval_unit.as_deref())?;
    above_maximum_period(
        Some(label),
        &member_path("FastRestoreRule", "Interval"),
        &enabled,
    )
}

/// Why one of the schedule's cross-Region copy rules keeps its copies for longer
/// than the ceiling, or `None` when no copy rule states a retention period above
/// it.
fn copy_rule_period_violation(
    label: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    schedule
        .cross_region_copy_rules
        .as_ref()?
        .iter()
        .enumerate()
        .find_map(|(position, copy_rule)| {
            let rule = copy_rule.retain_rule.as_ref()?;
            let retained = stated_period(rule.interval, rule.interval_unit.as_deref())?;
            let member = member_path(
                &member_path(
                    &collection_element("CrossRegionCopyRules", &element_key(position)),
                    "RetainRule",
                ),
                "Interval",
            );
            above_maximum_period(Some(label), &member, &retained)
        })
}

/// Why one of the cross-Region copies an event-based policy's action makes keeps
/// its copies for longer than the ceiling, or `None` when the configuration
/// states no action carrying such a retention.
///
/// An action belongs to no schedule, so a refusal names the member by its path
/// within the configuration instead ([`policy_details_member`]).
fn action_period_violation(details: &PolicyDetails) -> Option<InvalidRequestException> {
    details
        .actions
        .as_ref()?
        .iter()
        .enumerate()
        .find_map(|(action_position, action)| {
            action
                .cross_region_copy
                .iter()
                .enumerate()
                .find_map(|(copy_position, copy)| {
                    let rule = copy.retain_rule.as_ref()?;
                    let retained = stated_period(rule.interval, rule.interval_unit.as_deref())?;
                    let member = member_path(
                        &member_path(
                            &collection_element(
                                &member_path(
                                    &collection_element(
                                        &policy_details_member("Actions"),
                                        &element_key(action_position),
                                    ),
                                    "CrossRegionCopy",
                                ),
                                &element_key(copy_position),
                            ),
                            "RetainRule",
                        ),
                        "Interval",
                    );
                    above_maximum_period(None, &member, &retained)
                })
        })
}

/// Why `stated` is refused for exceeding the documented ceiling, or `None` when
/// it falls within it. The message is built from the request: it names the member
/// that states the period, the schedule carrying it when one does, the period
/// itself and the ceiling it exceeds.
fn above_maximum_period(
    label: Option<&str>,
    member: &str,
    stated: &Period<'_>,
) -> Option<InvalidRequestException> {
    (stated.measured > RETENTION_PERIOD_MAX_YEARS * YEAR).then(|| {
        let carrier = match label {
            Some(label) => format!(" in schedule {{{label}}}"),
            None => String::new(),
        };
        invalid_request(format!(
            "The parameter {member}{carrier} was {stated}. The maximum is \
             {RETENTION_PERIOD_MAX_YEARS} years."
        ))
    })
}
