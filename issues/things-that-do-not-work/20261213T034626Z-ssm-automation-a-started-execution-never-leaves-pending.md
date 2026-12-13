Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out ssm.rate-control-automation-with-a-timed-out-child-ends-failed ssm.rate-control-target-parameter-the-runbook-lacks-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-step-past-its-timeout-ends-the-execution-timed-out|_settle#11|AssertionError|raise AssertionError(
Issue-Key: ssm.rate-control-automation-with-a-timed-out-child-ends-failed|_settle#8|AssertionError|raise AssertionError(f"parent execution not terminal at the deadline: {rows!r}")
Issue-Key: ssm.rate-control-target-parameter-the-runbook-lacks-rejected|_settled_parent#10|AssertionError|raise AssertionError(f"control run not terminal at the deadline: {states!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81

# ssm Automation: a started execution never leaves Pending — no step ever runs, so nothing reaches a terminal status (plain, step-timeout and rate-control runs alike)

> _Note: this issue was identified against the code base at commit `4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Cause 1 of 1: StartAutomationExecution accepts a runbook, mints a UUID execution id and records the execution, but the automation engine never advances it. The execution sits in AutomationExecutionStatus 'Pending' indefinitely — its mainSteps are never executed, step timeouts are never evaluated, and for a rate-control run no per-value child execution is ever created and the parent never aggregates. Three independent checks fail on exactly this one observation.

AWS: Smithy (service-com-amazonaws-ssm-amazonssm): StartAutomationExecution -> StartAutomationExecutionResult.AutomationExecutionId; GetAutomationExecution -> AutomationExecution.AutomationExecutionStatus and DescribeAutomationExecutions -> AutomationExecutionMetadata.AutomationExecutionStatus are both typed by the enum AutomationExecutionStatus, whose values are Pending, InProgress, Waiting, Success, TimedOut, Cancelling, Cancelled, Failed, PendingApproval, Approved, Rejected, Scheduled, RunbookInProgress, PendingChangeCalendarOverride, ChangeCalendarOverrideApproved, ChangeCalendarOverrideRejected, CompletedWithSuccess, CompletedWithFailure, Exited. 'Pending' is the pre-dispatch state only; AWS moves a started run through InProgress to a terminal value. For the specific trajectories these checks assert:
  * A schemaVersion 0.3 runbook with a single aws:sleep step whose Duration resolves to PT1S and whose timeoutSeconds is 10 ends Success, and DescribeAutomationStepExecutions reports that step StepStatus 'Success'.
  * The same runbook with Duration PT90S outlives its 10 s timeoutSeconds; under the default Abort onTimeout the step ends StepStatus 'TimedOut' and the whole execution ends AutomationExecutionStatus 'TimedOut', reported identically by GetAutomationExecution and by DescribeAutomationExecutions filtered on ExecutionId (AWS docs: Systems Manager User Guide, "Handling timeouts in Automation").
  * A rate-control run (TargetParameterName plus Targets Key=ParameterValues) starts one child execution per parameter value, each child keeping its own terminal status; a parent whose children are one Success and one TimedOut ends 'Failed', and GetAutomationExecution and DescribeAutomationExecutions agree on that parent status (AWS docs: "Running automations at scale").

Emulator: every started execution is still 'Pending' when the check's deadline expires (240 s and 300 s deadlines in the three checks). The rate-control parent's DescribeAutomationExecutions row shows the request echoed back correctly — Mode 'Auto', TargetParameterName 'Pause', Targets [{Key: ParameterValues, Values: [PT1S, PT60S]}], ResolvedTargets {ParameterValues: [PT1S, PT60S], Truncated: false}, MaxConcurrency '2', MaxErrors '1', AutomationType 'Local' — with AutomationExecutionStatus 'Pending', Outputs {} and no end time, and no child executions discoverable under Filters Key=ParameterExecutionId/ParentExecutionId. So the request is parsed and persisted but never dispatched: there is no step executor, no step-timeout clock and no parent/child fan-out. The third check's negative half (refusing a TargetParameterName the runbook does not declare) is not what fails — its positive control run is what never settles, two execution ids both reading 'Pending'.

Why: a client that starts an automation and polls GetAutomationExecution or DescribeAutomationExecutions for a terminal status — the documented and universal way to drive SSM Automation, used by the console, the CLI's `ssm wait`, CloudFormation/Quick Setup lifecycle hooks and maintenance-window automation tasks — hangs forever. No runbook ever produces outputs, no step ever times out, no failure is ever surfaced, and any orchestration gated on automation completion deadlocks rather than failing loudly.

Fix: the SSM automation execution engine — the component that should drive a persisted execution from Pending through InProgress to a terminal status: dispatch of mainSteps actions (at minimum aws:sleep), enforcement of each step's timeoutSeconds with the default Abort onTimeout mapping to StepStatus/AutomationExecutionStatus 'TimedOut', population of DescribeAutomationStepExecutions, and the rate-control fan-out that creates one child per resolved parameter value and rolls the children's terminal statuses up into the parent ('Failed' when any child did not succeed). It belongs with the StartAutomationExecution handler's state, not in the request validation, which already behaves.

Related but NOT covering this: open issues 20261209T161250Z-ssm-6-causes-automation-never-runs-oncancel-handlers.md (onCancel handlers / TargetsSummary / target refusals), 20261208T090000Z-ssm-automation-signal-and-idempotency-refusal-wording.md and 20261124T150000Z-ssm-sendautomationsignal-invalid-state-refusal-message.md (refusal wording), 20261209T123728Z-ssm-refuses-requests-aws-serves-valid-automation-parameter.md (calls answered 400) and 20261209T123728Z-ssm-automation-metadata-node-availability-zone-and-session.md (metadata shape). None of them states that a started execution never advances out of Pending.

Traces: the three failing checks listed under trace_ids, all three failing on the same 'Pending'-at-the-deadline assertion.

## Evidence
Check ssm.automation-step-past-its-timeout-ends-the-execution-timed-out:
  expected: the PT1S run reaches AutomationExecutionStatus 'Success' (step StepStatus 'Success'); the PT90S run reaches 'TimedOut' (step StepStatus 'TimedOut'), and DescribeAutomationExecutions filtered Key=ExecutionId reports ['TimedOut'].
  actual:   AssertionError: execution still 'Pending' at the deadline (GetAutomationExecution polled for 240 s on the PT1S run — it never even leaves Pending, so the timeout half is never reached).

Check ssm.rate-control-automation-with-a-timed-out-child-ends-failed:
  expected: one child per ParameterValues entry, child statuses {('PT1S',): ['Success'], ('PT60S',): ['TimedOut']}, parent AutomationExecutionStatus 'Failed', agreeing between GetAutomationExecution and DescribeAutomationExecutions.
  actual:   AssertionError: parent execution not terminal at the deadline: [{'AutomationExecutionId': '<uuid>', 'DocumentName': 'sim2real-ratectl-rb-<suffix>', 'DocumentVersion': '1', 'AutomationExecutionStatus': 'Pending', 'ExecutionStartTime': <ts>, 'ExecutedBy': 'arn:aws:iam::<account>:user/emulator', 'LogFile': '', 'Outputs': {}, 'Mode': 'Auto', 'TargetParameterName': 'Pause', 'Targets': [{'Key': 'ParameterValues', 'Values': ['PT1S', 'PT60S']}], 'ResolvedTargets': {'ParameterValues': ['PT1S', 'PT60S'], 'Truncated': False}, 'MaxConcurrency': '2', 'MaxErrors': '1', 'AutomationType': 'Local'}] — targets resolved, no children, status never advanced (ids/timestamps/account above are per-run values, not requirements).

Check ssm.rate-control-target-parameter-the-runbook-lacks-rejected:
  expected: after the undeclared-TargetParameterName start is refused, the positive control run settles to a terminal status.
  actual:   AssertionError: control run not terminal at the deadline: {'<uuid-1>': 'Pending', '<uuid-2>': 'Pending'}.

Common shape: AutomationExecutionStatus stays at the enum's pre-dispatch value 'Pending' for every started execution, for 240-300 s, with Outputs {} and no end time.

## Steps to Reproduce
1. Boot the emulator and point an ssm client at it.
2. CreateDocument with DocumentType='Automation', DocumentFormat='JSON' and content:
   {"schemaVersion":"0.3","description":"pause","parameters":{"Pause":{"type":"String","description":"ISO 8601 pause length"}},"mainSteps":[{"name":"HoldOn","action":"aws:sleep","timeoutSeconds":10,"inputs":{"Duration":"{{ Pause }}"}}]}
3. StartAutomationExecution(DocumentName=<that document>, Parameters={"Pause":["PT1S"]}). Poll GetAutomationExecution(AutomationExecutionId=...).AutomationExecution.AutomationExecutionStatus.
   Observed: 'Pending' forever. Expected: 'InProgress' then 'Success', with DescribeAutomationStepExecutions reporting step 'HoldOn' StepStatus 'Success'.
4. StartAutomationExecution with Parameters={"Pause":["PT90S"]} on the same document and poll the same way.
   Observed: 'Pending' forever. Expected: 'TimedOut' (step StepStatus 'TimedOut') because the 90 s pause outlives the step's timeoutSeconds=10 under the default Abort onTimeout; DescribeAutomationExecutions(Filters=[{Key:'ExecutionId',Values:[id]}]) must report 'TimedOut' too.
5. StartAutomationExecution(DocumentName=<that document>, TargetParameterName='Pause', Targets=[{Key:'ParameterValues',Values:['PT1S','PT60S']}], MaxConcurrency='2', MaxErrors='1'). Poll DescribeAutomationExecutions(Filters=[{Key:'ExecutionId',Values:[parent]}]) and DescribeAutomationExecutions(Filters=[{Key:'ParentExecutionId',Values:[parent]}]).
   Observed: parent 'Pending', zero children. Expected: one child per parameter value — the PT1S child 'Success', the PT60S child 'TimedOut' — and the parent 'Failed'.
