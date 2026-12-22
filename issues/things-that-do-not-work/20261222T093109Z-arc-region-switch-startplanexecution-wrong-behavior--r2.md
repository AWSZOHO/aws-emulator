Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 1755ec94b1a04720b2aadf48074e98ef7fb7f165

# A step the clock fails as unperformable records `failed` with no `stepFailed` event, unlike every other step-failure path

_Filed: 2026-12-22T09:31:09Z_
_Operation: StartPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1755ec94b1a04720b2aadf48074e98ef7fb7f165`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`advance_execution`'s `Advance::UnsupportedStep` arm writes `STEP_FAILED` onto the step and then appends only the execution-level `executionFailed` event. It is the one step transition in the crate that writes a step status without appending the matching step event naming that step. Every other arm that fails a step — the performance-window timeout, the approval-window closure, and a Lambda invocation that came back with an error — appends `EVENT_STEP_FAILED` naming the step beside the status write, and `cancel_execution` appends `EVENT_STEP_CANCELED` per step, documenting that pairing as the rule "every other step transition records".

The consequence a caller sees: for an execution whose workflow carries a block this emulator cannot perform, `GetPlanExecution` reports that step as `failed`, but `ListPlanExecutionEvents(name="<that step>")` returns an EMPTY timeline — the only step of the execution that actually failed has no event of its own, and no event carries its name or the reason it failed. The `mark_step` return value (the step's name) is discarded at the call site, which is the mechanical tell: it is captured as `let name = …` in all three sibling arms and dropped here.

## Evidence

The arm that breaks the rule, `src/state.rs:2172-2186`:
```rust
Advance::UnsupportedStep(index) => {
    self.mark_step(key, index, STEP_FAILED, at, true);
    if let Some(execution) = self.executions.get_mut(key) {
        execution.execution_state = FAILED.to_string();
        execution.updated_at = at;
        execution.end_time = Some(at);
    }
    self.push_event(
        key,
        EVENT_EXECUTION_FAILED,
        Some(UNSUPPORTED_EXECUTION_REASON.to_string()),
        at,
    );
    self.finish_execution(key);
}
```
(no `EVENT_STEP_FAILED`; `mark_step`'s returned step name is discarded)

The three siblings that keep the pairing:
- `src/state.rs:2131-2145` (`PerformanceWindowClosed`): `let name = self.mark_step(key, index, STEP_FAILED, at, true);` … `self.push_detailed_event(key, EVENT_STEP_FAILED, name, None, Some(PERFORMANCE_TIMEOUT_REASON.to_string()), at);`
- `src/state.rs:2193-2207` (`ApprovalWindowClosed`): `let name = self.mark_step(key, index, STEP_FAILED, at, true);` … `self.push_detailed_event(key, EVENT_STEP_FAILED, name.clone(), None, Some(APPROVAL_TIMEOUT_REASON.to_string()), at);`
- `src/state.rs:1995-2010` (`complete_lambda_step`, `Err` branch): `let name = self.mark_step(key, pending.index, STEP_FAILED, at, true);` … `self.push_detailed_event(key, EVENT_STEP_FAILED, name, None, Some(reason.clone()), at);`

The rule stated in the crate, `src/state.rs:2480-2483` (`cancel_execution` doc):
"Each step it stops is accounted for on the execution's timeline, as the step event its new status corresponds to ([`EVENT_STEP_CANCELED`]) naming that step — the same pairing of a status write with a step event every other step transition records — and the execution-level [`EVENT_EXECUTION_CANCELED`] follows them"

Current behaviour, pinned without a stated reason for the omission, `tests/all/execution_progression.rs:311-317`:
```rust
Progression {
    case: "an ARC routing control block this emulator cannot run",
    steps: || vec![routing_control_step("Flip")],
    state: "failed",
    step_statuses: &["failed"],
    events: &["executionPending", "executionStarted", "executionFailed"],
},
```
The row's rule statement (`tests/all/execution_progression.rs:290-291`) is about the execution STATE the clock reaches ("the state the clock moves an execution to is decided by the next step of the workflow it runs"), and states nothing about why the failed step carries no step event.

## Steps to Reproduce

1. CreatePlan with regions ["us-east-1","us-west-2"] and one `activate` workflow whose single step carries an `arcRoutingControlConfig` execution block (a block this emulator cannot perform).
2. StartPlanExecution with action `activate`, targetRegion `us-west-2`; wait past `EXECUTION_START_SPAN`.
3. GetPlanExecution — the step reports status `failed` and the execution reports `failed`.
4. ListPlanExecutionEvents with no `name` — only `executionPending`, `executionStarted`, `executionFailed`; no `stepFailed`.
5. ListPlanExecutionEvents with `name` set to the failed step's name — an empty `items` list, although that step is the one that failed. Repeat the same four steps with an approval step whose window closes undecided: there the timeline carries `stepFailed` naming the step and the reason.
