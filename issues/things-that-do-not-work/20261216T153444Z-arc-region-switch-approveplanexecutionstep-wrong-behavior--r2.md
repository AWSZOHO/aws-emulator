Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: f13e93b2baf486d1d3cc6a8b64a3db47495c5164

# Record the approval decision's comment on the execution, as every sibling operator call does

_Filed: 2026-12-16T15:34:44Z_
_Operation: ApprovePlanExecutionStep | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f13e93b2baf486d1d3cc6a8b64a3db47495c5164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ApprovePlanExecutionStep` carries an optional `comment` ("A comment that you can enter about a plan execution"). The handler hands it to `state.apply_approval(..)`, which forwards it ONLY as the description of the `stepSucceeded`/`executionCanceled` event — it never assigns it to `StoredExecution::comment`. Every other operator call of this same state module does assign it, under a rule the module itself states: `apply_execution_update` (pause/resume/switch), `apply_step_update` (skip/switchToUngraceful) and `cancel_execution` each write `execution.comment = comment.clone()`.

Consequence: after `UpdatePlanExecution`, `UpdatePlanExecutionStep` or `CancelPlanExecution` with a comment, `GetPlanExecution`/`ListPlanExecutions` report that comment as the execution's `comment` ("A comment included on the plan execution"); after `ApprovePlanExecutionStep` with a comment they keep reporting the comment the START carried, so the same documented input member is reported for three operator calls and silently not for the fourth.

## Evidence

The rule, stated in this crate for the sibling path — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2053-2055:
```
/// An action that changes nothing appends no event: nothing happened to record. A
/// `comment` the request carries is what the execution reports from then on either way,
/// and is recorded on the event an action that DID change something appends.
```
and the code under it, state.rs:2131-2137:
```
if event.is_some() || comment.is_some() {
    if let Some(execution) = self.executions.get_mut(key) {
        execution.updated_at = at;
        if comment.is_some() {
            execution.comment = comment.clone();
```
The same write in `cancel_execution`, state.rs:2208-2210:
```
if comment.is_some() {
    execution.comment = comment.clone();
}
```
and in `apply_step_update`'s skip, state.rs:2282-2285:
```
execution.updated_at = at;
if comment.is_some() {
    execution.comment = comment.clone();
}
```
Against `apply_approval`, state.rs:1989-2009, which touches `updated_at`, `resumes_to` and `owed_on_resume` but never `comment`, and only passes it to the event:
```
if approved {
    let name = self.mark_step(key, index, STEP_COMPLETED, at, true);
    if let Some(execution) = self.executions.get_mut(key) {
        execution.updated_at = at;
        ...
    }
    self.push_detailed_event(key, EVENT_STEP_SUCCEEDED, name, comment, None, at);
```
Model text: `ApprovePlanExecutionStepRequest$comment` = "A comment that you can enter about a plan execution."; `GetPlanExecutionResponse$comment` = "A comment included on the plan execution."

Test coverage: tests/all/step_update_comment.rs:268-277 and tests/all/plan_execution_cancel.rs:352-357 and tests/all/plan_execution_update.rs:672-675 all assert the execution reports the comment those calls carried. No test asserts anything about the execution's `comment` after an approval (tests/all/execution_progression.rs:465-501 and tests/all/approve_plan_execution_step.rs send a comment and never read it back), so nothing pins the current behaviour.

## Steps to Reproduce

1. CreatePlan with one workflow whose first step is an `executionApprovalConfig` block.
2. StartPlanExecution with `comment: "started by the runbook"`, and let the clock reach the approval step.
3. Call ApprovePlanExecutionStep with `approval: "approve"` and `comment: "approved by the on-call"` — expect 200.
4. Call GetPlanExecution: the response's `comment` is still "started by the runbook", not "approved by the on-call".
5. Repeat the run but instead call UpdatePlanExecutionStep with `actionToTake: "skip"` and the same comment: GetPlanExecution then reports the comment the call carried — the two operator calls disagree about the same documented member.
