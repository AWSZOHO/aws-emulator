Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: b9caccbfe8bc54d93fa5abe051b172b7d4582f06

# GetPlanExecution hardcodes actualRecoveryTime/generatedReportDetails to null on a premise the crate's own clock contradicts

_Filed: 2026-12-14T21:14:22Z_
_Operation: GetPlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b9caccbfe8bc54d93fa5abe051b172b7d4582f06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetPlanExecution` always answers `actualRecoveryTime: null` and `generatedReportDetails: null`, and the sibling `AbbreviatedExecution` projection (`ListPlanExecutions`) always answers `actualRecoveryTime: null` too. Both are justified in-code by the claim that nothing ran — but this crate's clock DOES run executions: `advance_execution` drives a workflow to `completed` and stamps an `endTime`, manual-approval steps are really decided, and `CustomActionLambda` blocks really invoke Lambda functions through the in-process callback. So for an execution that has reached `completed` the record carries both `startTime` and `endTime` (every value the handler needs to report a run duration for a plan with no health alarms configured), and for a plan whose stored `reportConfiguration` the handler itself persisted, the model says a report is generated after each plan execution — yet both members stay absent for every execution in every state. The defect is the hardcoded `None` plus the false premise under it, not the shape of a replacement value.

## Evidence

Handler, services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/get_plan_execution.rs:248-250:
```
            // Nothing ran, so there is no recovery time measured and no report generated.
            actual_recovery_time: None,
            generated_report_details: None,
```
Same rule in the sibling projection, src/state.rs:1215-1216 and 1231:
```
    /// `actualRecoveryTime` is absent for the same reason it is absent from
    /// `GetPlanExecution`: no execution block ran, so nothing measured a recovery time.
...
            actual_recovery_time: None,
```
But the same crate's clock runs executions to completion — src/state.rs:1816-1834 (`Advance::WorkflowDone`):
```
            Advance::WorkflowDone => {
...
                    execution.execution_state = reached.to_string();
                    execution.updated_at = at;
                    execution.end_time = Some(at);
```
and src/state/custom_action_lambda.rs:7-10: "performing the step is invoking them: the functions are reached through the in-process callback into this same emulator, synchronously, and what they answer is what the step comes to — a function that returns completes it".
Model, `smithy_query(query="doc", shape="GetPlanExecutionResponse", member="actualRecoveryTime")`: "The actual recovery time that Region switch calculates for a plan execution. Actual recovery time includes the time for the plan to run added to the time elapsed until the application health alarms that you've specified are healthy again."
Model, `smithy_query(query="shape", shape="ReportConfiguration")`: "Configuration for automatic report generation for plan executions. When configured, Region switch automatically generates a report after each plan execution that includes execution events, plan configuration, and CloudWatch alarm states." — and `CreatePlan`/`UpdatePlan` do persist it (src/ops/create_plan.rs:233, src/ops/update_plan.rs:210).
Test coverage: tests/all/plan_execution_listing.rs:46-64 lists `actualRecoveryTime` among the `AbbreviatedExecution` members and compares each one against what `GetPlanExecution` answers rather than against a literal null, so no test pins the null with a stated reason.

## Steps to Reproduce

1. CreatePlan with two regions, no `associatedAlarms`, a `reportConfiguration`, and one workflow whose only step is a `ManualApproval` block.
2. StartPlanExecution for that plan (action `activate`), then ApprovePlanExecutionStep for the step and let the clock settle.
3. GetPlanExecution for the execution: `executionState` is `completed` and `startTime`/`endTime` are both populated, yet `actualRecoveryTime` is absent and `generatedReportDetails` is absent.
4. ListPlanExecutions for the plan: the same finished execution reports `actualRecoveryTime` absent as well.
