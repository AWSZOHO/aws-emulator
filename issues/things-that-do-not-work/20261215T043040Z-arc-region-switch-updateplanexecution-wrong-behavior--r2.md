Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 26fd861b1dee283b2ea257bd1bd4c1b10781e598

# switchToGraceful/switchToUngraceful leaves unreached steps in the other mode when the execution-level mode already matches

_Filed: 2026-12-15T04:30:40Z_
_Operation: UpdatePlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `26fd861b1dee283b2ea257bd1bd4c1b10781e598`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`apply_execution_update`'s mode-switch arm is guarded by `execution.mode != mode`, so when the execution's own `mode` already equals the requested one the handler takes the no-op arm and re-points NO step. But the per-step path `UpdatePlanExecutionStep`/`switchToUngraceful` re-points ONE step — including a step the clock has not reached (`notStarted` is not in `FINISHED_STEP_STATUSES`) — without touching `execution.mode`. After that per-step switch, a `UpdatePlanExecution` with `switchToGraceful` is answered 200, appends no event and changes nothing, so `GetPlanExecution` keeps reporting `mode: graceful` for the execution while a step the clock has NOT reached still reports `stepMode: ungraceful` and will run in that mode. That contradicts the rule written directly above the code: the switch is documented to re-point the execution AND every step the clock has not reached, with only "a step already reached" keeping its mode.

## Evidence

Rule, in this crate's own doc for the action (`src/state.rs:1964-1966`):
```
/// * [`ExecutionUpdate::SwitchMode`] re-points it, and every step the clock has NOT
///   reached, at the given [`ExecutionMode`][MODE_GRACEFUL]; a step already reached
///   keeps the mode it ran in. One already running that mode has nothing to switch.
```
Code that breaks it (`src/state.rs:2024` and `src/state.rs:2039-2043`):
```
ExecutionUpdate::SwitchMode(mode) if execution.mode != mode => {
    ...
    for step in &mut execution.step_states {
        if step.status.as_deref() == Some(STEP_NOT_STARTED) {
            step.step_mode = Some(mode.to_string());
...
// The action asks for what the execution has already reached: it is admitted,
// and there is nothing for it to change.
ExecutionUpdate::Pause | ExecutionUpdate::Resume | ExecutionUpdate::SwitchMode(_) => {
    None
}
```
The sibling path that creates the divergence — a NOT-STARTED step is re-pointed without moving `execution.mode` (`src/state.rs:2215-2240`):
```
StepUpdate::SwitchToUngraceful => {
    if FINISHED_STEP_STATUSES.contains(&status.as_str()) {
        return StepUpdateOutcome::StepEnded { status };
    }
    ...
    if let Some(step) = execution.step_states.get_mut(index) {
        step.step_mode = Some(MODE_UNGRACEFUL.to_string());
```
and `FINISHED_STEP_STATUSES` excludes `notStarted` (`src/state.rs:202-203`): `&[STEP_COMPLETED, STEP_FAILED, STEP_CANCELED, STEP_SKIPPED]`.

Test coverage: `tests/all/plan_execution_update.rs:757-758` states "RULE 3: a mode switch re-points the execution and every step the clock has not reached" and asserts `vec!["ungraceful", "graceful"]` at `tests/all/plan_execution_update.rs:813-819` — but only for the case where the execution-level mode actually differs, so the combination below is unpinned.

## Steps to Reproduce

1. CreatePlan with a workflow carrying two manual-approval steps, `Approve` then `Confirm` (as `tests/all/plan_execution_update.rs:763-769` does).
2. StartPlanExecution with `mode: graceful`; wait for the clock so `Approve` reports `pendingApproval` and `Confirm` reports `notStarted`.
3. Call UpdatePlanExecutionStep with `stepName: Confirm`, `actionToTake: switchToUngraceful`, `comment: ""` — 200; GetPlanExecution now reports `stepStates[1].stepMode == "ungraceful"` while the execution still reports `mode == "graceful"`.
4. Call UpdatePlanExecution with `action: switchToGraceful` — 200, and no `executionBehaviorChangedToGraceful` event is appended.
5. GetPlanExecution again: `mode == "graceful"` but `stepStates[1].stepMode` is still `"ungraceful"`, i.e. the step the clock has not reached was not re-pointed at the mode the caller asked the execution to run in.
