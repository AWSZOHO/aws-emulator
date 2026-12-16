Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 67cfe02047bfe05834cb725cdfea22482850c0cb

# Cancelling an execution moves its steps to `canceled` without recording any `stepCanceled` event, unlike every other step transition in this crate

_Filed: 2026-12-16T02:24:31Z_
_Operation: CancelPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `67cfe02047bfe05834cb725cdfea22482850c0cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CancelPlanExecution` walks every unfinished step of the execution and writes `StepStatus = canceled` onto each one, but appends only the execution-level `executionCanceled` event. No `stepCanceled` event is ever appended — the crate defines no constant for that `ExecutionEventType` at all, although the model declares it and although `cancel_execution` is the one place that produces the step status it corresponds to.

This is the only step-status transition in the crate that records no step event. Every sibling transition pairs the status write with a step event through the same `push_detailed_event` helper: `stepPendingApproval` when the clock stops at an approval, `stepStarted` when a block begins, `stepSucceeded` on completion, `stepFailed` on a step's own negative outcome, `stepSkipped` when an operator skips one, and `stepExecutionBehaviorChangedToUngraceful` on a per-step mode change. A caller reading `ListPlanExecutionEvents` after a cancel therefore sees the steps change status in `GetPlanExecution`'s `stepStates` with nothing on the timeline accounting for it, while a skip of the same step is fully accounted for.

The missing event is also the one that would carry the per-step detail: the cancel records only ONE event, so only the single step the execution stood on is named (`standing`), and every other step the cancel moved to `canceled` is unnamed anywhere on the timeline.

## Evidence

The modelled event type exists — `ExecutionEventType` (smithy_query query="shape", shape="ExecutionEventType") declares `"stepCanceled"`, and the crate's own generated value list repeats it verbatim at services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/types/shared_types.rs:568:
```
pub const EXECUTION_EVENT_TYPE_VALUES: &[&str] = &[... "stepCanceled", ...];
```
but `grep -n 'EVENT_STEP_CANCELED' src/` matches nothing: the crate declares no constant for it, beside the seven step event types it does declare (state.rs:224-250).

The status it corresponds to IS produced — src/state.rs:197-199:
```
/// The `StepStatus` of a step stopped from outside itself rather than by an outcome of its
/// own: the plan execution it belongs to was stopped while it stood there.
pub const STEP_CANCELED: &str = "canceled";
```

The cancel writes it onto every unfinished step and records only the execution event — src/state.rs:2157-2181 (`cancel_execution`):
```
        if let Some(execution) = self.executions.get_mut(key) {
            for step in &mut execution.step_states {
                let finished = step
                    .status
                    .as_deref()
                    .is_some_and(|status| FINISHED_STEP_STATUSES.contains(&status));
                if finished {
                    continue;
                }
                step.status = Some(STEP_CANCELED.to_string());
                ...
            }
            ...
        }
        self.push_detailed_event(key, EVENT_EXECUTION_CANCELED, standing, comment, None, at);
```

The sibling transition, which does record its step event — src/state.rs:243-244 and src/state.rs:2244-2261 (`apply_step_update`, the `skip` branch):
```
/// The `ExecutionEventType` recorded when an operator skips a step.
pub const EVENT_STEP_SKIPPED: &str = "stepSkipped";
```
```
                let name = self.mark_step(key, index, STEP_SKIPPED, at, true);
                ...
                self.push_detailed_event(key, EVENT_STEP_SKIPPED, name, comment, None, at);
```
(the same pairing at state.rs:1807-1820 for `stepFailed`, state.rs:1770-1775 for `stepPendingApproval`, state.rs:1785-1790 for `stepStarted`, state.rs:2296-2303 for `stepExecutionBehaviorChangedToUngraceful`).

Test coverage: tests/all/plan_execution_cancel.rs:624-637 asserts only that `executionCanceled` is the LAST event on the timeline (`let last = timeline.last()`), so a `stepCanceled` event appended before it leaves that assertion intact; tests/all/paused_step_operator_exits.rs:210-216 does the same. Neither pins the absence of a step event, and tests/all/paused_step_operator_exits.rs:281-285 shows the skip exit being asserted precisely by `types.contains(&"stepSkipped")`.

## Steps to Reproduce

1. CreatePlan with two Regions and a workflow of two ManualApproval steps (`Gate`, `Second`).
2. StartPlanExecution and wait for the clock to stop the execution at `Gate` (`executionState` = pendingManualApproval, `Gate` = pendingApproval, `Second` = notStarted).
3. Call CancelPlanExecution for that execution.
4. Call GetPlanExecution: both `Gate` and `Second` now report `status` = canceled.
5. Call ListPlanExecutionEvents for the execution.
6. Expected (the pairing every other step transition in this crate follows, with the modelled `stepCanceled` ExecutionEventType): a `stepCanceled` event naming each step the cancel stopped, followed by `executionCanceled`.
7. Actual: the timeline carries only `executionCanceled`, naming `Gate` alone; nothing records that `Gate` and `Second` became `canceled`.
8. Contrast with UpdatePlanExecutionStep(actionToTake=skip) on the same step, which does append `stepSkipped`.
