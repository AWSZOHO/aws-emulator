Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.maintenance-window-task-update-and-schedule
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.maintenance-window-task-update-and-schedule|run#23|AssertionError|assert executions == [], f"a never-run window must report no executions: {executions}"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a32f948afc90d47aa7afdf32746503337ccc1e1b

# ssm DescribeMaintenanceWindowExecutions invents a PENDING execution for a maintenance window whose schedule has never fired

> _Note: this issue was identified against the code base at commit `a32f948afc90d47aa7afdf32746503337ccc1e1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
Cause 1 of 1: DescribeMaintenanceWindowExecutions returns an execution record for a maintenance window that has never run — one is minted at registration time instead of when a window occurrence actually starts.

AWS: Smithy (com.amazonaws.ssm#AmazonSSM): DescribeMaintenanceWindowExecutions(WindowId: MaintenanceWindowId, pattern ^mw-[0-9a-f]{17}$) returns WindowExecutions, a MaintenanceWindowExecutionList of MaintenanceWindowExecution {WindowId, WindowExecutionId (36-char UUID), Status (enum PENDING|IN_PROGRESS|SUCCESS|FAILED|TIMED_OUT|CANCELLING|CANCELLED|SKIPPED_OVERLAPPING), StatusDetails, StartTime, EndTime}; the shape's own doc is "Describes the information about an execution of a maintenance window" — i.e. one entry per execution that has actually begun, StartTime being "the time the execution started". A window created moments ago with Schedule cron(0 10 * * ? *) has had no occurrence yet, so AWS answers HTTP 200 with WindowExecutions: []. Future occurrences are reported by a DIFFERENT operation, DescribeMaintenanceWindowSchedule, whose output member is ScheduledWindowExecutions; a projected occurrence is not an execution, and registering a target or a task does not start one.

Emulator: immediately after CreateMaintenanceWindow(Schedule="cron(0 10 * * ? *)", Duration=2, Cutoff=1, AllowUnassociatedTargets=true) + RegisterTargetWithMaintenanceWindow + RegisterTaskWithMaintenanceWindow, DescribeMaintenanceWindowExecutions(WindowId) returns a single entry: [{'WindowId': 'mw-<17 hex>', 'WindowExecutionId': '<uuid>', 'Status': 'PENDING', 'StartTime': <the registration instant>}]. The window id, the execution uuid and the timestamp are this run's values; the defect is that ANY entry exists, and that its StartTime is the registration instant rather than an occurrence start.

Why: a client that reads DescribeMaintenanceWindowExecutions to decide whether a window has ever run — the normal way to confirm "my window has not executed yet" or to find the WindowExecutionId to pass to GetMaintenanceWindowExecution / CancelMaintenanceWindowExecution — is told an execution is PENDING for a window whose cron will not fire for hours. Dashboards and runbooks that gate on "no executions yet" take the wrong branch, and the phantom WindowExecutionId refers to an execution with no tasks behind it.

Fix: the DescribeMaintenanceWindowExecutions handler and the maintenance-window state behind it — an execution record (and its WindowExecutionId/StartTime) must be created only when an occurrence of the window actually starts, and registering a target or task must create none; projected occurrences belong to DescribeMaintenanceWindowSchedule's ScheduledWindowExecutions only.

Note on coverage: because the check aborts at this assertion, the legs AFTER it in the same check were never exercised and remain unverified by this run (CancelMaintenanceWindowExecution on an unknown id must fail DoesNotExistException with message "Resource does not exist in the data store."; after DeregisterTaskFromMaintenanceWindow, GetMaintenanceWindowTask and UpdateMaintenanceWindowTask on the dead task id must fail DoesNotExistException with message "Maintenance window task <WindowTaskId> does not exist", the id being the request's value). No open issue carries this check's replay key; the nearest open issues — 20261201T164352Z-cloudformation-ec2-ssm-a-maintenance-window-automation-task.md (an AUTOMATION task reported SUCCESS without stopping its instance) and 20261209T124555Z-cloudformation-ssm-stacks-containing-ssm-association-or-maintenancewindow-resources-never.md (CloudFormation stacks with MaintenanceWindow resources never settling) — describe different causes and do not cover it.

Traces: ssm.maintenance-window-task-update-and-schedule (verdict mismatch).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout; service token `ssm` 437/468 (93%), 31 failed, of which this check is the only one neither ALREADY FILED nor OWNED apart from two that fail on missing runner tooling.

Check: ssm.maintenance-window-task-update-and-schedule
Verdict: mismatch
Detail: File "check_ssm_maintenance_window_task_update_and_schedule.py", line 99, in run
  assert executions == [], f"a never-run window must report no executions: {executions}"
  AssertionError: a never-run window must report no executions: [{'WindowId': 'mw-f460e029cc60a1b0a', 'WindowExecutionId': 'a0430fb0-3be0-4729-9354-588f0ae8186a', 'Status': 'PENDING', 'StartTime': datetime.datetime(2026, 12, 15, 16, 53, 21, 44000, tzinfo=tzlocal())}]

Expected (AWS): HTTP 200 with WindowExecutions: [] for a window created seconds earlier whose cron(0 10 * * ? *) occurrence has not come round, while DescribeMaintenanceWindowSchedule for the same window returns a non-empty ScheduledWindowExecutions list of FUTURE occurrences.
Actual (emulator): HTTP 200 with one MaintenanceWindowExecution, Status 'PENDING', StartTime equal to the registration instant. The concrete window id `mw-f460e029cc60a1b0a`, execution id `a0430fb0-3be0-4729-9354-588f0ae8186a` and timestamp are per-run values filling the template; the requirement is an EMPTY list until an occurrence starts.

The preceding legs of the check passed, so GetMaintenanceWindowTask / UpdateMaintenanceWindowTask round-trips (MaxConcurrency 1 -> 2, MaxErrors preserved by a partial update), UpdateMaintenanceWindowTarget and DescribeMaintenanceWindowSchedule are not implicated.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ssm CreateMaintenanceWindow(Name=<unique>, Schedule="cron(0 10 * * ? *)", Duration=2, Cutoff=1, AllowUnassociatedTargets=true) -> WindowId.
3. ssm RegisterTargetWithMaintenanceWindow(WindowId, ResourceType="INSTANCE", Targets=[{Key: "InstanceIds", Values: ["i-0123456789abcdef0"]}]) -> WindowTargetId.
4. ssm RegisterTaskWithMaintenanceWindow(WindowId, Targets=[{Key: "WindowTargetIds", Values: [WindowTargetId]}], TaskArn="AWS-RunShellScript", TaskType="RUN_COMMAND", MaxConcurrency="1", MaxErrors="1", Priority=1) -> WindowTaskId.
5. ssm DescribeMaintenanceWindowSchedule(WindowId) — expected and observed: a non-empty ScheduledWindowExecutions projection.
6. ssm DescribeMaintenanceWindowExecutions(WindowId). Expected: WindowExecutions == []. Actual: one entry with Status 'PENDING' and StartTime at the registration instant.
7. Re-replay check ssm.maintenance-window-task-update-and-schedule; it must then continue past line 99 through the CancelMaintenanceWindowExecution and post-deregistration DoesNotExistException legs.
