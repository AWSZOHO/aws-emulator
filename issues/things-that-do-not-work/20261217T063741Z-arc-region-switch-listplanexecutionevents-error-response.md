Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 20b21b6e92f50072814efea7d1be664bb50cf2a6

# ListPlanExecutionEvents reports "Execution not found" for a plan ARN that names no plan

_Filed: 2026-12-17T06:37:41Z_
_Operation: ListPlanExecutionEvents | Class: error-response_

> _Note: this issue was identified against the code base at commit `20b21b6e92f50072814efea7d1be664bb50cf2a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Like `GetPlanExecution`, this handler resolves the execution directly from the `(planArn, executionId)` key and renders `execution_not_found_message` on any miss, so a request whose `planArn` names no stored plan is refused with a sentence about the execution id rather than the crate's single plan-not-found sentence. The crate's other plan+execution operations resolve the plan first and distinguish the two misses.

## Evidence

`src/ops/list_plan_execution_events.rs:167-175`:
```
let key = (input.plan_arn.clone(), input.execution_id.clone());
let Some(execution) = store.executions.get(&key) else {
    return Err(ListPlanExecutionEventsErrorModeled::ResourceNotFoundException(
        ResourceNotFoundException { message: crate::state::execution_not_found_message(&input.execution_id) },
```
against the helper's stated scope, `src/state.rs:587-588`: "The `ResourceNotFoundException` message for an `executionId` this emulator holds no execution of the addressed plan under", and the sibling that checks the plan first, `src/ops/list_plan_executions.rs:180-187`: `let Some(plan) = store.plans.get(&input.plan_arn) else { ... crate::state::plan_not_found_message(&input.plan_arn) ... }`. The state helpers behind the operator calls do the same (`src/state.rs:2313-2318`, `src/state.rs:2233-2238`), and `src/state.rs:578-581` states `plan_not_found_message` is "One function so every operation that looks a plan up by ARN renders that refusal identically".

Test coverage: `tests/all/execution_refusal_messages.rs`.

## Steps to Reproduce

1. Call ListPlanExecutionEvents with `planArn` = `arn:aws:arc-region-switch::000000000000:plan/never:aa11bb` (no such plan) and any `executionId`.
2. Observe the 404 message "Execution not found for execution: …".
3. Call ListPlanExecutions with the same ARN and observe "Plan not found for ARN: …".
