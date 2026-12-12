Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: b180c1f9cd69cc2e35927a398a53e564717592a4

# Approving a step lifts an operator's pause instead of keeping it

_Filed: 2026-12-12T14:44:54Z_
_Operation: ApprovePlanExecutionStep | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b180c1f9cd69cc2e35927a398a53e564717592a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ApprovePlanExecutionStep` on an execution a caller paused with `UpdatePlanExecution(pause)` silently takes the execution OUT of `pausedByOperator`: `apply_approval` unconditionally writes `execution_state = IN_PROGRESS` and re-arms the clock, so the workflow starts progressing again even though no `resume` was ever called.

The two sibling paths in the same `impl` block that record a step outcome both explicitly PRESERVE an operator pause, and their docs state the rule; `apply_approval` is the only one that does not test for it. Reaching it while paused is easy: a pause changes only `execution_state`, so the step the execution stood on keeps `status = pendingApproval`, `is_terminal()` is false and `step_awaiting_approval()` still returns that step — every guard in `apply_approval` passes.

The same write also corrupts the record: `resumes_to` and `owed_on_resume` are left set while the execution reports `inProgress`, which contradicts the documented invariant on those fields (`None` whenever the execution is not paused). A later `UpdatePlanExecution(resume)` is then a no-op (`Resume if execution.is_paused()` is false), so the stale remainder is never served.

## Evidence

The approving branch, with no pause check — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1876-1883:
```
        if approved {
            let name = self.mark_step(key, index, STEP_COMPLETED, at, true);
            if let Some(execution) = self.executions.get_mut(key) {
                execution.execution_state = IN_PROGRESS.to_string();
                execution.updated_at = at;
            }
            self.push_detailed_event(key, EVENT_STEP_SUCCEEDED, name, comment, None, at);
            self.schedule(key, Some(now + EXECUTION_START_SPAN));
```

Sibling 1 — `complete_lambda_step`, state.rs:1563-1565 (doc): "A PAUSED execution keeps its pause — the invocation already ran, so the step is recorded as what it came to, and the resume is what drives the workflow on." and its code, state.rs:1584-1598:
```
        let paused = execution.is_paused();
...
                if !paused {
                    if let Some(execution) = self.executions.get_mut(key) {
                        execution.execution_state = IN_PROGRESS.to_string();
...
                if !paused {
                    self.schedule(key, Some(now + EXECUTION_START_SPAN));
                }
```

Sibling 2 — `apply_step_update`, state.rs:2102-2104 (doc): "An execution the OPERATOR paused keeps its pause — the skip records the step, and the `resume` is what drives the workflow on from it." and its code, state.rs:2132 `let held_by_operator = execution.execution_state == PAUSED_BY_OPERATOR;` with state.rs:2149-2166:
```
                    if held_by_operator {
                        // The step the pause interrupted is gone, so the resume puts the
                        // execution between steps rather than back into a wait for it.
                        execution.resumes_to = Some(IN_PROGRESS.to_string());
...
                if !held_by_operator {
                    self.schedule(key, Some(now + EXECUTION_START_SPAN));
                }
```

The invariant the leftover fields break — state.rs:1161-1169: "The `ExecutionState` a `pause` interrupted ... `None` whenever the execution is not paused." / "`None` when the clock owed it nothing, or the execution is not paused."

No test covers approving a paused execution: `tests/all/execution_progression.rs:686-699` approves only a `pendingManualApproval` execution, and `tests/all/plan_execution_update.rs:655-694` pauses and resumes without approving. `tests/all/paused_step_operator_exits.rs:3` is about `pausedByFailedStep`.

## Steps to Reproduce

1. CreatePlan with two Regions and one workflow whose `activate` steps are a single `ExecutionApproval` step named `Approve` (timeoutMinutes 60).
2. StartPlanExecution (action=activate, targetRegion = the plan's second Region).
3. Wait past `EXECUTION_START_SPAN` and GetPlanExecution — `executionState` is `pendingManualApproval`, the step is `pendingApproval`.
4. UpdatePlanExecution with action=`pause` — 200; GetPlanExecution reports `pausedByOperator`.
5. ApprovePlanExecutionStep with stepName=`Approve`, approval=`approve` — 200.
6. GetPlanExecution again: `executionState` is `inProgress`, not `pausedByOperator`, and after the clock span the workflow has moved to the next transition — the pause was lifted without any `resume`.
