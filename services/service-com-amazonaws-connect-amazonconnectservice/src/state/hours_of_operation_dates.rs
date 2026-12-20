// SPDX-License-Identifier: CC0-1.0

//! The calendar dates the hours-of-operation plane reads its date parameters as, and Connect's
//! refusal for one it cannot read.
//!
//! One concern, so one file: every date this plane takes is the one form its model publishes —
//! `com.amazonaws.connect#HoursOfOperationOverrideYearMonthDayDateFormat`,
//! `@pattern ^\d{4}-\d{2}-\d{2}$`
//! (`smithy_query(query="shape",shape="HoursOfOperationOverrideYearMonthDayDateFormat")`) — so
//! the form is read ONCE here and every operation of the plane that takes a date asks this
//! module.
//!
//! The plane reads these dates in its OWN handler rather than at the request boundary
//! (`skip_validation` in `crate::ops::types`): a date it cannot read is answered with the fixed
//! sentence this plane states for that cause ([`super::invalid_date`]) under one of the
//! operation's own modelled errors, where the boundary's walk would instead report the member
//! path, the expression the value had to match and the value itself.

use crate::ops::types::InvalidRequestException;

/// How many digits each part of the published date form carries: the year, then the month, then
/// the day, separated by `-`. Read off that form's own `@pattern` (see the module header), which
/// is the whole of what the plane accepts.
const YEAR_MONTH_DAY_DIGITS: [usize; 3] = [4, 2, 2];

/// What separates the parts of the published date form.
const YEAR_MONTH_DAY_SEPARATOR: char = '-';

/// Whether `date` has the form the hours-of-operation plane publishes for a date: four digits, a
/// `-`, two digits, a `-`, two digits, and nothing else.
///
/// The predicate, not the expression: a caller asks this rather than matching the pattern itself,
/// so the two operations of this plane that take a date cannot come to read two different forms.
#[must_use]
pub fn is_year_month_day(date: &str) -> bool {
    let mut parts = date.split(YEAR_MONTH_DAY_SEPARATOR);
    YEAR_MONTH_DAY_DIGITS.iter().all(|digits| {
        parts.next().is_some_and(|part| {
            part.len() == *digits && part.bytes().all(|byte| byte.is_ascii_digit())
        })
    }) && parts.next().is_none()
}

/// How this plane judges one date parameter a request carried, or `None` for a date it can read.
///
/// A value of any other form is the parameter the caller has to correct, answered with the one
/// fixed sentence this plane states for it; the value is not quoted back and neither is the form
/// it had to take.
#[must_use]
pub fn year_month_day_refusal(date: &str) -> Option<InvalidRequestException> {
    (!is_year_month_day(date)).then(super::invalid_date)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published form is read, every other form is refused, and the refusal is the plane's one
    /// fixed sentence whatever was sent.
    #[test]
    fn only_the_published_date_form_is_read() {
        // (case, the value, whether this plane reads it). The rows span the separator, the width
        // of each part, the characters in them and the length of the whole.
        let rows: [(&str, &str, bool); 14] = [
            ("the published form", "2027-03-01", true),
            ("the first day this plane could name", "0000-00-00", true),
            ("a four-digit year far ahead", "9999-12-31", true),
            ("slashes for separators", "2027/03/01", false),
            ("no separators at all", "20270301", false),
            ("a two-digit year", "27-03-01", false),
            ("a one-digit month", "2027-3-01", false),
            ("a one-digit day", "2027-03-1", false),
            ("a trailing time", "2027-03-01T00:00:00Z", false),
            ("a trailing separator", "2027-03-01-", false),
            ("a leading separator", "-2027-03-01", false),
            ("letters in the day", "2027-03-ab", false),
            ("a blank date", "", false),
            ("whitespace around the date", " 2027-03-01 ", false),
        ];
        for (case, date, read) in rows {
            assert_eq!(
                is_year_month_day(date),
                read,
                "case {case:?}: expected read={read}, got {}",
                is_year_month_day(date)
            );
            let refusal = year_month_day_refusal(date);
            assert_eq!(
                refusal.is_none(),
                read,
                "case {case:?}: expected refused={}, got {refusal:?}",
                !read
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(super::super::INVALID_DATE_MESSAGE),
                    "case {case:?}: expected this plane's fixed sentence, got {:?}",
                    refusal.message
                );
            }
        }
    }
}
