Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: af2eab6926c17f1ba3068dd92fe20a13336bcd69

# A Parallel block's nested steps are not steps of the execution, so a nested ManualApproval this crate can perform is never reached

_Filed: 2026-12-14T04:00:05Z_
_Operation: StartPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `af2eab6926c17f1ba3068dd92fe20a13336bcd69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartPlanExecution` builds the execution's `stepStates`/`planned_steps` from the TOP-LEVEL steps of the matching workflow only — it never descends into the steps a `parallelConfig` block nests. Every other path in this same crate treats those nested steps as steps of the workflow: `flattened_steps` (used by `GetPlanEvaluationStatus`) and `collect_route53_health_checks` (used by `ListRoute53HealthChecks`/`...InRegion`) both walk into `parallelConfig`, and `regional_resources` states outright that a parallel block holds nothing of its own but those steps.

The consequence is that a `Parallel` step reaches `PlannedStep::of`'s catch-all arm and becomes `PlannedBlock::Unperformable`, whose own doc says that arm is for a block that "drives another service's resources, which this emulator does not run" — which is exactly what a parallel block does NOT do. So an execution of any workflow that groups its steps under a `Parallel` block is immediately moved to `failed` with the unsupported-block reason, the nested steps never appear in `stepStates` at all, and a nested `ManualApproval` or `CustomActionLambda` block — the two blocks this crate DOES perform — is never reached, never stops the execution for an approval and never invokes its functions.

So one plan answers two contradictory descriptions of its own workflow: `GetPlanEvaluationStatus` and `ListRoute53HealthChecks` report warnings and health checks for the nested steps (counting them as steps of the workflow), while `GetPlanExecution` of an execution of that same workflow reports one opaque failed step and nothing nested.

## Evidence

The execution path takes top-level steps only — `services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/start_plan_execution.rs:400-409`:
```
// The steps of the workflow this action runs, in order and none of them
// reached yet: the clock, not this call, is what starts the first one.
let steps: Vec<&Step> = workflows
    .iter()
    .filter(|workflow| workflow.workflow_target_action == input.action)
    .flat_map(|workflow| workflow.steps.iter().flatten())
    .collect();
```
(`workflow.steps.iter().flatten()` flattens the `Option<Vec<Step>>`, nothing more — there is no descent into `parallelConfig`.)

The helper the crate ALREADY has for that descent, which this path does not call — `src/state.rs:986-1001`:
```
/// Every step `steps` holds, in document order, descending into the steps a `Parallel`
/// block nests — each nested step is a step of the workflow and is evaluated as one.
fn flattened_steps(steps: &[Step]) -> Vec<&Step> {
...
        if let ExecutionBlockConfiguration::parallelConfig(nested) =
```

The crate's own statement that a parallel block drives no resources of its own — `src/state.rs:868-870`:
```
/// A block that drives nothing regional yields none: a manual approval waits inside this
/// service, a nested Region switch plan is named by a Region-less ARN, and a parallel
/// block holds only the steps walked separately by [`flattened_steps`].
```

…yet the clock classifies it under the arm meant for foreign resources — `src/state.rs:1086-1088` and `src/state.rs:1105`:
```
/// Every other block type: it drives another service's resources, which this emulator
/// does not run, so it is a step nothing performs.
Unperformable,
...
            _ => PlannedBlock::Unperformable,
```
and `src/state.rs:1072-1074` says the nested block in question is one this service DOES perform: "A manual-approval block: the one execution block whose work is inside THIS service."

The Smithy model calls the nested steps steps that are executed: `ParallelExecutionBlockConfiguration` — "Configuration for steps that should be executed in parallel during a Region switch" (`smithy_query(query="shape", shape="ParallelExecutionBlockConfiguration")`).

Test coverage, and the contradiction between the two sides: the read paths pin the nested steps AS steps — `tests/all/plan_evaluation_status.rs:465` `case: "a parallel block whose nested steps are evaluated as steps"` and `tests/all/route53_health_checks.rs:334` `"a block nested inside a Parallel block"` — while the execution path pins the opposite, `tests/all/execution_progression.rs:315-321`:
```
case: "a parallel block, whose nested steps this emulator cannot run",
steps: || vec![parallel_step("Both", vec![approval_step("Approve", 60)])],
state: "failed",
step_statuses: &["failed"],
```
That row's stated reason does not hold for its own fixture: the nested step is an `approvalStep`, i.e. the `ManualApproval` block `src/state.rs:1072-1074` calls "the one execution block whose work is inside THIS service", and `tests/all/execution_progression.rs:179` even documents its helper as "One step carrying a parallel execution block, which runs the steps it nests."

## Steps to Reproduce

1. CreatePlan with an `activate` workflow whose only step is `{"name":"Both","executionBlockType":"Parallel","executionBlockConfiguration":{"parallelConfig":{"steps":[<a ManualApproval step named "Approve">]}}}`.
2. Call GetPlanEvaluationStatus and ListRoute53HealthChecks on the plan: the nested steps are treated as steps of the workflow (warnings/health checks name them).
3. StartPlanExecution for `activate`, then wait out EXECUTION_START_SPAN and call GetPlanExecution.
4. Observe `executionState` = `failed` with one step state named `Both` at `failed`: the nested `Approve` step never appears in `stepStates`, the execution never reaches `pendingManualApproval`, and ApprovePlanExecutionStep for `Approve` can never be called.
