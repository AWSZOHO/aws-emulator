Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 4063595e5cec2f3c9256b9605bac2a1bc821377f

# A step the execution actually stands on cannot be updated or approved when an earlier step shares its name

_Filed: 2026-12-15T05:53:26Z_
_Operation: UpdatePlanExecutionStep | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4063595e5cec2f3c9256b9605bac2a1bc821377f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both operator calls that address ONE step by name resolve it with `StoredExecution::step_named`, which returns the FIRST position whose `name` matches. An execution's `step_states` is the concatenation of the steps of EVERY workflow whose `workflowTargetAction` equals the request's `action` (`start_plan_execution.rs:405-430`), and nothing in the model or in this crate makes a step name unique: `Step$name` is a plain `StepName`, `Steps` is a plain list with no `@uniqueItems`, and `WorkflowList` admits two `activate` workflows. So a plan whose steps include two named `Approve` produces an execution with two step states called `Approve`.

Once the first of them has finished, the second one — the step the execution is ACTUALLY standing on — can never be moved:

* `UpdatePlanExecutionStep(actionToTake=skip, stepName="Approve")` resolves index 0, reads its status (`completed`), and answers `StepUpdateOutcome::StepEnded` -> `IllegalStateException` "The step Approve of execution ... is completed and can no longer be skipped". The step the operator meant is never looked at, so the documented escape hatch out of `pausedByFailedStep` ("which is how an operator gets a switch past the step that `PAUSED_BY_FAILED_STEP` stopped it on", state.rs:2142-2143) is unreachable and the execution stays stuck until it is canceled.
* `ApprovePlanExecutionStep(stepName="Approve")` has the same defect: `apply_approval` resolves index 0 and then refuses because `step_awaiting_approval() != Some(index)`, so a decision can never be given for the pending step and the approval window eventually closes undecided.

Both paths therefore turn a well-formed request about the step the execution is waiting on into a state refusal, and the execution loses the only transitions that could carry it forward. The name lookup should pick the step the execution stands on (or at least prefer the unfinished occurrence) rather than the first namesake.

## Evidence

The one lookup both paths use, first match only — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1204-1209:
```
    /// The position of the step called `name`, whatever state it is in.
    pub fn step_named(&self, name: &str) -> Option<usize> {
        self.step_states
            .iter()
            .position(|step| step.name.as_deref() == Some(name))
    }
```

`apply_step_update` resolving the step by that lookup and then refusing on the resolved step's status — state.rs:2171-2173 and 2186-2189:
```
        let Some(index) = execution.step_named(step_name) else {
            return StepUpdateOutcome::NoSuchStep;
        };
```
```
                if [STEP_COMPLETED, STEP_SKIPPED, STEP_CANCELED].contains(&status.as_str()) {
                    return StepUpdateOutcome::StepEnded { status };
                }
```
which `update_plan_execution_step.rs:223-233` renders as `IllegalStateException` ("is {status} and can no longer be {}").

The same lookup in the approval path, with the guard that then refuses — state.rs:1889-1898:
```
        let Some(index) = execution.step_named(step_name) else {
            return ApprovalOutcome::NoSuchStep;
        };
        if execution.step_awaiting_approval() != Some(index) {
            ...
            return ApprovalOutcome::NotAwaitingApproval { status };
        }
```

The rule the code under it breaks — state.rs:1842-1845: "Apply a manual-approval decision to one step of one execution. /// The decision applies to the execution the plan is ONGOING, and to the step that execution is actually waiting on." The step it is actually waiting on is index 1 in this case; the code decides index 0.

Duplicate names are a plan this crate itself builds a step list from — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/start_plan_execution.rs:405-430:
```
            let steps: Vec<&Step> = workflows
                .iter()
                .filter(|workflow| workflow.workflow_target_action == input.action)
                .flat_map(|workflow| workflow.steps.iter().flatten())
                .collect();
...
                step_states.push(StepState {
                    name: Some(step.name.clone()),
```
(no de-duplication, and the names are copied verbatim from the stored plan).

Test coverage: every approval/skip test in the crate uses a workflow with distinct step names — `tests/all/approval_window_closure.rs:205` ("RULE 2: the operator can skip the failed step and the switch carries on") and `tests/all/execution_progression.rs:610` ("RULE 2: only the step the execution is actually waiting on can be decided") — so no test exercises two steps sharing a name.

## Steps to Reproduce

1. CreatePlan with two Regions and one `activate` workflow whose steps are TWO ExecutionApproval steps, both named `Approve` (timeoutMinutes 60 each).
2. StartPlanExecution (action=activate, targetRegion = the plan's second Region).
3. Wait past EXECUTION_START_SPAN, then GetPlanExecution: stepStates[0] is `pendingApproval`, executionState is `pendingManualApproval`.
4. ApprovePlanExecutionStep (stepName=`Approve`, approval=`approve`) — 200; stepStates[0] is now `completed`.
5. Wait past EXECUTION_START_SPAN again, then GetPlanExecution: stepStates[1] (`Approve`) is `pendingApproval` and executionState is `pendingManualApproval` once more.
6. ApprovePlanExecutionStep (stepName=`Approve`, approval=`approve`) — expected 200 for the step the execution is waiting on; actual 400 IllegalStateException "The step Approve of execution ... is completed and is not waiting for an approval decision".
7. Let the approval window close (executionState becomes `pausedByFailedStep`), then UpdatePlanExecutionStep (stepName=`Approve`, actionToTake=`skip`, comment="move on") — expected 200 and the switch carries on; actual 400 IllegalStateException "The step Approve of execution ... is completed and can no longer be skipped", and the execution can never leave `pausedByFailedStep`.
