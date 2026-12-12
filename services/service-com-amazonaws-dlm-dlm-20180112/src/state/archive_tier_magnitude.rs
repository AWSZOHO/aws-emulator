// SPDX-License-Identifier: CC0-1.0

//! How long a schedule's archive tier must keep each snapshot it archives: the
//! MAGNITUDE half of the documented archive-tier sentences, beside the FORM half
//! `super::archive_tier_violation` judges.
//!
//! `RetentionArchiveTier` publishes a floor on its own retention — "The archive
//! retention rule must retain snapshots in the archive tier for a minimum of 90
//! days" (`smithy_query(query="doc", shape="RetentionArchiveTier")`) — and states
//! it for each of the two forms the tier can be stated in:
//!
//! * the age form, an `Interval` in the `IntervalUnit` beside it, which "specifies
//!   the period of time to retain snapshots in the archive tier" and so states
//!   that retention directly;
//! * the count form, `RetentionArchiveTier$Count` — "The maximum number of
//!   snapshots to retain in the archive storage tier for each volume. The count
//!   must ensure that each snapshot remains in the archive tier for at least 90
//!   days. For example, if the schedule creates snapshots every 30 days, you must
//!   specify a count of 3 or more to ensure that each snapshot is archived for at
//!   least 90 days." (`smithy_query(query="doc", shape="RetentionArchiveTier",
//!   member="Count")`). A tier holding that many snapshots deletes the oldest when
//!   the next one is archived, so each of them stays in the tier for the count
//!   multiplied by the frequency the schedule creates snapshots at — the
//!   arithmetic the member's own example states.
//!
//! Neither bound is expressible in the model: `Count` is `@range(min: 1, max:
//! 1000)` and `Interval` is `@range(min: 1)`, and the count form's bound is a
//! relation between the tier and the `CreateRule` beside it, so both are enforced
//! here, on EVERY element of `Schedules` (`@length(min: 1, max: 4)`).
//!
//! The creation frequency the count is multiplied by is the one every sentence
//! about how often a schedule creates snapshots reads
//! ([`super::archive_creation_frequency::stated_creation_frequency`]), so a
//! frequency this service cannot read states none for this sentence either and
//! nothing is refused for it: the floor is enforced on what a request decidably
//! asked for.

use super::archive_creation_frequency::stated_creation_frequency;
use super::documented_period::{stated_period, Period, DAY};
use super::*;

/// The least time, in DAYS, an archive tier may keep each snapshot it archives:
/// "The archive retention rule must retain snapshots in the archive tier for a
/// minimum of 90 days" (`smithy_query(query="doc",
/// shape="RetentionArchiveTier")`).
pub const ARCHIVE_TIER_MIN_DAYS: i64 = 90;

/// How a refusal names the archive tier, relative to the schedule carrying it,
/// as the form rule names the same structure.
const TIER: &str = "ArchiveRule.RetainRule.RetentionArchiveTier";

/// Why Amazon Data Lifecycle Manager refuses how long `schedule`'s archive tier
/// retains the snapshots it archives, or `None` when the schedule archives
/// nothing, states a tier retention meeting the documented floor, or states one
/// this service cannot measure.
///
/// Both write paths run it through [`schedule_rule_violation`], after the rule
/// that judges which FORM the tier states — the retention is read from the form
/// the tier stated, so a tier whose form is refused has no magnitude to judge —
/// and before the first write, so no stored policy carries an archive tier the
/// documentation rules out and no read reports one.
///
/// `label` is how the refusal names the schedule, as every other schedule refusal
/// names it ([`schedule_label`]).
pub fn archive_tier_magnitude_violation(
    label: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    let tier: &RetentionArchiveTier = &schedule
        .archive_rule
        .as_ref()?
        .retain_rule
        .retention_archive_tier;

    if let Some(retained) = stated_period(tier.interval, tier.interval_unit.as_deref()) {
        return below_minimum_period(label, &retained);
    }
    below_minimum_count(label, schedule, tier.count?)
}

/// Why an age-based archive tier retains for less than the documented minimum,
/// or `None` when the period it states meets it.
fn below_minimum_period(label: &str, retained: &Period<'_>) -> Option<InvalidRequestException> {
    (retained.measured < ARCHIVE_TIER_MIN_DAYS * DAY).then(|| {
        invalid_request(format!(
            "The parameter {} in schedule {{{label}}} was {retained}. The archive retention rule \
             must retain snapshots in the archive tier for a minimum of {ARCHIVE_TIER_MIN_DAYS} \
             days.",
            member_path(TIER, "Interval")
        ))
    })
}

/// Why a count-based archive tier keeps each archived snapshot for less than the
/// documented minimum, or `None` when the count keeps it at least that long or
/// the schedule states no creation frequency this service can read.
///
/// The count is how many snapshots the tier holds, so the time each one spends in
/// it is that count multiplied by how often the schedule creates one.
fn below_minimum_count(
    label: &str,
    schedule: &Schedule,
    count: i32,
) -> Option<InvalidRequestException> {
    let frequency = stated_creation_frequency(schedule.create_rule.as_ref()?)?;
    let archived = frequency.span.checked_mul(count)?;
    let floor = ::chrono::TimeDelta::try_days(ARCHIVE_TIER_MIN_DAYS)?;
    (archived < floor).then(|| {
        invalid_request(format!(
            "The parameter {} in schedule {{{label}}} was {count}. The count must ensure that each \
             snapshot remains in the archive tier for at least {ARCHIVE_TIER_MIN_DAYS} days.",
            member_path(TIER, "Count")
        ))
    })
}
