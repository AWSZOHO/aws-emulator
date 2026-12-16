Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 98fe323d7b9a365fbb28bd5c2b00d0ed10a655c9

# The optimistic-concurrency rejection census names "both operations that take the revision" when four do, leaving TagResource's stale-revision body asserted by nothing

_Filed: 2026-12-16T06:14:06Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `98fe323d7b9a365fbb28bd5c2b00d0ed10a655c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`error_payloads.rs` declares itself the suite for "The BODY of every client error this service raises", and its optimistic-concurrency rule states that a stale `ruleRevision` is refused "on both operations that take the revision as an optimistic-concurrency token". Its table accordingly covers only `UpdateAutomationRule` and `DeleteAutomationRule`.

The crate itself says four operations take that token, and four handlers apply exactly that check with exactly that message: `UpdateAutomationRule`, `DeleteAutomationRule`, `TagResource` and `UntagResource`. `not_found_wording.rs` spells the family out as "The four mutations of a rule ... (`revision` is the optimistic-concurrency token every one of them requires)", and both tagging handlers carry their own comment naming the revision "the rule's optimistic-concurrency token" immediately above the comparison.

So the census under-counts by two, and the consequence is concrete: `UntagResource`'s stale-revision refusal is at least partly pinned (`untag_is_revision_checked_and_repeatable` asserts the body merely *contains* the current revision), while `TagResource`'s stale-revision refusal is pinned by NO test at all — the exact sentence `revision_mismatch_message` produces is asserted only inside the two-operation table of `error_payloads.rs`. A future change to `TagResource`'s refusal (its status, its error code, or the revision it reports) would break nothing.

## Evidence

The claim — services/.../tests/all/error_payloads.rs:3 and :104-108:
```
//! The BODY of every client error this service raises.
...
/// A `ruleRevision` that is not the rule's current one is refused with a message
/// stating the CURRENT revision — on both operations that take the revision as
/// an optimistic-concurrency token, whatever the rejected value is and however
/// far the rule has moved on.
```
and the table under it, error_payloads.rs:112-121, names only two operations:
```
    let cases: [(&str, &str, i64, i64); 8] = [
        ("update-one-behind", "UpdateAutomationRule", 1, 1),
        ...
        ("delete-revision-past-the-current", "DeleteAutomationRule", 2, 99),
    ];
```

The crate's own count — services/.../tests/all/not_found_wording.rs:47-48:
```
/// The four mutations of a rule, each sent exactly the members it models
/// (`revision` is the optimistic-concurrency token every one of them requires).
```

The two omitted handlers apply the same check — services/.../src/ops/tag_resource.rs:266-275:
```
        // "This ensures you're tagging the correct version of the rule": the
        // revision is the rule's optimistic-concurrency token, so a request
        // carrying another one is refused rather than applied to whatever the
        // rule has become. The rejection states the CURRENT revision, which is
        // what a caller needs to re-read and retry.
        if rule.rule_revision != input.rule_revision {
            return Err(invalid_parameter(crate::state::revision_mismatch_message(
                rule.rule_revision,
            )));
        }
```
services/.../src/ops/untag_resource.rs:263-272:
```
        // "This ensures you're untagging the correct version of the rule": the
        // revision is the rule's optimistic-concurrency token, ...
        if rule.rule_revision != input.rule_revision {
            return Err(invalid_parameter(crate::state::revision_mismatch_message(
                rule.rule_revision,
            )));
        }
```

Test coverage, as it stands: `tests/all/error_payloads.rs:110` `a_stale_revision_rejection_reports_the_current_revision` (Update + Delete, exact message), `tests/all/automation_rule_lifecycle.rs:774` `update_applies_only_what_it_carries_and_is_revision_checked`, `tests/all/automation_rule_lifecycle.rs:1180` `delete_is_revision_checked_and_observable`, `tests/all/automation_event_and_tagging.rs:481` `untag_is_revision_checked_and_repeatable` (asserts only `message.contains(revision)`, automation_event_and_tagging.rs:505). A grep of the whole test tree for the sentence `Rule revision does not match` matches only error_payloads.rs:165 and :237 — both inside the two-operation table. Nothing anywhere sends `TagResource` a revision other than the rule's current one.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/error_payloads.rs:104-121 — the rule says "both operations that take the revision as an optimistic-concurrency token" and the table lists UpdateAutomationRule and DeleteAutomationRule only.
2. Read tests/all/not_found_wording.rs:47-48 — the same crate calls the family "The four mutations of a rule" and says the revision is "the optimistic-concurrency token every one of them requires".
3. Read src/ops/tag_resource.rs:266-275 and src/ops/untag_resource.rs:263-272 — both apply the identical check and raise the identical message, so four operations raise this refusal, not two.
4. grep the test tree for `Rule revision does not match` (the text of crate::state::revision_mismatch_message, src/state.rs:1114) — the only matches are error_payloads.rs:165 and :237, inside the two-operation table.
5. grep the test tree for a TagResource request carrying a revision other than the rule's current one — there is none, so TagResource's stale-revision status, code and body are asserted by no test.
