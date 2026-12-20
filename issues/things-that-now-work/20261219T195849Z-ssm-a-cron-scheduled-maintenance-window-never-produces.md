Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed ssm.maintenance-window-execution-task-invocation-lifecycle
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed|_poll#23|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {last!r}")
Issue-Key: ssm.maintenance-window-execution-task-invocation-lifecycle|_poll_until#9|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a95d0c8548c840074eaa33bd4bd161e7c0849e29

# ssm: a cron-scheduled maintenance window never produces a window execution, so no task/invocation records are ever created

> _Note: this issue was identified against the code base at commit `a95d0c8548c840074eaa33bd4bd161e7c0849e29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
Cause 1 of 1: a maintenance window whose schedule has fired never yields a window execution, so every read that starts from a WindowExecutionId is unreachable.

AWS: Smithy: DescribeMaintenanceWindowExecutions returns WindowExecutions as a list of MaintenanceWindowExecution, each carrying WindowId, WindowExecutionId and Status (enum MaintenanceWindowExecutionStatus: PENDING, IN_PROGRESS, SUCCESS, FAILED, TIMED_OUT, CANCELLING, CANCELLED, SKIPPED_OVERLAPPING); the operation models no client error for a window that simply has not fired yet. GetMaintenanceWindowExecution then reports that execution's Status and TaskIds, DescribeMaintenanceWindowExecutionTasks reports one WindowExecutionTaskIdentity per registered task (Type/TaskArn/Status, with TaskExecutionId), and DescribeMaintenanceWindowExecutionTaskInvocations / GetMaintenanceWindowExecutionTaskInvocation report the per-invocation record (InvocationId, TaskType, ExecutionId of the automation it started). On AWS a window created with Schedule=cron(0/1 * * * ? *), Duration=1, Cutoff=0 and one registered task (AUTOMATION or a targetless LAMBDA task) fires within a minute and DescribeMaintenanceWindowExecutions for that WindowId then lists at least one execution whose Status is not SKIPPED_OVERLAPPING. Recorded behavior for the AUTOMATION case: a step that exceeds its timeoutSeconds ends the automation TimedOut while the window reports that run FAILED at the invocation, task and window-execution level.

Emulator: DescribeMaintenanceWindowExecutions keeps answering 200 with WindowExecutions: [] for the whole poll after the task is registered and the cron has had minutes to fire — the AUTOMATION check reads [] for its entire 30 s budget, and the LAMBDA lifecycle check is still polling _first_execution_id when the harness kills it at the 60 s budget. Because no execution is ever listed, no TaskExecutionId and no InvocationId exist either, so GetMaintenanceWindowExecution, DescribeMaintenanceWindowExecutionTasks, DescribeMaintenanceWindowExecutionTaskInvocations and GetMaintenanceWindowExecutionTaskInvocation are never reachable at all.

Why: a client that registers a task on a scheduled window and waits for it to run waits forever. Maintenance windows are a scheduler: the whole point is that the registered RUN_COMMAND/AUTOMATION/LAMBDA/STEP_FUNCTIONS task fires on the schedule and leaves an auditable execution -> task -> invocation chain. With no execution ever created, the schedule has no observable effect, nothing the window starts can be correlated back to it, and every downstream status mapping (an automation that times out making the window execution FAILED, not TIMED_OUT) is untestable.

Fix: the maintenance-window scheduler and the window-execution state that backs DescribeMaintenanceWindowExecutions — a window whose cron fires inside its Duration must create a window execution, then a task execution per registered task and an invocation record per invocation, and must propagate each task's terminal status up to the window execution.

Related but NOT covering this: open issue 20261219T154530Z-ssm-maintenance-window-executions-and-the-aws-managed.md describes the same empty-WindowExecutions fault from the wire corpus (its Cause 2 of 3) and open issue 20261219T154035Z-iam-ssm-stepfunctions-a-step-functions-maintenance-window--r2.md describes the STEP_FUNCTIONS task variant; the replay reports both behavioral checks below as owned by neither.

Traces: ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed, ssm.maintenance-window-execution-task-invocation-lifecycle.

## Evidence
ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed — AssertionError: "a window execution that runs its task not reached in 30s; last read []" (the poll filters out SKIPPED_OVERLAPPING; the emulator returned no executions at all). The check never got far enough to assert the expected chain: one AUTOMATION task with Status 'FAILED', one invocation with Status 'FAILED', and GetAutomationExecution reporting AutomationExecutionStatus 'TimedOut' with its single step 'pause' TimedOut.

ssm.maintenance-window-execution-task-invocation-lifecycle — "Check timed out after 60.0s" while polling _first_execution_id (describe_maintenance_window_executions(WindowId=...) -> WindowExecutions[0].WindowExecutionId) for a targetless LAMBDA task registered on a cron(0/1 * * * ? *) window. The assertions it never reached: get_maintenance_window_execution_task returns Type 'LAMBDA' with TaskArn equal to the created function ARN, and get_maintenance_window_execution_task_invocation echoes WindowExecutionId/TaskExecutionId/InvocationId with TaskType 'LAMBDA'.

In both cases the response is a well-formed 200 with an empty WindowExecutions list — not an error — so the divergence is purely that the schedule produces no execution.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay simparity-behavioral-aws-v1.
2. Representative: ssm.create_maintenance_window(Schedule='cron(0/1 * * * ? *)', ScheduleTimezone='UTC', Duration=1, Cutoff=0, AllowUnassociatedTargets=False) then ssm.register_task_with_maintenance_window(WindowId=..., TaskType='AUTOMATION', TaskArn=<an Automation document whose only aws:sleep step has timeoutSeconds below its Duration>, ServiceRoleArn=<role trusting ssm.amazonaws.com>, Priority=1). Poll ssm.describe_maintenance_window_executions(WindowId=...) — it must list a window execution whose Status is not SKIPPED_OVERLAPPING; the emulator returns WindowExecutions: [] indefinitely.
3. Then assert the chain: describe_maintenance_window_execution_tasks -> one AUTOMATION task ending FAILED; describe_maintenance_window_execution_task_invocations -> one invocation FAILED naming an automation execution id; get_automation_execution -> AutomationExecutionStatus 'TimedOut' with the step TimedOut; the window execution itself FAILED.
4. Re-replay every check id in trace_ids (the LAMBDA variant exercises the same scheduler with TaskType='LAMBDA' and a targetless task). Both must pass before closing.
