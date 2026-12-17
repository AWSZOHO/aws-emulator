Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: e306224a56ec5bbfd5eb035f702d680372c17b63

# A schedule that retains for 0 days bounds its DeprecateRule at nothing, so an over-long deprecation period is accepted — while the COUNT half of the same check refuses the same case

_Filed: 2026-12-17T23:04:44Z_
_Operation: CreateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `e306224a56ec5bbfd5eb035f702d680372c17b63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeprecateRule$Interval` documents "The period must be less than or equal to the schedule's retention period", and the crate enforces exactly that in `schedule_deprecation_violation` (src/state/deprecate_magnitude.rs). The two halves of that one function read the schedule's retention TWO different ways:

* the COUNT half reads `retain_rule.count` RAW, so a retention count of `0` really bounds the deprecation at 0 and a `DeprecateRule.Count` of 5 beside it is refused;
* the PERIOD half reads `stated_period(retain_rule.interval, ..)`, which funnels the value through `stated_interval` — the crate's "an Interval equal to the materialized filler states nothing" reading — so a retention interval of `0` yields `None`, `period_refused_against` short-circuits on `retained?`, and the bound disappears entirely.

An age-based retention of `0` is NOT an unstated retention in this crate: `StandardTierRetainRuleInterval` is `@range(min: 0)`, the crate's own retention-floor check reads that member raw (`rule.interval.unwrap_or(UNSET_RULE_INTERVAL)`) precisely so that "only an interval of 0 falls short of it", and an existing test pins `RetainRule {"Interval": 0, "IntervalUnit": "DAYS"}` as an ACCEPTED "age-based retention at the floor of its range".

So a schedule that retains its AMIs for 0 days and deprecates them after 5 days is created and stored, although the deprecation period plainly exceeds the schedule's retention period — while the very same schedule stating a retention of 3 DAYS and a deprecation of 5 DAYS is refused, and the count-form equivalent (retention count 0, deprecate count 5) is refused too. Both write paths run this check (`schedule_rule_violation`), so the same configuration is also accepted by `UpdateLifecyclePolicy`.

The module's own justification for dropping the bound does not cover this case: it is written for a schedule that states NO retention rule at all, not for one that states a retention of zero.

## Evidence

The Smithy sentence the rule implements — `smithy_query(query="doc", shape="DeprecateRule", member="Interval")`:
"If the schedule has an age-based retention rule, this parameter specifies the period after which to deprecate AMIs created by the schedule. The period must be less than or equal to the schedule's retention period, and it can't be greater than 10 years."

The two readings inside ONE function — `src/state/deprecate_magnitude.rs:101-116`:
```
    // A retention stated beside the deprecation is what bounds it; a schedule
    // stating none states no bound for it.
    let retain_rule: &RetainRule = schedule.retain_rule.as_ref()?;
    if let (Some(deprecated), Some(retained)) = (rule.count, retain_rule.count) {
        if deprecated > retained {
            return Some(count_refused(label, "DeprecateRule.Count", deprecated, retained));
        }
    }
    let retained = stated_period(retain_rule.interval, retain_rule.interval_unit.as_deref());
    period_refused_against(
        label,
        "DeprecateRule.Interval",
        deprecated.as_ref(),
        SCHEDULE_RETENTION,
        retained.as_ref(),
    )
```
The count comparison uses `retain_rule.count` as it stands; the period comparison goes through `stated_period`, which drops a zero — `src/state/documented_period.rs:70-76`:
```
pub(super) fn stated_period<'a>(
    interval: Option<i32>,
    unit: Option<&'a str>,
) -> Option<Period<'a>> {
    let interval = stated_interval(interval)?;
```
with `stated_interval` filtering exactly the value 0 — `src/state.rs:397-399`:
```
fn stated_interval(interval: Option<i32>) -> Option<i32> {
    interval.filter(|value| *value != UNSET_RULE_INTERVAL)
}
```
and the bound then vanishing — `src/state/deprecate_magnitude.rs:175-183`:
```
fn period_refused_against(
...
    let (deprecated, retained) = (deprecated?, retained?);
```

The SAME member read raw by the crate's sibling retention rule, which treats 0 as a stated retention of zero — `src/state.rs:3653-3667`:
```
        RuleForm::Interval => {
            // The floor is stated in DAYS ("a retention interval of 1 day or
            // more"), and every `RetentionIntervalUnitValues` member is at least
            // a day long, so an interval of 1 or more in ANY unit meets it and
            // only an interval of 0 falls short of it.
...
                rule.interval.unwrap_or(UNSET_RULE_INTERVAL),
```

The model permits the value, so it is not a filler a request cannot send — `smithy_query(query="shape", shape="RetainRule")`: `"Interval": {"target": "StandardTierRetainRuleInterval", "range": {"min": 0}}`.

The module's justification, which speaks only of an ABSENT retention rule — `src/state/deprecate_magnitude.rs:38-41`:
```
//! A deprecation is bounded only by a retention that is STATED beside it: a copy
//! rule carrying no retention rule, or a schedule stating none, publishes no
//! period for the deprecation to be measured against
```

Test coverage: `tests/all/policy_configuration_validation.rs:940-951` pins the retention value this gap hangs on as ACCEPTED —
```
        RuleCase {
            // "If you specify an ArchiveRule for the schedule, then you can
            // specify a retention interval of 0 days": the interval's own
            // floor is a value the age-based mode admits.
            case: "age-based retention at the floor of its range",
            schedule: json!({
                "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
                "RetainRule": {"Interval": 0, "IntervalUnit": "DAYS"},
            }),
            required: &[],
            both_forms: false,
        },
```
and no row anywhere in the suite pairs a zero-day retention with a `DeprecateRule`, so nothing pins the acceptance this issue reports.

## Steps to Reproduce

1. POST /policies (SigV4-signed for dlm) with a valid ExecutionRoleArn, Description "deprecate bound", State ENABLED and PolicyDetails {"PolicyType": "IMAGE_MANAGEMENT", "ResourceTypes": ["VOLUME"], "TargetTags": [{"Key": "backup", "Value": "daily"}], "Schedules": [{"Name": "daily", "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"}, "RetainRule": {"Interval": 3, "IntervalUnit": "DAYS"}, "DeprecateRule": {"Interval": 5, "IntervalUnit": "DAYS"}}]} — refused with InvalidRequestException "The parameter DeprecateRule.Interval in schedule {daily} was 5 DAYS. The period must be less than or equal to the schedule's retention period, which is 3 DAYS."
2. Send the same request with the schedule's RetainRule changed to {"Interval": 0, "IntervalUnit": "DAYS"} (a retention the crate's own test pins as accepted) and the DeprecateRule left at {"Interval": 5, "IntervalUnit": "DAYS"} — accepted with HTTP 200 and a PolicyId, although 5 days is not less than or equal to the schedule's 0-day retention period
3. GET /policies/{PolicyId} and observe the stored schedule reports RetainRule.Interval 0 beside DeprecateRule.Interval 5
4. For contrast, send the count-form equivalent — RetainRule {"Count": 0} with DeprecateRule {"Count": 5} — and observe it IS refused ("The count must be less than or equal to the schedule's retention count, which is 0."), so one half of src/state/deprecate_magnitude.rs:104-116 enforces the bound at a zero retention and the other half does not
5. PATCH /policies/{PolicyId} with the same zero-retention/5-day-deprecation PolicyDetails and observe UpdateLifecyclePolicy accepts it too, both write paths running the check through crate::state::schedule_rule_violation
