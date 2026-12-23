// SPDX-License-Identifier: CC0-1.0

//! A span of time a schedule rule states, and the arithmetic every documented
//! bound on such a span is judged by.
//!
//! Several members of a schedule state a span as an `Interval` plus the
//! `IntervalUnit` beside it, and each of them publishes a bound on that span in
//! its own documentation — a ceiling ("it can't be greater than 10 years", "The
//! maximum is 100 years") or a floor ("a minimum of 90 days"). The bounds are
//! stated in DAYS and YEARS while a request may state its span in any member of
//! `RetentionIntervalUnitValues`, so a bound can only be judged by comparing
//! SPANS OF TIME rather than member values: that comparison is this module's, and
//! the modules beside it hold the sentences themselves
//! ([`super::deprecate_magnitude`], [`super::archive_tier_magnitude`],
//! [`super::retention_period_ceiling`]).
//!
//! The conversion between units is the equivalence the members themselves
//! publish — "10 years ... equivalent to 120 months, 520 weeks, or 3650 days" and
//! "100 years ... equivalent to 1200 months, 5200 weeks, or 36500 days": a week
//! is 7 days, a year is 365 days, and a month is a twelfth of that year.

/// One DAY, in the unit periods are compared in.
///
/// That unit is a twelfth of a day, so that a MONTH — a twelfth of the year the
/// members' own equivalence states ("10 years ... equivalent to 120 months, 520
/// weeks, or 3650 days") — is a whole number of them, and the four units the
/// documented equivalence equates stay equal to each other after conversion.
pub(super) const DAY: i64 = 12;

/// One WEEK: 7 days, as the same equivalence states (520 weeks for 3650 days).
const WEEK: i64 = 7 * DAY;

/// One YEAR: 365 days, as the same equivalence states (10 years for 3650 days).
pub(super) const YEAR: i64 = 365 * DAY;

/// One MONTH: a twelfth of a year, as the same equivalence states (120 months
/// for 10 years).
const MONTH: i64 = YEAR / 12;

/// A span of time one of these rules states: an `Interval` in the `IntervalUnit`
/// beside it, measured in the unit the periods are compared in.
pub(super) struct Period<'a> {
    /// The interval as the request stated it, which a refusal reports.
    pub(super) interval: i32,
    /// The unit as the request stated it, which a refusal reports.
    pub(super) unit: &'a str,
    /// The same span in the comparison unit ([`DAY`]).
    pub(super) measured: i64,
}

impl ::std::fmt::Display for Period<'_> {
    /// A period as a refusal reports it: the two members that state it, in the
    /// order and the spelling the request used.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        write!(formatter, "{} {}", self.interval, self.unit)
    }
}

/// The span `interval` of `unit` states, or `None` when the pair states no span
/// this check can measure.
///
/// A rule states a period only by stating BOTH members, so the UNIT is what tells
/// a stated period from the interval this service itself materializes onto a rule
/// that stated none ([`super::stated_interval`]): that filler is written alone
/// ([`super::materialized_policy_details`]), never beside a unit, and a rule stating a
/// unit beside its count is refused for stating both forms before any period is
/// read. So an interval accompanied by a unit is one the REQUEST stated, and it is
/// measured as stated — the zero `StandardTierRetainRuleInterval`
/// (`smithy_query(query="shape", shape="StandardTierRetainRuleInterval")`:
/// `@range(min: 0)`) admits included, which states a period of no time rather than
/// no period. A unit outside `RetentionIntervalUnitValues` cannot reach a handler,
/// the member being validated against that enum, so no span is measured for one.
pub(super) fn stated_period<'a>(
    interval: Option<i32>,
    unit: Option<&'a str>,
) -> Option<Period<'a>> {
    let interval = interval?;
    let unit = unit?;
    let measured = i64::from(interval).checked_mul(unit_span(unit)?)?;
    Some(Period {
        interval,
        unit,
        measured,
    })
}

/// How long one `unit` is in the comparison unit, or `None` when it is not one of
/// `RetentionIntervalUnitValues` (`smithy_query(query="shape",
/// shape="RetentionIntervalUnitValues")`: `DAYS`, `WEEKS`, `MONTHS`, `YEARS`).
fn unit_span(unit: &str) -> Option<i64> {
    match unit {
        "DAYS" => Some(DAY),
        "WEEKS" => Some(WEEK),
        "MONTHS" => Some(MONTH),
        "YEARS" => Some(YEAR),
        _ => None,
    }
}
