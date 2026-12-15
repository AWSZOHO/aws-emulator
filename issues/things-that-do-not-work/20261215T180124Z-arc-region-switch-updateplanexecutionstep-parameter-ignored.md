Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: b06cbcddff6206750eb2f9d0067bbbc3f4d966a5

# switchToUngraceful on a step already in ungraceful mode discards the request's comment

_Filed: 2026-12-15T18:01:24Z_
_Operation: UpdatePlanExecutionStep | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `b06cbcddff6206750eb2f9d0067bbbc3f4d966a5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdatePlanExecutionStep` is documented to let a caller "modify the step's comment or action", and `comment` is a @required member of its input. The crate records that comment on the execution record (which `GetPlanExecution`/`ListPlanExecutions` report as `comment`) and on the event the update appends — but only when the ACTION changed something.

`apply_step_update`'s `StepUpdate::SwitchToUngraceful` arm returns `StepUpdateOutcome::Applied` early when the step already carries `stepMode: ungraceful`, and that early return happens BEFORE the block that writes `execution.updated_at` and `execution.comment`. So a request that supplies a valid, required comment is answered 200 with nothing recorded: the execution's `comment` still reads whatever the previous call left, `updatedAt` does not move, and `ListPlanExecutionEvents` shows no event for the call.

This contradicts the sibling action handler in the same module. `apply_execution_update` (`UpdatePlanExecution`) faces exactly the same situation — an action asking for a mode the execution has already reached — and explicitly records the comment anyway, with its doc stating the rule. The two no-op paths of one crate therefore disagree about whether a supplied comment is state.

The path is easy to reach: `StartPlanExecution` stamps every `notStarted` step with the execution's `mode`, so any execution started with `mode: "ungraceful"` has every step already ungraceful, and every `switchToUngraceful` step update against it takes the early return.

## Evidence

The modelled contract — `smithy_query(query="doc", shape="UpdatePlanExecutionStep")`:
```
Updates a specific step in an in-progress plan execution. This operation allows you to modify the step's comment or action.
```
the same sentence carried in the handler header — `services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/update_plan_execution_step.rs:37`-`38`:
```
//! Updates a specific step in an in-progress plan execution. This operation allows you to
//! modify the step's comment or action.
```
and the member — `src/ops/update_plan_execution_step.rs:45`-`46`:
```
//! * `comment` (ExecutionComment, len ..1024) **required** — An optional comment about the
//!   plan execution.
```

The handler maps that required comment into the state call — `src/ops/update_plan_execution_step.rs:176`-`179`:
```
        // `comment` is modelled required but documented optional, so an empty one is a
        // request that carries none rather than a comment that reads as nothing.
        let comment = (!input.comment.is_empty()).then(|| input.comment.clone());
        match store.apply_step_update(&key, update, &input.step_name, comment, now) {
```

The early return that drops it — `src/state.rs:2221`-`2232`:
```
                let already = self
                    .executions
                    .get(key)
                    .and_then(|execution| execution.step_states.get(index))
                    .and_then(|step| step.step_mode.clone())
                    .as_deref()
                    == Some(MODE_UNGRACEFUL);
                // The step already runs that way: the action is admitted and there is
                // nothing for it to change, so nothing is recorded either.
                if already {
                    return StepUpdateOutcome::Applied;
                }
```
and the block it jumps over, which is where the comment WOULD be recorded — `src/state.rs:2233`-`2238`:
```
                let mut name = None;
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.updated_at = at;
                    if comment.is_some() {
                        execution.comment = comment.clone();
                    }
```

The sibling in the SAME module that applies the opposite rule to the same no-op situation — `src/state.rs:1970`-`1972` (doc):
```
    /// An action that changes nothing appends no event: nothing happened to record. A
    /// `comment` the request carries is what the execution reports from then on either
    /// way, and is recorded on the event an action that DID change something appends.
```
and its code — `src/state.rs:2048`-`2055`:
```
        if event.is_some() || comment.is_some() {
            if let Some(execution) = self.executions.get_mut(key) {
                execution.updated_at = at;
                if comment.is_some() {
                    execution.comment = comment.clone();
                }
            }
        }
```
(note the `|| comment.is_some()` disjunct — the sibling deliberately records a comment on an action that changed nothing.)

The same function's OTHER arm also records it — `src/state.rs:2192`-`2197` (`StepUpdate::Skip`):
```
                let name = self.mark_step(key, index, STEP_SKIPPED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.updated_at = at;
                    if comment.is_some() {
                        execution.comment = comment.clone();
                    }
```

The steps are born in the execution's mode, which is what makes the early return reachable — `src/ops/start_plan_execution.rs:422`-`428`:
```
                step_states.push(StepState {
                    name: Some(step.name.clone()),
                    status: Some(crate::state::STEP_NOT_STARTED.to_string()),
                    start_time: None,
                    end_time: None,
                    step_mode: Some(input.mode.clone()),
                });
```

Test coverage: none. The suite's only `UpdatePlanExecutionStep` driver is `tests/all/switch_support.rs:683`-`703`, which always sends `"comment": "driven by the operator runbook"`, and grepping `switchToUngraceful` across `tests/` matches only `tests/all/plan_execution_update.rs` (the `UpdatePlanExecution` suite) — the `UpdatePlanExecutionStep` `switchToUngraceful` arm is exercised by no test at all.

## Steps to Reproduce

1. CreatePlan with `regions: ["us-east-1","us-west-2"]`, `recoveryApproach: "activePassive"`, and an `activate` workflow whose single step carries an `executionApprovalConfig` block (so the execution stops on it and stays updatable).
2. StartPlanExecution against the plan with `targetRegion: "us-west-2"`, `action: "activate"`, `mode: "ungraceful"` and `comment: "started by runbook"`. Note the `executionId`.
3. Poll GetPlanExecution until `executionState` is `pendingManualApproval`; observe `stepStates[0].stepMode == "ungraceful"` and `comment == "started by runbook"`. Note `updatedAt`.
4. Call UpdatePlanExecutionStep with `{planArn, executionId, stepName: <the step>, actionToTake: "switchToUngraceful", comment: "operator note A"}` — observe HTTP 200 with the modelled empty body.
5. Call GetPlanExecution again: `comment` is still `"started by runbook"` and `updatedAt` is unchanged — the required comment the request carried was discarded (src/state.rs:2230-2232 returned before src/state.rs:2234-2238 ran).
6. Call ListPlanExecutionEvents for the execution: no event was appended for the call either.
7. Contrast with the sibling: call UpdatePlanExecution with `{planArn, executionId, action: "switchToUngraceful", comment: "operator note B"}` on the same (already ungraceful) execution — the action changes nothing, yet GetPlanExecution afterwards reports `comment == "operator note B"` (src/state.rs:2048-2055).
