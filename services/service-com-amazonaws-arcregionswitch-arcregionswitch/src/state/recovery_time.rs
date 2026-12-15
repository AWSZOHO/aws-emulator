// SPDX-License-Identifier: CC0-1.0

//! The recovery time a plan execution MEASURED, and the modelled duration it is reported
//! as.
//!
//! `actualRecoveryTime` is "The actual recovery time that Region switch calculates for a
//! plan execution. Actual recovery time includes the time for the plan to run added to the
//! time elapsed until the application health alarms that you've specified are healthy
//! again."
//! (`smithy_query(query="doc", shape="GetPlanExecutionResponse", member="actualRecoveryTime", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! so it is a span the SERVICE measures rather than a value a caller supplies: it runs from
//! the instant the execution started to the instant it ended, which is the whole time the
//! recovery took. An execution that has not ended has measured nothing yet — its span is
//! still open — so it reports no recovery time at all.
//!
//! The member's target is `Duration`, a string whose pattern
//! `^P(?!$)(\d+Y)?(\d+M)?(\d+D)?(T(?=\d)(\d+H)?(\d+M)?(\d+S)?)?$`
//! (`smithy_query(query="shape", shape="Duration", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`)
//! spells ISO 8601 down to whole SECONDS, so a measured span is rendered at that
//! resolution — truncated, never rounded, for the reason [`reported_instant`] truncates: a
//! reported span never names time that has not elapsed. Only days, hours, minutes and
//! seconds are rendered, because a year and a month are not fixed-length spans, so no count
//! of seconds names one.

use super::*;

/// Seconds in one minute, one hour and one day, the three fixed-length spans the rendered
/// duration is laid out in.
const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 60 * SECONDS_PER_MINUTE;
const SECONDS_PER_DAY: u64 = 24 * SECONDS_PER_HOUR;

/// The recovery time an execution that started at `start_time` and ended at `end_time` has
/// measured, as `actualRecoveryTime` reports it; `None` for one that has not ended.
#[must_use]
pub fn measured_recovery_time(start_time: DateTime, end_time: Option<DateTime>) -> Option<String> {
    Some(iso8601_duration(elapsed_between(start_time, end_time?)))
}

/// The span from `start` to `end`, at the millisecond resolution every timestamp this
/// service records carries ([`reported_instant`]).
///
/// An `end` before `start` — which only a host clock stepped backwards between the two
/// readings could produce — is no negative span: there is no such `Duration`, and a
/// recovery that took less than no time describes nothing, so it is the zero span.
#[must_use]
pub fn elapsed_between(start: DateTime, end: DateTime) -> Duration {
    let millis = |at: DateTime| {
        i128::from(at.secs()) * 1_000 + i128::from(at.subsec_nanos() / 1_000_000)
    };
    let elapsed = (millis(end) - millis(start)).max(0);
    Duration::from_millis(u64::try_from(elapsed).unwrap_or(u64::MAX))
}

/// `span` as the modelled `Duration` string: ISO 8601 with whole seconds, carrying only the
/// components it is made of.
///
/// The zero span is `PT0S` rather than the bare designator: the pattern's `(?!$)` refuses a
/// `P` with nothing after it, and zero seconds is the span a run that took less than the
/// reported resolution took.
#[must_use]
pub fn iso8601_duration(span: Duration) -> String {
    let seconds = span.as_secs();
    let (days, hours, minutes, seconds) = (
        seconds / SECONDS_PER_DAY,
        (seconds % SECONDS_PER_DAY) / SECONDS_PER_HOUR,
        (seconds % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE,
        seconds % SECONDS_PER_MINUTE,
    );
    let mut rendered = String::from("P");
    if days > 0 {
        rendered.push_str(&format!("{days}D"));
    }
    // The time components are introduced by `T`, which a span made of days alone omits —
    // and a span of nothing at all still carries one, since `PT0S` is how no time is
    // spelled.
    if hours > 0 || minutes > 0 || seconds > 0 || days == 0 {
        rendered.push('T');
        if hours > 0 {
            rendered.push_str(&format!("{hours}H"));
        }
        if minutes > 0 {
            rendered.push_str(&format!("{minutes}M"));
        }
        if seconds > 0 || (hours == 0 && minutes == 0) {
            rendered.push_str(&format!("{seconds}S"));
        }
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a measured span is rendered as the ISO 8601 duration the modelled `Duration`
    /// pattern spells, carrying only the components it is made of and truncated to whole
    /// seconds.
    #[test]
    fn a_measured_span_renders_as_the_modelled_duration() {
        // The table spans what the rule generalises over: the zero span, each single
        // component on its own, each boundary between two of them, a span made of all four,
        // and a sub-second remainder that the second resolution truncates away.
        let cases = [
            ("nothing at all", Duration::ZERO, "PT0S"),
            ("under a second", Duration::from_millis(999), "PT0S"),
            ("one second", Duration::from_secs(1), "PT1S"),
            ("a second and a half, truncated", Duration::from_millis(1_500), "PT1S"),
            ("the last second under a minute", Duration::from_secs(59), "PT59S"),
            ("one minute", Duration::from_secs(60), "PT1M"),
            ("a minute and a second", Duration::from_secs(61), "PT1M1S"),
            ("the last second under an hour", Duration::from_secs(3_599), "PT59M59S"),
            ("one hour", Duration::from_secs(3_600), "PT1H"),
            ("an hour and a second", Duration::from_secs(3_601), "PT1H1S"),
            ("the last second under a day", Duration::from_secs(86_399), "PT23H59M59S"),
            ("one day", Duration::from_secs(86_400), "P1D"),
            ("a day and a second", Duration::from_secs(86_401), "P1DT1S"),
            ("every component at once", Duration::from_secs(90_061), "P1DT1H1M1S"),
            ("a week", Duration::from_secs(604_800), "P7D"),
        ];
        for (case, span, expected) in cases {
            let rendered = iso8601_duration(span);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
            assert!(
                matches_modelled_duration(&rendered),
                "case {case:?}: {rendered:?} is not a modelled Duration"
            );
        }
    }

    /// RULE: the recovery time is the span between the instant the execution started and
    /// the instant it ended, and an execution that has not ended reports none.
    #[test]
    fn the_recovery_time_is_the_span_the_execution_occupied() {
        let start = DateTime::from_millis(1_700_000_000_250);
        // The rows differ along the END of the span: absent, the start itself, and spans of
        // each magnitude the rule covers — including one whose sub-second part is dropped
        // and one whose end precedes its start.
        let cases: [(&str, Option<i64>, Option<&str>); 7] = [
            ("still running", None, None),
            ("ended in the same millisecond", Some(1_700_000_000_250), Some("PT0S")),
            ("ended half a second later", Some(1_700_000_000_750), Some("PT0S")),
            ("ended two seconds later", Some(1_700_000_002_250), Some("PT2S")),
            ("ended five minutes later", Some(1_700_000_300_250), Some("PT5M")),
            ("ended two hours and a minute later", Some(1_700_007_260_250), Some("PT2H1M")),
            ("ended before it started", Some(1_699_999_999_000), Some("PT0S")),
        ];
        for (case, end_millis, expected) in cases {
            let end_time = end_millis.map(DateTime::from_millis);
            let measured = measured_recovery_time(start, end_time);
            assert_eq!(
                measured.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {measured:?}"
            );
        }
    }

    /// Whether `value` is of the form the modelled `Duration` pattern accepts, read the way
    /// the pattern reads it: a `P`, something after it, an optional date part of days and an
    /// optional time part introduced by `T` whose first character is a digit.
    ///
    /// Written here rather than taken from the model because it checks the renderer's OWN
    /// output against the shape of the pattern; nothing a caller sends reaches it.
    fn matches_modelled_duration(value: &str) -> bool {
        let Some(rest) = value.strip_prefix('P') else {
            return false;
        };
        if rest.is_empty() {
            return false;
        }
        let (date, time) = match rest.split_once('T') {
            Some((date, time)) => (date, Some(time)),
            None => (rest, None),
        };
        let components = |part: &str, units: &[char]| {
            let mut remaining = part;
            for unit in units {
                if let Some((count, rest)) = remaining.split_once(*unit) {
                    if count.is_empty() || !count.bytes().all(|byte| byte.is_ascii_digit()) {
                        return false;
                    }
                    remaining = rest;
                }
            }
            remaining.is_empty()
        };
        if !components(date, &['Y', 'M', 'D']) {
            return false;
        }
        match time {
            None => true,
            Some(time) => {
                time.starts_with(|first: char| first.is_ascii_digit())
                    && components(time, &['H', 'M', 'S'])
            }
        }
    }
}
