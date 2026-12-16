Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 0c8e93b0bef7fe89ed5ce6a801280a18b22b1c0f

# The "startedAt only for IN_PROGRESS/COMPLETED, completedAt only for COMPLETED" rule is written three times in this crate: once in the handler and twice in the suites that pin it

_Filed: 2026-12-16T08:46:42Z_
_Operation: GetAccountActivity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0c8e93b0bef7fe89ed5ce6a801280a18b22b1c0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Which of an activity's two lifecycle timestamps `GetAccountActivity` reports is decided by one rule — `startedAt` is reported only for an IN_PROGRESS or COMPLETED activity, `completedAt` only for a COMPLETED one. That rule is COMPUTED in three places in this crate: once in the handler, and once more, as the same two boolean expressions over the same two `ActivityStatus` constants, in each of the two suites that pin it. `crate::state::Activity` — the row both activity readers read, and the crate's declared single source of truth for one activity ("one row is the single source of truth for an activity", state.rs:290-292) — exposes no accessor for it, even though this crate already keeps its other per-row readings there (`Activity::reward_union`, `UsageRecord::dimension_value`, `UsageRecord::usage_percentage`, `DimensionValue::matches`, `LocalizedText::in_language`), each documented as "this crate's one statement of …" precisely so the suites that pin them call them instead of restating them.

Because the copies are independent, a change to which statuses report which timestamp has to be made in three places; the two test copies would keep asserting the OLD rule and so would not catch a handler that changed only one of the two branches (e.g. a handler that began reporting `startedAt` for EXPIRING rows would still have to be caught by a third edit, not by the suites). The seeded catalog also restates the rule in prose beside the EXPIRING row (state.rs:1508-1509, "Stored, but `GetAccountActivity` reports `startedAt` only for an IN_PROGRESS or COMPLETED activity, so this row's is withheld"), which is the comment that has to be kept true by hand.

Fix shape: state the rule once on `crate::state::Activity` (a pair of accessors answering whether the row's status reports `startedAt` / `completedAt`), have the handler filter through it, and have both suites ask it instead of recomputing the two comparisons. Every response byte and every existing assertion stays exactly as it is: this is the same consolidation the crate already made for the MatchOption comparison, the USAGE_PERCENTAGE computation and the LanguageCode primary subtag.

## Evidence

Copy 1 — the handler (`services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_account_activity.rs:214-221`, then 234-235):
```rust
        // `startedAt` appears only for an activity in the IN_PROGRESS or
        // COMPLETED state, and `completedAt` only for a COMPLETED one, so the
        // timestamps reported never contradict the status reported beside them.
        let started = matches!(
            activity.status.as_str(),
            crate::state::ACTIVITY_STATUS_IN_PROGRESS | crate::state::ACTIVITY_STATUS_COMPLETED
        );
        let completed = activity.status == crate::state::ACTIVITY_STATUS_COMPLETED;
...
            started_at: activity.started_at.filter(|_| started),
            completed_at: activity.completed_at.filter(|_| completed),
```

Copy 2 — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs:706-717` (test `activity_detail_agrees_with_its_summary`):
```rust
        let status = text(&detail, "status");
        let may_have_started =
            status == ACTIVITY_STATUS_IN_PROGRESS || status == ACTIVITY_STATUS_COMPLETED;
        assert!(
            may_have_started || detail["startedAt"].is_null(),
...
            status == ACTIVITY_STATUS_COMPLETED || detail["completedAt"].is_null(),
```

Copy 3 — `services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/date_time_wire_form.rs:188-202` (test `every_activity_date_time_member_is_an_rfc_3339_string_naming_the_stored_instant`), which even names the handler as the owner of the rule it is restating:
```rust
            // `expiresAt` is reported for every row; `startedAt` only for an activity
            // that has started and `completedAt` only for a completed one, which is the
            // handler's own rule — so a member the status withholds is checked to be
            // absent rather than to be a string.
            let expected: [(&str, Option<i64>); 3] = [
                ("expiresAt", Some(expires_at_millis)),
                (
                    "startedAt",
                    (status == ACTIVITY_STATUS_IN_PROGRESS || status == ACTIVITY_STATUS_COMPLETED)
                        .then_some(started_at_millis),
                ),
                (
                    "completedAt",
                    (status == ACTIVITY_STATUS_COMPLETED).then_some(completed_at_millis),
                ),
            ];
```

The crate's own convention this breaks, from a sibling per-row reading in the SAME state module (`src/state.rs:344-349`): "This crate's one statement of the value the `USAGE_PERCENTAGE` dimension compares: … the suites that pin those comparisons call it here instead of restating it." The row type that would carry the accessor is `Activity` (`src/state.rs:290-320`), which already exposes `reward_union` for exactly this reason and holds `started_at`/`completed_at` beside `status`.

Test coverage that must stay green and unchanged: `tests/all/free_tier.rs::activity_detail_agrees_with_its_summary` and `tests/all/date_time_wire_form.rs::every_activity_date_time_member_is_an_rfc_3339_string_naming_the_stored_instant` (both exercise every seeded row, whose statuses span the whole `ActivityStatus` enum, including the EXPIRING row that stores a `started_at` the handler withholds, `src/state.rs:1504-1511`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/get_account_activity.rs and read lines 214-221: the handler computes `started` and `completed` from the row's `ActivityStatus`.
2. Open services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/free_tier.rs lines 706-717: the same two comparisons against ACTIVITY_STATUS_IN_PROGRESS / ACTIVITY_STATUS_COMPLETED are recomputed.
3. Open services/service-com-amazonaws-freetier-awsfreetierservice/tests/all/date_time_wire_form.rs lines 188-202: the same two comparisons are recomputed a third time, under a comment calling the rule "the handler's own rule".
4. grep the crate for an accessor stating the rule once (e.g. `rg 'fn reports_started_at|fn reports_completed_at' services/service-com-amazonaws-freetier-awsfreetierservice`): there is none, while `src/state.rs` holds `Activity::reward_union`, `UsageRecord::usage_percentage`, `UsageRecord::dimension_value`, `DimensionValue::matches` and `LocalizedText::in_language` as the crate's single statements of their rules, each documented as what the suites call instead of restating.
