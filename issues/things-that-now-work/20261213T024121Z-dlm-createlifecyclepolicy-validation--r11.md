Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: 384fa33a104c884b658d5d722857018e74697331

# A cron-driven schedule is accepted at any frequency, although CronExpression documents a 1-hour-to-1-year schedule interval and the crate already computes that span

_Filed: 2026-12-13T02:41:21Z_
_Operation: CreateLifecyclePolicy | Class: validation_

> _Note: this issue was identified against the code base at commit `384fa33a104c884b658d5d722857018e74697331`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A schedule states when to create snapshots in one of two forms, and the crate enforces the documented domain of only one of them.

For the INTERVAL form it enforces `CreateRule$Interval`'s documented value set (`SUPPORTED_CREATE_RULE_INTERVALS` = 1, 2, 3, 4, 6, 8, 12, 24 hours), refusing anything outside it on both write paths. For the CRON form it enforces nothing about the frequency the expression states, even though `CreateRule$CronExpression`'s own documentation bounds it ("The schedule interval must be between 1 hour and 1 year") and even though the crate ALREADY computes that span from the expression: `cron_frequency()` in `src/state/archive_creation_frequency.rs` walks the expression's instants with the `cron`/`chrono` crates and returns the shortest span between two of them.

That span is read on exactly one path — the 28-day archive floor — and that path is gated on the schedule carrying an `ArchiveRule` (`schedule.archive_rule.as_ref()?`). So a schedule whose creation rule states a cron expression that creates snapshots every 5 minutes (or, at the other end, once every 5 years) is accepted and persisted whenever the schedule carries no `ArchiveRule`, and every later read of the policy reports a schedule whose creation frequency the member's own documentation rules out. Nothing in the crate states a reason for leaving this member's own bound unjudged; the module that quotes the sentence quotes it only to derive the frequency reading, and the test that names it uses it to describe its fixtures.

Both write paths are affected and both reach the schedule rules through one helper (`crate::state::schedule_rule_violation`, called from `create_lifecycle_policy.rs:355` and `update_lifecycle_policy.rs:205`), so the gap is one place in the crate for both.

## Evidence

Smithy (`smithy_query(query="doc", shape="CreateRule", member="CronExpression")`):
  "The schedule, as a Cron expression. The schedule interval must be between 1 hour and 1 year."

The crate quotes that very sentence and reads the span off it — services/service-com-amazonaws-dlm-dlm-20180112/src/state/archive_creation_frequency.rs:21-24:
  "//! * the cron form, a `CronExpression` whose \"schedule interval must be between
   //!   1 hour and 1 year\" (`smithy_query(query=\"shape\", shape=\"CreateRule\")`,
   //!   member `CronExpression`), so the frequency it states is the shortest span
   //!   between two of the instants the expression names."

...but the computed span is consumed on one gated path only — src/state/archive_creation_frequency.rs:88-98:
  "pub fn archive_creation_frequency_violation(
       label: &str,
       schedule: &Schedule,
   ) -> Option<InvalidRequestException> {
       schedule.archive_rule.as_ref()?;
       let rule = schedule.create_rule.as_ref()?;
       let floor = ::chrono::TimeDelta::try_days(ARCHIVE_CREATION_FREQUENCY_MIN_DAYS)?;
       let stated = stated_creation_frequency(rule)?;
       (stated.span < floor)"
and src/state/archive_creation_frequency.rs:165:
  "fn cron_frequency(expression: &str) -> Option<::chrono::TimeDelta> {"

The sibling form IS judged against its documented domain — src/state.rs:403-416:
  "/// The values a custom schedule's creation interval supports: `CreateRule$Interval`
   /// is \"the interval between snapshots. The supported values are 1, 2, 3, 4, 6,
   /// 8, 12, and 24\" ... so the SET is enforced here."
  "pub const SUPPORTED_CREATE_RULE_INTERVALS: [i32; 8] = [1, 2, 3, 4, 6, 8, 12, 24];"
called on both write paths — src/ops/create_lifecycle_policy.rs:500-507 ("crate::state::schedule_with_unsupported_create_interval(input.policy_details.as_ref())") and src/ops/update_lifecycle_policy.rs:231-240 (same call) — while no call anywhere judges the cron form's own bound (grep for `cron` in `src/` matches only `state/archive_creation_frequency.rs`).

Test coverage: tests/all/archive_creation_frequency.rs:553-561 walks "the calendar frequencies the grammar states, from an hour (`CronExpression`'s own floor, \"the schedule interval must be between 1 hour and 1 year\") up to a year (its ceiling)" and notes "The expressions that fall short are driven without an `ArchiveRule` too, where they are accepted" — so every fixture already sits inside the documented range and no test exercises a sub-hour or multi-year expression.

## Steps to Reproduce

1. POST /policies with a valid `ExecutionRoleArn`, `Description`, `State`, and `PolicyDetails` for a custom snapshot policy: `ResourceTypes: ["VOLUME"]`, one `TargetTags` entry, and `Schedules: [{"CreateRule": {"CronExpression": "cron(*/5 * * * ? *)"}, "RetainRule": {"Count": 3}}]` (no `ArchiveRule`).
2. Observe HTTP 200 with a `PolicyId`: the schedule creates a snapshot every 5 minutes, although `CreateRule$CronExpression` documents "The schedule interval must be between 1 hour and 1 year".
3. GET /policies/{PolicyId} and observe the stored schedule reported back with that expression.
4. Repeat with `"CronExpression": "cron(0 0 1 1 ? 2030,2035)"` (a 5-year interval) and observe it is accepted too.
5. Contrast: add `"ArchiveRule": {"RetainRule": {"RetentionArchiveTier": {"Count": 3}}}` to the same schedule and observe the 5-minute expression IS refused with `InvalidRequestException` — the crate computed the same span on that path (src/state/archive_creation_frequency.rs:88-98).
6. Contrast: send the interval form instead (`"CreateRule": {"Interval": 5, "IntervalUnit": "HOURS"}`) and observe `InvalidRequestException` from `schedule_with_unsupported_create_interval` — the other form's documented domain is enforced.
