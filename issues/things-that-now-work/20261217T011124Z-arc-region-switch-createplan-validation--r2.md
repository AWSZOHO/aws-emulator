Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# A trigger's required targetRegion is stored without the plan's own uncovered-Region check, and the evaluation never flags it

_Filed: 2026-12-17T01:11:24Z_
_Operation: CreatePlan | Class: validation_

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreatePlan` (and `UpdatePlan`, which replaces the same member) stores `triggers` verbatim. Each `Trigger` carries a REQUIRED `targetRegion` of the modelled `Region` shape, and a trigger is what fires an execution of the plan against that Region. The handler applies `crate::state::uncovered_region_violation` to `primaryRegion` only; the Region each stored trigger designates is never checked against the plan's two Regions, and the plan's evaluation never looks at triggers either, so `GetPlanEvaluationStatus` reports `passed` for a plan holding a trigger whose `targetRegion` the service's own `StartPlanExecution` would refuse as an invalid argument. The same incoherence one level down — a step's execution block configuring a resource in a Region the plan does not cover — IS reported as an active warning by `StoredPlan::evaluation_warnings`, so the crate flags the uncovered-Region incoherence for step resources and silently accepts it for triggers.

The effect is a stored plan that is internally impossible: the only execution the trigger could ever ask for is one the service refuses.

## Evidence

The rule, stated once in the crate:
- services/.../src/state.rs:432-436 — "A plan's `regions` is the WHOLE set of Amazon Web Services Regions it covers — the Region switch it describes shifts traffic between them ... — so every Region a request designates for a plan has to be one of them."

What the model makes `Trigger$targetRegion` (smithy_query shape=Trigger): `"targetRegion": {"target": "Region", "required": true, "pattern": "^[a-z]{2}-[a-z-]+-\\d+$", "doc": "<p>The Amazon Web Services Region for a trigger.</p>"}`, on a shape documented "Defines a condition that can automatically trigger the execution of a Region switch plan."

What the handler does with it:
- services/.../src/ops/create_plan.rs:251 — `triggers: input.triggers,` (stored unchecked), while :200-206 calls `uncovered_region_violation("primaryRegion", ...)` — the only Region member it checks. services/.../src/ops/update_plan.rs:209 — `record.plan.triggers = input.triggers;` likewise.
- services/.../src/state.rs:842-898 (`evaluation_warnings`) iterates `self.plan.workflows` and their steps only; nothing reads `plan.triggers`, so no warning is produced and `evaluation_state` (state.rs:907-916) returns `passed`.
- The same Region is refused on execution: services/.../src/ops/start_plan_execution.rs:337-345 returns `IllegalArgumentException` for a `targetRegion` outside `plan_regions`.

## Steps to Reproduce

1. `CreatePlan` with `regions: ["us-east-1","us-west-2"]` and `triggers: [{"targetRegion":"eu-west-1","action":"activate","conditions":[...],"minDelayMinutesBetweenExecutions":30}]` — observe HTTP 200 and the trigger echoed back by `GetPlan`.
2. Call `GetPlanEvaluationStatus` for that plan — observe `evaluationState: "passed"` and no warning about the trigger's uncovered Region.
3. Call `StartPlanExecution` with `targetRegion: "eu-west-1"` on the same plan — observe HTTP 400 `IllegalArgumentException`, i.e. the only execution the stored trigger could ask for is one the service refuses.
