Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 98fe323d7b9a365fbb28bd5c2b00d0ed10a655c9

# The ruleRevision optimistic-concurrency check is open-coded in all four rule mutations instead of being stated once

_Filed: 2026-12-16T06:14:06Z_
_Operation: DeleteAutomationRule | Class: maintainability_

> _Note: this issue was identified against the code base at commit `98fe323d7b9a365fbb28bd5c2b00d0ed10a655c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Four handlers of this crate implement the same rule — "a request whose `ruleRevision` is not the stored one is refused with `InvalidParameterValueException` reporting the stored revision" — by writing the comparison and the error construction out in full. The message itself is already single-homed in `crate::state::revision_mismatch_message`, but the DECISION (which comparison, and which error class carries it) is written four times, so the copies can drift: one of them could start comparing against a re-read rule, stop reporting the current revision, or be moved to a different point in its handler without the others following.

Everywhere else this crate states a cross-handler rule exactly once in `state.rs` and has each handler call it — `rule_form_violation`, `tag_list_violation`, `organization_configuration_violation`, `account_ids_violation`, `empty_value_list_violation`, `filters_violation`, `preview_selection_violation` — and `rule_form_violation`'s own doc says why: the order and the wording are "fixed HERE rather than in each handler". The revision check is the one such rule that has no home.

The fix is a single `revision_violation(stored, requested) -> Option<String>` beside the message it already shares, called from the four handlers at exactly the point each one checks today. Every response and every existing test stays byte-identical: the comparison, the error class and the message are unchanged.

## Evidence

The same rule, four times.

services/.../src/ops/update_automation_rule.rs:373-377:
```
        if stored_revision != input.rule_revision {
            return Err(invalid_parameter(crate::state::revision_mismatch_message(
                stored_revision,
            )));
        }
```
services/.../src/ops/delete_automation_rule.rs:232-241:
```
        if rule.rule_revision != input.rule_revision {
            return Err(
                DeleteAutomationRuleErrorModeled::InvalidParameterValueException(
                    InvalidParameterValueException {
                        message: Some(crate::state::revision_mismatch_message(rule.rule_revision)),
                    },
                )
                .into(),
            );
        }
```
services/.../src/ops/tag_resource.rs:271-275:
```
        if rule.rule_revision != input.rule_revision {
            return Err(invalid_parameter(crate::state::revision_mismatch_message(
                rule.rule_revision,
            )));
        }
```
services/.../src/ops/untag_resource.rs:268-272:
```
        if rule.rule_revision != input.rule_revision {
            return Err(invalid_parameter(crate::state::revision_mismatch_message(
                rule.rule_revision,
            )));
        }
```

The convention the crate states for exactly this situation — services/.../src/state.rs:3182-3190 (`rule_form_violation`):
```
/// The members are judged in ONE order, fixed HERE rather than in each handler:
/// ... two handlers applying the same rules in different
/// orders word the same refusal differently, which is what homing both the
/// wording and the order in this module prevents.
```
and services/.../src/state.rs:964-967:
```
// Every client error this service raises is worded HERE, so the body a caller
// parses is built in one place and two handlers raising the same error cannot
// word it differently.
```

Tests that cover the behaviour and must stay unchanged: `tests/all/error_payloads.rs:110` `a_stale_revision_rejection_reports_the_current_revision`, `tests/all/error_payloads.rs:195` `the_loser_of_a_revision_race_is_told_the_winning_revision`, `tests/all/automation_rule_lifecycle.rs:774` `update_applies_only_what_it_carries_and_is_revision_checked`, `tests/all/automation_rule_lifecycle.rs:1180` `delete_is_revision_checked_and_observable`, `tests/all/automation_event_and_tagging.rs:481` `untag_is_revision_checked_and_repeatable`, `tests/all/rule_change_stamps.rs:129-179`.

## Steps to Reproduce

1. Open src/ops/delete_automation_rule.rs:232, src/ops/update_automation_rule.rs:373, src/ops/tag_resource.rs:271 and src/ops/untag_resource.rs:268 — four copies of `rule_revision != input.rule_revision` each building the same `InvalidParameterValueException` from `crate::state::revision_mismatch_message`.
2. Compare with src/state.rs:3197 `rule_form_violation`, src/state.rs:3100 `tag_list_violation`, src/state.rs:930 `filters_violation` — every other rule two or more handlers share is stated once in state.rs and called from the handlers.
3. Note src/state.rs:3182-3190, which states that homing a shared rule (not just its wording) in state.rs is this crate's convention.
4. Fold the four copies into one `revision_violation` helper beside `revision_mismatch_message` and re-run the suites named above: responses and assertions are unchanged.
