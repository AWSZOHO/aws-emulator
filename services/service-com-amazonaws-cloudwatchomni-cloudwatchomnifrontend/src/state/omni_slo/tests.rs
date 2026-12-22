// SPDX-License-Identifier: CC0-1.0

//! Tables over the rules the SLO record and its validators implement: the SLI
//! combinations, the objective's published bounds, the calendar-unit pairing, the alert
//! rule's completeness and threshold ordering, and the state sort order.

use super::*;
use crate::ops::types::{
    SliEvents, SliPeriodCondition, SliPeriods, SloBurnRateCondition, SloCalendarWindow,
    SloErrorBudgetCondition, SloRollingWindow,
};

/// An `AlertRuleQuery` in a language the model admits.
fn query() -> AlertRuleQuery {
    AlertRuleQuery {
        language: "SQL".to_string(),
        expression: "SELECT count(*) FROM requests".to_string(),
    }
}

/// The same, for the PERIOD query of a time-slice SLI: its range comes from the period,
/// which the expression names with [`PERIOD_INTERVAL_PLACEHOLDER`].
fn period_query() -> AlertRuleQuery {
    AlertRuleQuery {
        language: "SQL".to_string(),
        expression: format!(
            "SELECT avg(latency_ms) FROM requests WHERE ts > now() - {PERIOD_INTERVAL_PLACEHOLDER}"
        ),
    }
}

/// An objective every rule admits, so an SLI case is judged on its SLI alone.
fn objective() -> SloObjective {
    SloObjective {
        target: 99.9,
        warning_budget_consumed_ratio: None,
        time_window: SloTimeWindow::Rolling(SloRollingWindow { days: 28 }),
    }
}

/// RULE: an events SLI carries exactly one of `good` and `bad` beside `total`, and a
/// periods SLI exactly one of `good` and `bad`.
#[test]
fn an_sli_names_exactly_one_of_its_two_optional_halves() {
    let condition = SliPeriodCondition {
        comparator: "LT".to_string(),
        threshold: 0.5,
    };
    // Rows span the four combinations of the two optional members, for each of the
    // two `Sli` variants the model declares
    // (`smithy_query(query="shape",shape="Sli")`).
    for (case, sli, admitted) in [
        (
            "events with good alone",
            Sli::Events(SliEvents {
                good: Some(query()),
                bad: None,
                total: query(),
            }),
            true,
        ),
        (
            "events with bad alone",
            Sli::Events(SliEvents {
                good: None,
                bad: Some(query()),
                total: query(),
            }),
            true,
        ),
        (
            "events with both",
            Sli::Events(SliEvents {
                good: Some(query()),
                bad: Some(query()),
                total: query(),
            }),
            false,
        ),
        (
            "events with neither",
            Sli::Events(SliEvents {
                good: None,
                bad: None,
                total: query(),
            }),
            false,
        ),
        (
            "periods with good alone",
            Sli::Periods(SliPeriods {
                period_minutes: Some(5),
                query: period_query(),
                good: Some(condition.clone()),
                bad: None,
            }),
            true,
        ),
        (
            "periods with bad alone",
            Sli::Periods(SliPeriods {
                period_minutes: None,
                query: period_query(),
                good: None,
                bad: Some(condition.clone()),
            }),
            true,
        ),
        (
            "periods with both",
            Sli::Periods(SliPeriods {
                period_minutes: None,
                query: period_query(),
                good: Some(condition.clone()),
                bad: Some(condition.clone()),
            }),
            false,
        ),
        (
            "periods with neither",
            Sli::Periods(SliPeriods {
                period_minutes: None,
                query: period_query(),
                good: None,
                bad: None,
            }),
            false,
        ),
    ] {
        let rejection = slo_definition_rejection(Some(&sli), Some(&objective()));
        assert_eq!(
            rejection.is_none(),
            admitted,
            "case {case:?}: expected admitted={admitted}, got {rejection:?}"
        );
    }
}

/// RULE: a target is a percentage above 0 and below 100 with at most three decimal
/// places, and a rolling window is one of the published lengths.
#[test]
fn an_objective_is_admitted_only_inside_its_published_bounds() {
    let sli = Sli::Events(SliEvents {
        good: Some(query()),
        bad: None,
        total: query(),
    });
    // Rows walk each published bound of `SloObjective.target` (`>0`, `<100`, three
    // decimals) and of `SloRollingWindow.days` ({1, 7, 28, 30}) and one value past
    // each, including a window length the issue cites nowhere.
    for (case, target, days, admitted) in [
        ("the documented example target", 99.9, 28, true),
        ("the smallest useful target", 0.001, 1, true),
        ("a target just under the upper bound", 99.999, 30, true),
        ("a target at the lower bound", 0.0, 7, false),
        ("a target at the upper bound", 100.0, 7, false),
        ("a target past the upper bound", 100.5, 7, false),
        ("a target with four decimal places", 99.9999, 7, false),
        ("a window length between two admitted ones", 99.9, 14, false),
        ("a window length of zero days", 99.9, 0, false),
    ] {
        let objective = SloObjective {
            target,
            warning_budget_consumed_ratio: None,
            time_window: SloTimeWindow::Rolling(SloRollingWindow { days }),
        };
        let rejection = slo_definition_rejection(Some(&sli), Some(&objective));
        assert_eq!(
            rejection.is_none(),
            admitted,
            "case {case:?}: expected admitted={admitted}, got {rejection:?}"
        );
    }
}

/// RULE: `weekStartDay` is admitted only beside a WEEK calendar unit, and only as one
/// of the days the model enumerates.
#[test]
fn a_calendar_window_admits_a_week_start_day_only_for_a_week_unit() {
    let sli = Sli::Events(SliEvents {
        good: Some(query()),
        bad: None,
        total: query(),
    });
    // Rows span `SloCalendarUnit` [WEEK, MONTH] against an absent day, an enumerated
    // day the model lists and one it does not
    // (`smithy_query(query="shape",shape="SloWeekDay")`).
    for (case, unit, day, admitted) in [
        ("a week with no day", "WEEK", None, true),
        ("a week starting on an enumerated day", "WEEK", Some("SUNDAY"), true),
        ("a week starting on a day the model does not list", "WEEK", Some("Sunday"), false),
        ("a month with no day", "MONTH", None, true),
        ("a month naming a day", "MONTH", Some("MONDAY"), false),
        ("a unit the model does not list", "QUARTER", None, false),
    ] {
        let objective = SloObjective {
            target: 99.0,
            warning_budget_consumed_ratio: None,
            time_window: SloTimeWindow::Calendar(SloCalendarWindow {
                unit: unit.to_string(),
                week_start_day: day.map(str::to_string),
                time_zone: None,
            }),
        };
        let rejection = slo_definition_rejection(Some(&sli), Some(&objective));
        assert_eq!(
            rejection.is_none(),
            admitted,
            "case {case:?}: expected admitted={admitted}, got {rejection:?}"
        );
    }
}

/// RULE: an SLO alert rule carries an SLO, a condition and an evaluation, and its
/// condition keeps at least one ordered threshold.
#[test]
fn an_slo_alert_rule_is_complete_and_its_thresholds_are_ordered() {
    let evaluation = crate::ops::types::AlertEvaluation {
        interval_seconds: 300,
        pending_duration_seconds: None,
        recovery_duration_seconds: None,
    };
    let burn_rate = |window: i32, short: Option<i32>, warning, critical| {
        SloAlertCondition::burnRate(SloBurnRateCondition {
            window_minutes: window,
            short_window_minutes: short,
            warning_threshold: warning,
            critical_threshold: critical,
        })
    };
    let error_budget = |warning, critical| {
        SloAlertCondition::errorBudget(SloErrorBudgetCondition {
            warning_threshold: warning,
            critical_threshold: critical,
        })
    };
    // Rows span the two `SloAlertCondition` members, each required member of
    // `SloRule` left out in turn, the burn-rate window granularity and the threshold
    // ordering both conditions state.
    for (case, rule, admitted) in [
        (
            "a complete burn-rate rule",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(burn_rate(60, Some(5), Some(2.0), Some(10.0))),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            true,
        ),
        (
            "a complete error-budget rule",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(error_budget(None, Some(1.0))),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            true,
        ),
        (
            "a rule naming no SLO",
            SloRule {
                slo_id: None,
                condition: Some(error_budget(Some(0.5), None)),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "a rule carrying no condition",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: None,
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "a rule carrying no evaluation",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(error_budget(Some(0.5), None)),
                evaluation: None,
                no_data: None,
            },
            false,
        ),
        (
            "a burn-rate window off the 5-minute grid",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(burn_rate(61, None, Some(2.0), None)),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "a short window at least as long as the window",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(burn_rate(60, Some(60), Some(2.0), None)),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "a condition keeping no tier",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(error_budget(None, None)),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "an error-budget threshold past its upper bound",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(error_budget(None, Some(1.5))),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "a critical threshold at or below the warning one",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(error_budget(Some(0.5), Some(0.5))),
                evaluation: Some(evaluation.clone()),
                no_data: None,
            },
            false,
        ),
        (
            "an evaluation interval the model does not publish",
            SloRule {
                slo_id: Some("0".repeat(32)),
                condition: Some(error_budget(Some(0.5), None)),
                evaluation: Some(crate::ops::types::AlertEvaluation {
                    interval_seconds: 45,
                    pending_duration_seconds: None,
                    recovery_duration_seconds: None,
                }),
                no_data: None,
            },
            false,
        ),
    ] {
        let rejection = slo_rule_rejection(&rule);
        assert_eq!(
            rejection.is_none(),
            admitted,
            "case {case:?}: expected admitted={admitted}, got {rejection:?}"
        );
    }
}

/// RULE: the state sort ranks CRITICAL above WARNING above NODATA above OK.
#[test]
fn the_state_rank_follows_the_published_descending_order() {
    // Rows span every `SloState` the model enumerates, plus the absent state.
    let ranked: Vec<u8> = ["CRITICAL", "WARNING", "NODATA", "OK"]
        .iter()
        .map(|value| {
            slo_state_rank(Some(&SloStateInfo {
                value: (*value).to_string(),
                no_data_reason: None,
                transitioned_at: None,
                state_transition_measurement: None,
            }))
        })
        .collect();
    assert_eq!(
        ranked,
        vec![3, 2, 1, 0],
        "case {:?}: expected the published descending order, got {ranked:?}",
        "every enumerated state"
    );
    let absent = slo_state_rank(None);
    assert_eq!(
        absent, 0,
        "case {:?}: expected an unmeasured SLO to rank lowest, got {absent}",
        "no state at all"
    );
}

/// RULE: a time-slice SLI's period query takes its evaluation range from the PERIOD, which
/// its expression names with the interval placeholder — an expression that carries none is
/// refused, naming the member path and the placeholder.
#[test]
fn a_period_query_takes_its_range_from_the_period() {
    // Rows span both query languages `QueryLanguage` declares
    // (`smithy_query(query="shape",shape="QueryLanguage")`: SQL, PROMQL) against an
    // expression that fixes a range of its own, one that fixes none at all, and one that
    // leaves the range to the placeholder — including the placeholder inside a longer
    // expression and beside a range the expression also writes.
    for (case, language, expression, admitted) in [
        (
            "a PromQL range selector of its own",
            "PROMQL",
            "avg(rate(queue_wait_seconds_sum[5m]))".to_string(),
            false,
        ),
        (
            "a PromQL expression fixing no range at all",
            "PROMQL",
            "avg(queue_wait_seconds)".to_string(),
            false,
        ),
        (
            "a PromQL range left to the placeholder",
            "PROMQL",
            format!("avg(rate(queue_wait_seconds_sum[{PERIOD_INTERVAL_PLACEHOLDER}]))"),
            true,
        ),
        (
            "a SQL expression fixing no range at all",
            "SQL",
            "SELECT avg(latency_ms) FROM requests".to_string(),
            false,
        ),
        (
            "a SQL window bounded by the placeholder",
            "SQL",
            format!(
                "SELECT avg(latency_ms) FROM requests WHERE ts > now() - \
                 {PERIOD_INTERVAL_PLACEHOLDER} GROUP BY 1"
            ),
            true,
        ),
    ] {
        let sli = Sli::Periods(SliPeriods {
            period_minutes: Some(1),
            query: AlertRuleQuery {
                language: language.to_string(),
                expression: expression.clone(),
            },
            good: None,
            bad: Some(SliPeriodCondition {
                comparator: "GTE".to_string(),
                threshold: 2.0,
            }),
        });
        let rejection = slo_definition_rejection(Some(&sli), Some(&objective()));
        assert_eq!(
            rejection.is_none(),
            admitted,
            "case {case:?}: expected admitted={admitted} for {expression:?}, got {rejection:?}"
        );
        if !admitted {
            assert_eq!(
                rejection.as_deref(),
                Some("sli.periods.query.expression must contain $__interval"),
                "case {case:?}: expected the refusal to name the member path and the \
                 placeholder, got {rejection:?}"
            );
        }
    }
}

/// RULE: a member the model documents a DEFAULT for is materialised with that default when
/// the request omits it, and a value the request supplied is kept as it was written.
#[test]
fn a_definition_materializes_the_defaults_the_model_documents() {
    // Rows span every member of a definition whose model doc states a default
    // (`smithy_query(query="shape",shape="SloCalendarWindow,SliPeriods")`:
    // `timeZone` "Defaults to UTC", `weekStartDay` "Allowed only when the unit is WEEK.
    // Defaults to MONDAY", `periodMinutes` "Defaults to 1"), each omitted and each supplied,
    // and the calendar unit the day does not belong to.
    for (case, unit, day, zone, minutes, expected_day, expected_zone, expected_minutes) in [
        (
            "a week window naming neither default",
            "WEEK",
            None,
            None,
            None,
            Some("MONDAY"),
            Some("UTC"),
            Some(1),
        ),
        (
            "a week window naming both",
            "WEEK",
            Some("SUNDAY"),
            Some("Europe/London"),
            Some(5),
            Some("SUNDAY"),
            Some("Europe/London"),
            Some(5),
        ),
        (
            "a week window naming only the day",
            "WEEK",
            Some("THURSDAY"),
            None,
            None,
            Some("THURSDAY"),
            Some("UTC"),
            Some(1),
        ),
        (
            "a month window, which carries no day to default",
            "MONTH",
            None,
            None,
            Some(1),
            None,
            Some("UTC"),
            Some(1),
        ),
        (
            "a month window naming its zone",
            "MONTH",
            None,
            Some("Australia/Sydney"),
            None,
            None,
            Some("Australia/Sydney"),
            Some(1),
        ),
    ] {
        let mut sli = Sli::Periods(SliPeriods {
            period_minutes: minutes,
            query: period_query(),
            good: None,
            bad: Some(SliPeriodCondition {
                comparator: "GT".to_string(),
                threshold: 250.0,
            }),
        });
        let mut objective = SloObjective {
            target: 99.0,
            warning_budget_consumed_ratio: None,
            time_window: SloTimeWindow::Calendar(SloCalendarWindow {
                unit: unit.to_string(),
                week_start_day: day.map(str::to_string),
                time_zone: zone.map(str::to_string),
            }),
        };
        materialize_definition_defaults(Some(&mut sli), Some(&mut objective));

        let SloTimeWindow::Calendar(window) = &objective.time_window else {
            panic!("case {case:?}: the window stays the calendar window it was written as");
        };
        assert_eq!(
            (window.week_start_day.as_deref(), window.time_zone.as_deref()),
            (expected_day, expected_zone),
            "case {case:?}: expected ({expected_day:?}, {expected_zone:?}), got {window:?}"
        );
        let Sli::Periods(periods) = &sli else {
            panic!("case {case:?}: the SLI stays the time-slice SLI it was written as");
        };
        assert_eq!(
            periods.period_minutes, expected_minutes,
            "case {case:?}: expected periodMinutes {expected_minutes:?}, got {:?}",
            periods.period_minutes
        );
    }

    // A rolling window documents no default of its own, so nothing is written into one, and
    // an events SLI carries no period to default either.
    let mut sli = Sli::Events(SliEvents {
        good: Some(query()),
        bad: None,
        total: query(),
    });
    let mut objective = objective();
    materialize_definition_defaults(Some(&mut sli), Some(&mut objective));
    assert_eq!(
        format!("{:?}", (&sli, &objective.time_window)),
        format!(
            "{:?}",
            (
                &Sli::Events(SliEvents {
                    good: Some(query()),
                    bad: None,
                    total: query(),
                }),
                &SloTimeWindow::Rolling(SloRollingWindow { days: 28 })
            )
        ),
        "case {:?}: expected the definition to stay as written, got {sli:?} and {:?}",
        "an events SLI over a rolling window",
        objective.time_window
    );
}
