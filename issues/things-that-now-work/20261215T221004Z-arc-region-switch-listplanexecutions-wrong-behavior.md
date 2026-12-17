Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 28ff50a9c146220f0345235cb49204f74f1cfd18

# A CustomActionLambda step that completes while an operator pause holds leaves the execution's updatedAt at the instant of the pause

_Filed: 2026-12-15T22:10:04Z_
_Operation: ListPlanExecutions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `28ff50a9c146220f0345235cb49204f74f1cfd18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`complete_lambda_step` is the state transition that records what a `CustomActionLambda` step's invocation answered. On the SUCCESS path it bumps the execution's `updated_at` only when the execution is NOT paused: the `paused` branch rewrites `resumes_to`/`owed_on_resume` and returns, leaving `updated_at` at whatever instant the `pause` recorded.

So after a step comes back `completed` during an operator pause, the stored record carries a step whose `status` is `completed` and whose `endTime` is the instant the invocation returned, while the execution's own `updatedAt` still reports the earlier instant of the pause. `ListPlanExecutions` projects that member (`AbbreviatedExecution$updatedAt`, "The timestamp when the plan execution was last updated") straight off the record, as does `GetPlanExecution`, so both reads report an execution that was demonstrably written after the timestamp they say it was last updated at.

Every sibling transition in this same module that records a step bumps `updated_at` UNCONDITIONALLY, pause or no pause — `apply_approval`'s approve branch, `apply_step_update`'s skip branch — and so does the FAILURE branch of `complete_lambda_step` itself, twenty lines below the branch that does not. The omission is in exactly one of the four, which is what makes it an inconsistency rather than a rule.

This is not a theoretical interleaving: the crate's own suite builds the position deliberately and states that it is the real one, and the reads that follow it are the reads that serve the stale timestamp.

## Evidence

The branch that omits the bump — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1654-1667:
```
            Ok(()) => {
                let name = self.mark_step(key, pending.index, STEP_COMPLETED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    if paused {
                        // The step the pause interrupted is finished, so the resume puts
                        // the execution between steps rather than back into the wait for
                        // it.
                        execution.resumes_to = Some(IN_PROGRESS.to_string());
                        execution.owed_on_resume = Some(EXECUTION_START_SPAN);
                    } else {
                        execution.execution_state = IN_PROGRESS.to_string();
                        execution.updated_at = at;
                    }
                }
```

The FAILURE branch of the SAME function, which does bump it whether or not the execution is paused — state.rs:1674-1677:
```
                let name = self.mark_step(key, pending.index, STEP_FAILED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = FAILED.to_string();
                    execution.updated_at = at;
```

The sibling that records the same `STEP_COMPLETED` outcome for a manual approval, which bumps it before it branches on the pause — state.rs:1958-1968 (`apply_approval`):
```
        if approved {
            let name = self.mark_step(key, index, STEP_COMPLETED, at, true);
            if let Some(execution) = self.executions.get_mut(key) {
                execution.updated_at = at;
                if held_by_operator {
                    // The decision is recorded, and the pause still holds: the step it
                    // interrupted is decided, so the resume puts the execution between
                    // steps rather than back into the wait for that decision.
                    execution.resumes_to = Some(IN_PROGRESS.to_string());
                    execution.owed_on_resume = Some(EXECUTION_START_SPAN);
                } else {
```

and the other sibling, state.rs:2244-2254 (`apply_step_update`, the `skip` branch):
```
                let name = self.mark_step(key, index, STEP_SKIPPED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.updated_at = at;
                    if comment.is_some() {
                        execution.comment = comment.clone();
                    }
                    if held_by_operator {
```

The member this operation reports it through — `AbbreviatedExecution$updatedAt`, from `smithy_query(query="shape", shape="AbbreviatedExecution")`: `"updatedAt": {"target": "Timestamp", "doc": "<p>The timestamp when the plan execution was last updated.</p>"}` — and the handler reading it straight off the record, src/state.rs:1255 (`as_abbreviated_execution`): `updated_at: Some(self.updated_at),` reached from src/ops/list_plan_executions.rs:225 (`.map(|execution| execution.as_abbreviated_execution())`).

That the paused-completion path is the REAL path, stated by the crate's own suite — tests/all/paused_performance_resume.rs:90-95:
```
/// Take the execution block the clock has reached OUT of the store, so the step is being
/// performed with its invocation OUTSTANDING.
///
/// That is the position the real path is in: `settle_due` drains the queue and invokes each
/// function with the store lock RELEASED, so between the drain and the outcome every
/// handler a caller reaches runs on a store that is holding the step open.
```

Test coverage: tests/all/paused_performance_resume.rs:199-209 drives exactly this case and asserts `executionState` and the step statuses (`(json!("pausedByOperator"), json!(["completed", "notStarted"]))`) but asserts nothing about `updatedAt`; tests/all/plan_execution_listing.rs:54 pins `"updatedAt"` as a member `ListPlanExecutions` projects, without covering this transition.

## Steps to Reproduce

1. CreatePlan with two Regions and an `activate` workflow whose first step is a `CustomActionLambda` block (`timeoutMinutes`: 60) followed by a `ManualApproval` step — as tests/all/paused_performance_resume.rs:133-142 builds it.
2. StartPlanExecution against it and note the executionId.
3. Let the clock reach the first step so it is `running` with its invocation outstanding (the suite does this with `settle_ahead(EXECUTION_START_SPAN)` plus `take_pending_lambda_steps()`; on the live path the same window is open while `settle_due` awaits the invocation with the store lock released).
4. Call UpdatePlanExecution with action `pause`. Call GetPlanExecution and record `updatedAt` — call it T_pause.
5. Let the outstanding invocation come back successfully (`complete_lambda_step(pending, Ok(()), now)`), at some instant T_done strictly after T_pause.
6. Call ListPlanExecutions (or GetPlanExecution) for the plan.
7. Expected, by the rule the three sibling transitions in this module apply: the step reports `completed` with `endTime` = T_done AND the execution reports `updatedAt` = T_done, because the record was written at T_done.
8. Actual: the step reports `completed` with `endTime` = T_done while the execution still reports `updatedAt` = T_pause.
