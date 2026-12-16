Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-maintenance-window-one-time-automation-run
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-maintenance-window-one-time-automation-run ssm-maintenance-window-daily-window-first-automation-execution
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].EndTime
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].Status
Issue-Key: ssm|GetMaintenanceWindowExecution|2xx->2xx|$.EndTime
Issue-Key: ssm|GetMaintenanceWindowExecution|2xx->2xx|$.Status
Issue-Key: ssm|GetMaintenanceWindowExecutionTask|2xx->2xx|$.EndTime
Issue-Key: ssm|GetMaintenanceWindowExecutionTask|2xx->2xx|$.Status
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTaskInvocations|2xx->2xx|$.WindowExecutionTaskInvocationIdentities[*].EndTime
Issue-Key: ssm|DescribeMaintenanceWindowExecutionTaskInvocations|2xx->2xx|$.WindowExecutionTaskInvocationIdentities[*].Status
Issue-Key: ssm|GetMaintenanceWindowExecutionTaskInvocation|2xx->2xx|$.EndTime
Issue-Key: ssm|GetMaintenanceWindowExecutionTaskInvocation|2xx->2xx|$.Status
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.AutomationExecutionStatus
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.ExecutionEndTime
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].ExecutionEndTime
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].ExecutionStartTime
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Inputs
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].StepStatus
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*]
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d0db5af99de2d11fba2310abe28cfc001ee0ed7b

# Maintenance-window AUTOMATION tasks never complete, so every window-execution read stays IN_PROGRESS

> _Note: this issue was identified against the code base at commit `d0db5af99de2d11fba2310abe28cfc001ee0ed7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
A maintenance window with a registered AUTOMATION task fires in the emulator but the run it starts never finishes: the window execution, its task, and the task invocation all stay at Status IN_PROGRESS with no EndTime, and the Automation execution the task launched stays at AutomationExecutionStatus Pending with a step that never runs. Every read of the execution tree therefore diverges, and a second fixture shows a daily window that never produces a window execution at all. SEVEN causes are bundled here; all are status 200 -> 200 body divergences, and the first six are different read paths onto the same stuck run, each of which a client polls independently.

Related open issues that do NOT cover these steps (the replay reports owned_by empty for all seven): 20261213T034626Z-ssm-automation-a-started-execution-never-leaves-pending.md (StartAutomationExecution directly, not via a maintenance window), 20261215T170505Z-ssm-describemaintenancewindowexecutions-invents-a-pending-execution-for-a.md (the opposite defect - an invented execution for a window that never fired) and 20261201T164352Z-cloudformation-ec2-ssm-a-maintenance-window-automation-task.md (a window task reported SUCCESS that performs no work).

--- Cause 1 of 7: DescribeMaintenanceWindowExecutions never reports the window execution SUCCESS ---
AWS: once a one-time maintenance window has run its registered AUTOMATION task, DescribeMaintenanceWindowExecutions reports that window execution with Status SUCCESS and an EndTime. Recorded behavior: {WindowExecutions: [{WindowId <the window>, WindowExecutionId, StartTime, EndTime, Status 'SUCCESS'}]}.
Emulator: reports {WindowId, WindowExecutionId, Status 'IN_PROGRESS', StartTime} with EndTime absent, and it stays that way - the replay polled for Status in ['SUCCESS'] seven times across the full 60 s budget and never saw it change.
Why: a client that waits for a maintenance window to finish before reading its results never gets a terminal status, so the wait either times out or the client proceeds believing work is still running. Nothing downstream of 'the window finished' can be driven.
Fix: the maintenance-window execution driver in the ssm service crate - the window execution must be settled to SUCCESS/FAILED with an EndTime when its tasks terminate.
Traces: ssm-maintenance-window-one-time-automation-run#task#6.

--- Cause 2 of 7: GetMaintenanceWindowExecution reports IN_PROGRESS with no EndTime ---
AWS: GetMaintenanceWindowExecution on the finished window execution returns Status SUCCESS and EndTime.
Emulator: returns Status 'IN_PROGRESS' and omits EndTime.
Why: the single-execution read a client uses after discovering the WindowExecutionId gives the same non-terminal answer, so there is no read path that reports the window as done.
Fix: same execution driver; the GetMaintenanceWindowExecution handler must project the settled status and EndTime.
Traces: ssm-maintenance-window-one-time-automation-run#task#7.

--- Cause 3 of 7: GetMaintenanceWindowExecutionTask reports IN_PROGRESS with no EndTime ---
AWS: the task-level read returns Status SUCCESS and EndTime for the completed AUTOMATION task.
Emulator: returns Status 'IN_PROGRESS' and omits EndTime.
Why: a client drilling from window execution to task to diagnose a window run cannot tell a still-running task from a finished one.
Fix: the maintenance-window task-execution state and the GetMaintenanceWindowExecutionTask handler.
Traces: ssm-maintenance-window-one-time-automation-run#task#8.

--- Cause 4 of 7: DescribeMaintenanceWindowExecutionTaskInvocations reports the invocation IN_PROGRESS with no EndTime ---
AWS: the invocation identity for the completed AUTOMATION task carries Status SUCCESS and EndTime.
Emulator: $.WindowExecutionTaskInvocationIdentities[0].Status is 'IN_PROGRESS' and .EndTime is absent.
Why: the invocation listing is where a client reads the per-target outcome of a window task; with no terminal status and no EndTime there is no per-target result to report.
Fix: the invocation records the maintenance-window executor writes, and the DescribeMaintenanceWindowExecutionTaskInvocations handler.
Traces: ssm-maintenance-window-one-time-automation-run#task#9.

--- Cause 5 of 7: GetMaintenanceWindowExecutionTaskInvocation reports IN_PROGRESS with no EndTime ---
AWS: the single-invocation read returns Status SUCCESS and EndTime.
Emulator: returns Status 'IN_PROGRESS' with EndTime absent.
Why: same as cause 4 for the single-invocation read path.
Fix: the GetMaintenanceWindowExecutionTaskInvocation handler and the same invocation state.
Traces: ssm-maintenance-window-one-time-automation-run#task#10.

--- Cause 6 of 7: the Automation execution the window task started never leaves Pending ---
AWS: GetAutomationExecution on the execution the maintenance-window AUTOMATION task launched returns AutomationExecutionStatus 'Success', an ExecutionEndTime, and StepExecutions[0] with StepStatus 'Success', ExecutionStartTime, ExecutionEndTime, Inputs (the resolved step inputs, here {'Duration': '"PT1S"'}) and Outputs ({}).
Emulator: returns AutomationExecutionStatus 'Pending' with no ExecutionEndTime, and StepExecutions[0] has StepStatus 'Pending' with ExecutionStartTime, ExecutionEndTime, Inputs and Outputs all absent - the step is registered but never executed, which is the root the first five causes surface through.
Why: the automation a maintenance window exists to run does not run. No step output, no resolved inputs, and no terminal status are ever produced, so any client that inspects the automation's steps to verify what the window did gets an empty, pending shell.
Fix: the automation execution engine's step scheduler in the ssm service crate - a run started by a maintenance-window task must be driven to a terminal status exactly as a directly started StartAutomationExecution run is.
Traces: ssm-maintenance-window-one-time-automation-run#task#11.

--- Cause 7 of 7: a daily maintenance window's first execution never appears at all ---
AWS: after a daily-schedule window's first due time passes, DescribeMaintenanceWindowExecutions returns one window execution for it with Status SUCCESS, StartTime, EndTime and the WindowId.
Emulator: returns {WindowExecutions: []} - an empty list, polled seven times across the full 60 s budget without a single execution ever appearing. So besides never settling a window execution that did start (causes 1-6), a cron/rate-scheduled window produces no execution record whatsoever.
Why: a client that registers a scheduled window and then waits for its first run observes nothing ever happening; there is no WindowExecutionId to drill into and no evidence the schedule was honoured.
Fix: the maintenance-window scheduler in the ssm service crate - a window whose schedule has become due must create a window execution and run its registered tasks.
Traces: ssm-maintenance-window-daily-window-first-automation-execution#task#6.

## Evidence
All seven causes are status 200 -> 200 body mismatches from the wire replay of trace set simparity-wire-aws-v1.

Cause 1 - ssm-maintenance-window-one-time-automation-run#task#6, DescribeMaintenanceWindowExecutions: expected {'WindowExecutions': [{'WindowId': <window>, 'WindowExecutionId': <id>, 'StartTime': <ts>, 'EndTime': <ts>, 'Status': 'SUCCESS'}]}, got {'WindowExecutions': [{'WindowId': 'mw-45d258dfbdea973f6', 'WindowExecutionId': 'a3a29bf1-fcf4-452c-8a79-d000ca3b57ad', 'Status': 'IN_PROGRESS', 'StartTime': 1797434108.032}]}. Reported keys: $.WindowExecutions[0].EndTime missing; $.WindowExecutions[0].Status expected 'SUCCESS', got 'IN_PROGRESS'; 'poll: not in ['SUCCESS'] after 7 attempt(s)'. (The window id and timestamp above are this run's values, not requirements.)

Cause 2 - ssm-maintenance-window-one-time-automation-run#task#7, GetMaintenanceWindowExecution: $.EndTime missing; $.Status expected 'SUCCESS', got 'IN_PROGRESS'.

Cause 3 - ssm-maintenance-window-one-time-automation-run#task#8, GetMaintenanceWindowExecutionTask: $.EndTime missing; $.Status expected 'SUCCESS', got 'IN_PROGRESS'.

Cause 4 - ssm-maintenance-window-one-time-automation-run#task#9, DescribeMaintenanceWindowExecutionTaskInvocations: $.WindowExecutionTaskInvocationIdentities[0].EndTime missing; .Status expected 'SUCCESS', got 'IN_PROGRESS'.

Cause 5 - ssm-maintenance-window-one-time-automation-run#task#10, GetMaintenanceWindowExecutionTaskInvocation: $.EndTime missing; $.Status expected 'SUCCESS', got 'IN_PROGRESS'.

Cause 6 - ssm-maintenance-window-one-time-automation-run#task#11, GetAutomationExecution: $.AutomationExecution.AutomationExecutionStatus expected 'Success', got 'Pending'; $.AutomationExecution.ExecutionEndTime missing; $.AutomationExecution.StepExecutions[0].ExecutionStartTime missing; .ExecutionEndTime missing; .Inputs expected {'Duration': '"PT1S"'}, got None; .Outputs expected {}, got None; .StepStatus expected 'Success', got 'Pending'.

Cause 7 - ssm-maintenance-window-daily-window-first-automation-execution#task#6, DescribeMaintenanceWindowExecutions: expected {'WindowExecutions': [{'WindowId': <window>, 'WindowExecutionId': <id>, 'StartTime': <ts>, 'EndTime': <ts>, 'Status': 'SUCCESS'}]}, got {'WindowExecutions': []}; '$: poll capped at 60s'; $.WindowExecutions[0] missing; 'poll: not in ['SUCCESS'] after 7 attempt(s) (expected 'SUCCESS', got None)'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Causes 1-6: replay fixture ssm-maintenance-window-one-time-automation-run. It creates a maintenance window with a one-time schedule, registers an AUTOMATION task on it, waits for the window to fire, then reads the execution tree at steps task#6 (DescribeMaintenanceWindowExecutions), task#7 (GetMaintenanceWindowExecution), task#8 (GetMaintenanceWindowExecutionTask), task#9 (DescribeMaintenanceWindowExecutionTaskInvocations), task#10 (GetMaintenanceWindowExecutionTaskInvocation) and task#11 (GetAutomationExecution on the launched execution). Every one of those reads returns a non-terminal status with no EndTime, and the polls exhaust the 60 s budget.
3. Cause 7: replay fixture ssm-maintenance-window-daily-window-first-automation-execution, step task#6 - register a daily-schedule window with an AUTOMATION task, wait past its first due time, then call DescribeMaintenanceWindowExecutions for that WindowId: WindowExecutions is empty and stays empty for the whole poll budget.
