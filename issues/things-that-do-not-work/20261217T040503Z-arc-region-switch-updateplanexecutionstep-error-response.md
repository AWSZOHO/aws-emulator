Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# Skipping a step the clock has not reached answers a synthetic ValidationException, though the handler widened IllegalStateException in for exactly that refusal and its sibling answers it

_Filed: 2026-12-17T04:05:03Z_
_Operation: UpdatePlanExecutionStep | Class: error-response_

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdatePlanExecutionStep` widens `IllegalStateException` into its error channel with the stated purpose of giving "a step whose own state disallows the update" a MODELLED failure to answer with. Two of the three state refusals it makes do use it: `ExecutionEnded` and `StepEnded`.

The third — `StepNotStarted`, raised by `apply_step_update` when the named step's status is still `notStarted` and so cannot be skipped — instead returns `crate::scaffolded::Scaffolded::validation(..)`, the SYNTHETIC `smithy.framework#ValidationException` that is not in this service's model at all. So one and the same class of refusal ("the step's own state disallows this update") comes back under two different `__type` values from the same `match`, and the sibling operation that makes the analogous refusal — `ApprovePlanExecutionStep`'s `NotAwaitingApproval`, "The step ... is {status} and is not waiting for an approval decision" — answers the modelled `IllegalStateException`.

A client branching on the error code sees `IllegalStateException` for "the step already ended" and `ValidationException` for "the step has not started", two codes for one logical failure, one of which names a shape the service does not model.

## Evidence

The handler's own stated rule for why the shape was widened in — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/update_plan_execution_step.rs:76-83:
```
// `IllegalStateException` and `InternalServerException` — shapes the SERVICE models, which
// this operation does not list — are widened in through `extra_errors`, so a step whose
// own state disallows the update, and an unreachable shared store, each have a modelled
// failure to answer with.
#[smithy_macros::operation_error(
    "com.amazonaws.arcregionswitch#UpdatePlanExecutionStep",
    extra_errors = ["IllegalStateException", "InternalServerException"]
)]
```

The arm that breaks it — update_plan_execution_step.rs:218-222:
```
            // The service's own sentence for a step the clock has not reached: there is
            // nothing to take out of the way until the execution stands on it.
            crate::state::StepUpdateOutcome::StepNotStarted => Err(
                crate::scaffolded::Scaffolded::validation(STEP_NOT_STARTED_REFUSAL),
            ),
```

The two arms beside it that keep the rule — update_plan_execution_step.rs:223-233:
```
            crate::state::StepUpdateOutcome::StepEnded { status } => Err(
                UpdatePlanExecutionStepErrorModeled::IllegalStateException(IllegalStateException {
                    message: format!(
                        "The step {} of execution {} is {status} and can no longer be {}",
```
(and `ExecutionEnded` at update_plan_execution_step.rs:208-217, also `IllegalStateException`).

The two outcomes are raised side by side on the same state check — src/state.rs:2334-2340:
```
            StepUpdate::Skip => {
                if status == STEP_NOT_STARTED {
                    return StepUpdateOutcome::StepNotStarted;
                }
                if [STEP_COMPLETED, STEP_SKIPPED, STEP_CANCELED].contains(&status.as_str()) {
                    return StepUpdateOutcome::StepEnded { status };
                }
```

The sibling operation's analogous refusal, which uses the modelled shape — src/ops/approve_plan_execution_step.rs:218-229:
```
            crate::state::ApprovalOutcome::NotAwaitingApproval { status } => Err(
                ApprovePlanExecutionStepErrorModeled::IllegalStateException(
                    IllegalStateException {
                        message: format!(
                            "The step {} of execution {} is {status} and is not waiting for an \
                             approval decision",
```

The model's own description of the shape (`smithy_query(query="shape", shape="IllegalStateException")`): "The operation failed because the current state of the resource doesn't allow the operation to proceed. HTTP Status Code: 400".

And the scaffold channel's own instruction — src/scaffolded.rs:215-217:
```
    /// If this service's model declares its own `ValidationException` (or another
    /// client-input error) use THAT: the modeled shape may carry members beyond
    /// `message` ...
```

Test coverage: tests/all/approval_window_closure.rs:205 ("RULE 2: the operator can skip the failed step and the switch carries on") exercises the successful skip and tests/all/plan_execution_update.rs:906 ("RULE 4") the not-found refusals; no test pins the error code of the `StepNotStarted` refusal, so nothing states a reason for the divergence.

## Steps to Reproduce

1. CreatePlan with two Regions and a workflow for `activate` holding two ManualApproval steps, "First" and "Second".
2. StartPlanExecution against it; the clock stops on "First" (`pendingApproval`), leaving "Second" at `notStarted`.
3. Call UpdatePlanExecutionStep with `stepName: "Second"`, `actionToTake: "skip"`, `comment: "x"`.
4. Expected (the handler's own comment: IllegalStateException is widened in "so a step whose own state disallows the update ... ha[s] a modelled failure to answer with", and as ApprovePlanExecutionStep answers for the analogous case): 400 with `__type` `IllegalStateException`.
5. Actual: 400 with `__type` `ValidationException` — the synthetic smithy.framework shape, not a shape this service models.
6. Repeat with `stepName: "First"` after approving it (so the step has ended): 400 `IllegalStateException`, proving the two codes come out of the same match.
