// SPDX-License-Identifier: CC0-1.0

//! The schedule interval a CRON-form creation rule may state: the domain
//! `CreateRule$CronExpression` publishes on the expression it carries.
//!
//! "The schedule, as a Cron expression. The schedule interval must be between 1
//! hour and 1 year." (`smithy_query(query="doc", shape="CreateRule",
//! member="CronExpression")`). The sentence is the MEMBER's own domain, so an
//! expression that creates snapshots more often than once an hour — or more
//! rarely than once a year — states an interval the member does not offer, just
//! as an `Interval` outside "1, 2, 3, 4, 6, 8, 12, and 24" does for the sibling
//! form ([`super::schedule_with_unsupported_create_interval`]). Both forms of a
//! creation rule are therefore held to the domain their own member publishes,
//! whether or not the schedule carrying them archives anything.
//!
//! Nothing in the model expresses it: the member is a `@pattern` plus a
//! `@length` over the TEXT of the expression
//! (`smithy_query(query="shape", shape="CreateRule")`), which says nothing about
//! the instants the expression names, so the domain is enforced here, on EVERY
//! element of `Schedules` (`@length(min: 1, max: 4)`).
//!
//! The interval an expression states is the shortest span between two of the
//! instants it names — the one reading of a cron creation rule's frequency
//! ([`super::archive_creation_frequency`]) — and an expression this service
//! computes no instants from states no interval it can judge, so nothing is
//! refused for one: the domain is enforced on what a request decidably asked
//! for, as every other sentence about a creation frequency is.

use super::archive_creation_frequency::cron_frequency;
use super::*;

/// The shortest schedule interval a cron creation rule may state, in HOURS: the
/// floor of "The schedule interval must be between 1 hour and 1 year"
/// (`smithy_query(query="doc", shape="CreateRule", member="CronExpression")`).
pub const CRON_SCHEDULE_INTERVAL_MIN_HOURS: i64 = 1;

/// The longest schedule interval a cron creation rule may state, in YEARS: the
/// ceiling of the same sentence.
pub const CRON_SCHEDULE_INTERVAL_MAX_YEARS: i64 = 1;

/// How many DAYS the year of that ceiling is, as this service's own equivalence
/// between the units a documented span is stated in has it ("10 years ...
/// equivalent to 120 months, 520 weeks, or 3650 days", `RetainRule$Interval`),
/// so a yearly expression — whose shortest span between two instants is a common
/// year — states an interval ON the ceiling rather than above it.
const DAYS_PER_YEAR: i64 = 365;

/// How a refusal names the member that states the interval, relative to the
/// schedule carrying it, as every other schedule refusal names a nested member.
const CREATE_RULE: &str = "CreateRule";

/// Why Amazon Data Lifecycle Manager refuses the schedule interval `schedule`'s
/// creation rule states as a cron expression, or `None` when the interval falls
/// within the documented domain, the rule states its schedule in the interval
/// form instead, or the expression is not one this service can read an interval
/// from.
///
/// Both write paths run it through [`schedule_rule_violation`], after the rule
/// that judges which FORM the creation rule states — the interval is read from
/// the cron form, so a rule whose form is refused has no interval to judge — and
/// before the first write, so no stored policy carries a creation rule whose
/// schedule interval the member's documentation rules out and no read reports
/// one.
///
/// `label` is how the refusal names the schedule, as every other schedule
/// refusal names it ([`schedule_label`]).
pub fn cron_schedule_interval_violation(
    label: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    let expression = schedule.create_rule.as_ref()?.cron_expression.as_deref()?;
    let stated = cron_frequency(expression)?;
    let floor = ::chrono::TimeDelta::try_hours(CRON_SCHEDULE_INTERVAL_MIN_HOURS)?;
    let ceiling =
        ::chrono::TimeDelta::try_days(CRON_SCHEDULE_INTERVAL_MAX_YEARS * DAYS_PER_YEAR)?;
    (stated < floor || stated > ceiling)
        .then(|| outside_documented_interval(label, expression))
}

/// The `InvalidRequestException` for a schedule interval outside the member's
/// documented domain. The message is built from the request: it names the member
/// that states the interval, the schedule carrying it, the expression itself and
/// the domain it falls outside.
fn outside_documented_interval(label: &str, expression: &str) -> InvalidRequestException {
    invalid_request(format!(
        "The parameter {} in schedule {{{label}}} was {expression}. The schedule interval must be \
         between {CRON_SCHEDULE_INTERVAL_MIN_HOURS} hour and {CRON_SCHEDULE_INTERVAL_MAX_YEARS} \
         year.",
        member_path(CREATE_RULE, "CronExpression")
    ))
}
