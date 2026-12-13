// SPDX-License-Identifier: CC0-1.0

//! The `DateInterval` every Cost Explorer report takes: which instant each of its two
//! `YearMonthDay` members names, and the rules the service enforces on the window they
//! name — the order of its two ends, and how far forward a report over incurred cost and
//! usage may reach.
//!
//! Every retrieval operation in this service takes the SAME `DateInterval`
//! (`GetCostCategories`, `GetCostAndUsage`, `GetDimensionValues`, `GetTags`, the forecasts
//! and the reservation and savings-plans reports), so what its members mean and when a
//! period is refused live here once rather than per handler: two reads asked for the same
//! period must not answer differently, and a second hand-written copy of the reading is
//! also a second chance to get the bare-date form wrong.

use super::Timestamp;
use crate::ops::types::DateInterval;

/// What Cost Explorer answers for a time period whose start is not strictly before its
/// end.
///
/// Cost Explorer's own sentence, and wholly FIXED text: it echoes neither member's value
/// nor the operation, so every refused period reads the same. The parenthesised "(and
/// hour)" is part of that sentence — one wording covers a period given to the day and one
/// given to the hour, which is exactly the two forms `YearMonthDay` admits.
pub const INVERTED_TIME_PERIOD_REFUSAL: &str =
    "Start date (and hour) should be before end date (and hour)";

/// The instant a `YearMonthDay` member names.
///
/// The shape's pattern, `^(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?$`, admits a bare date
/// as well as a date-time, and a bare date names the START of that day in UTC, so both
/// forms are read through the one instant reader this service shares rather than compared
/// as text. `None` only for a value that pattern admits but no calendar does
/// (`2026-02-30`), which is also why the member is read rather than sliced.
pub fn parse_year_month_day(value: &str) -> Option<Timestamp> {
    if value.contains('T') {
        Timestamp::parse(value)
    } else {
        Timestamp::parse(&format!("{value}T00:00:00Z"))
    }
}

/// The refusal a time-period member carrying something the service cannot read as a date
/// is answered with.
///
/// Cost Explorer's own sentence: `role` is the member's role in the period it belongs to
/// (`Start` or `End`), and the rest is fixed text naming the one date format the service
/// accepts. Between the two the service states the date it read off the member, and this
/// refusal is reached only when it read none at all — a value the modelled pattern rejects,
/// or one the pattern admits and no calendar does — so that slot is empty and the two
/// spaces after the role are part of the sentence here.
///
/// One function for both, so the boundary refusal and the handler's cannot drift apart on
/// the wording of "this is not a date".
pub fn invalid_time_period_date(role: &str) -> String {
    format!("{role} time  is invalid. Valid format is: yyyy-MM-dd.")
}

/// What Cost Explorer answers a report whose window reaches past the beginning of the
/// month AFTER the current one.
///
/// Cost Explorer's own sentence, and wholly FIXED text: it carries neither bound of the
/// period the caller sent nor the month the window may not pass, so every window reaching
/// too far forward reads the same.
pub const END_PAST_NEXT_MONTH_REFUSAL: &str = "end date past the beginning of next month";

/// The half-open window a `DateInterval` names: `Start` inclusive, `End` exclusive — "if
/// start is 2017-01-01 and end is 2017-05-01, then the data is retrieved from 2017-01-01
/// up to and including 2017-04-30 but not including 2017-05-01"
/// (`smithy_query(query="shape", shape="DateInterval")`).
///
/// `Err` carries the refusal text for a period that names no window: one whose members
/// are not dates, and one whose start does not come strictly before its end.
pub fn time_period_window(period: &DateInterval) -> Result<(Timestamp, Timestamp), String> {
    let start =
        parse_year_month_day(&period.start).ok_or_else(|| invalid_time_period_date("Start"))?;
    let end = parse_year_month_day(&period.end).ok_or_else(|| invalid_time_period_date("End"))?;
    if start >= end {
        return Err(INVERTED_TIME_PERIOD_REFUSAL.to_string());
    }
    Ok((start, end))
}

/// The latest instant a report's window may CLOSE at: the beginning of the month after
/// the month `at` falls in.
///
/// Read off the one month-shift this service shares, so the bound lands on a billing
/// start date by construction and no month length or leap year is reasoned about here.
/// `None` only for a current month whose successor falls outside the four-digit years the
/// timestamp forms can express, which the wall clock does not reach.
pub fn latest_report_end(at: Timestamp) -> Option<Timestamp> {
    super::month_start_shifted(at, 1)
        .as_deref()
        .and_then(Timestamp::parse)
}

/// The half-open window a HISTORICAL report's `DateInterval` names: the one
/// [`time_period_window`] reads, refused as well when it reaches past
/// [`latest_report_end`].
///
/// Cost Explorer reports cost and usage that has already been incurred, so the window a
/// report may be asked for stops at the beginning of the month after the current one —
/// the end of the billing period now being accumulated. The end is EXCLUSIVE, so a
/// window closing exactly at that instant asks for no later data and is admitted; one
/// closing after it is refused with [`END_PAST_NEXT_MONTH_REFUSAL`].
///
/// This is the reader every report over incurred cost and usage takes — the cost and
/// usage reports, the dimension, tag and cost category reports, and the reservation and
/// savings-plans reports — so two of them asked for the same window cannot answer
/// differently. The FORECASTS are the operations this bound does not hold for: a forecast
/// is asked about a period that has not happened yet, so they read their period through
/// [`time_period_window`] instead.
pub fn report_period_window(period: &DateInterval) -> Result<(Timestamp, Timestamp), String> {
    let (start, end) = time_period_window(period)?;
    if latest_report_end(Timestamp::now()).is_some_and(|latest| end > latest) {
        return Err(END_PAST_NEXT_MONTH_REFUSAL.to_string());
    }
    Ok((start, end))
}
