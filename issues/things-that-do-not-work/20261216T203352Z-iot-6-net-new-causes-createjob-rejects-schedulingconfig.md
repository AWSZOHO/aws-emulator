Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.create-job-rolls-out-in-progress-while-a-scheduled-twin-waits iot.scheduled-job-withheld-from-device-and-delete-without-force-rejected iot.cancel-job-cancels-queued-executions-and-spares-started-ones iot.start-command-execution-parameter-outside-value-condition-rejected iot.start-command-execution-on-pending-deletion-command-rejected iot.command-execution-device-rejection-reported-and-listed iot.list-command-executions-timed-out-filter-follows-device-override
Issue-Key: iot|CreateJob|InvalidRequestException
Issue-Key: iot|CancelJob|InvalidRequestException
Issue-Key: iot.start-command-execution-parameter-outside-value-condition-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: iot.start-command-execution-on-pending-deletion-command-rejected|run#23|AssertionError|assert message.startswith("The command ") and message.endswith(" is pending for deletion."), (
Issue-Key: iot.command-execution-device-rejection-reported-and-listed|run#38|AssertionError|assert len(accepted) == 1, f"expected the REJECTED report acknowledged once, got {accepted!r}"
Issue-Key: iot.list-command-executions-timed-out-filter-follows-device-override|_wait_for#38|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: b8a141416efd2dfbe5066a53ab27fe0d8c5a13de

# iot: 6 net-new causes — CreateJob rejects schedulingConfig outright, a forced CancelJob on an already-CANCELED job is refused, StartCommandExecution skips valueConditions and mis-words the pending-deletion refusal, and the Commands MQTT plane neither acknowledges a device report nor settles an expired execution

> _Note: this issue was identified against the code base at commit `b8a141416efd2dfbe5066a53ab27fe0d8c5a13de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Six independent root causes in the emulator's IoT jobs and IoT Commands planes, all surfaced by behavioral checks the suite lists under `### iot`. They are numbered below; each must be closed before this issue is submitted.

--- Cause 1 of 6: CreateJob refuses any schedulingConfig instead of scheduling the job ---
AWS: Smithy `CreateJob.schedulingConfig -> SchedulingConfig {startTime, endTime, endBehavior, maintenanceWindows}` is a modeled, optional input member. Its documentation states `startTime` "can be scheduled up to a year in advance and must be scheduled a minimum of thirty minutes from the current time" and that the job "will begin rollout of the job document to all devices in the target group" at that time. `JobStatus` includes `SCHEDULED`, so a job created with a future `startTime` is accepted (HTTP 200, jobArn/jobId/description) and DescribeJob reports it `SCHEDULED` with no job executions rolled out to the targets; devices see nothing from it until the start time. `CreateJob`'s modeled errors are InvalidRequestException/LimitExceededException/ResourceAlreadyExistsException/ResourceNotFoundException/ServiceUnavailableException/ThrottlingException — none of which AWS returns for a well-formed schedulingConfig.
Emulator: every CreateJob carrying `schedulingConfig` is refused with HTTP 400 `InvalidRequestException` and the emulator-authored message `schedulingConfig is not supported: this emulator dispatches a job's executions when the job is created`. That message is entirely the emulator's own text — AWS has no such sentence and no such refusal class for this input.
Why: a client that schedules a fleet rollout (the normal way maintenance windows and deferred OTA rollouts are driven) can create no job at all. Nothing downstream of a scheduled job — SCHEDULED status, withholding executions from the device until startTime, DeleteJob being refused while the job is live — is reachable.
Fix: the CreateJob handler's input handling and the job state machine: accept `schedulingConfig`, validate `startTime`/`endTime` as AWS does (minimum 30 minutes out, ≤1 year ahead for startTime, ≤2 years for endTime, minimum 30 minutes between them), persist the job in `SCHEDULED`, and withhold rollout of the job's executions until `startTime`.
Traces: iot.create-job-rolls-out-in-progress-while-a-scheduled-twin-waits, iot.scheduled-job-withheld-from-device-and-delete-without-force-rejected (both die on the CreateJob call itself, so the rest of each scenario is unexercised).

--- Cause 2 of 6: CancelJob with force=true on an already-CANCELED job is refused instead of cancelling its still-running executions ---
AWS: Smithy `CancelJob` takes `force` (`@httpQuery("force")`, default false) on `PUT /jobs/{jobId}/cancel`. A plain CancelJob moves the job to CANCELED and cancels only its QUEUED executions, deliberately leaving IN_PROGRESS and terminal executions alone; a subsequent forced CancelJob on that same (now CANCELED) job is the documented way to also cancel the executions that were already IN_PROGRESS. The recording shows the forced call succeeding with HTTP 200 and the previously IN_PROGRESS execution reaching CANCELED while the SUCCEEDED one stays SUCCEEDED.
Emulator: the second, forced call is refused with HTTP 400 `InvalidRequestException` and the message `Job <jobId> in status CANCELED cannot be canceled.` The first (non-forced) cancel behaves correctly — the job reaches CANCELED, the QUEUED execution is cancelled, the IN_PROGRESS and SUCCEEDED ones are spared — so the defect is purely the state guard on the second call: the handler rejects CancelJob on a CANCELED job without first considering `force`. (Fixed text `Job ` / ` in status ` / ` cannot be canceled.` with the jobId and the current status taken from the request and state — this message should not be produced at all for a forced cancel of a CANCELED job that still has non-terminal executions.)
Why: there is no way to stop a rollout that has already started on devices. The two-step "cancel, then force-cancel the stragglers" operator flow is permanently blocked after the first cancel.
Fix: the CancelJob handler's precondition check — when `force=true`, allow the call on a job already in CANCELED and cancel its IN_PROGRESS (non-terminal) executions, leaving terminal ones (SUCCEEDED/FAILED) untouched.
Traces: iot.cancel-job-cancels-queued-executions-and-spares-started-ones.

--- Cause 3 of 6: StartCommandExecution does not evaluate a command parameter's valueConditions ---
AWS: Smithy `CommandParameter.valueConditions -> CommandParameterValueConditionList`, documented as "The list of conditions that a command parameter value must satisfy to create a command execution", with `CommandParameterValueCondition {comparisonOperator (required), operand (required)}` and the note "IN_RANGE, and NOT_IN_RANGE operators include boundary values." A StartCommandExecution whose parameter value falls outside an IN_RANGE condition is refused with HTTP 400 `ValidationException`, message `Request does not satisfy value conditions`, and no command execution is recorded (ListCommandExecutions on the target shows nothing for the refused call). Values exactly at either bound are accepted and kept as sent; an omitted parameter takes its `defaultValue`.
Emulator: a parameter value outside the condition (`{"level": {"I": 19}}` against `IN_RANGE [20, 80]`, and likewise `81`) is accepted — HTTP 200 with a freshly minted `executionId` — so the condition is never evaluated and an execution is created for a request AWS refuses.
Why: a client relying on the service to enforce its command's declared parameter bounds gets out-of-range values dispatched to devices, and sees extra executions on the target that AWS would never have created.
Fix: StartCommandExecution's parameter validation — resolve each parameter against the command's mandatory/optional parameter definitions and evaluate every `valueCondition` (inclusive bounds for IN_RANGE/NOT_IN_RANGE) before any execution state is written.
Traces: iot.start-command-execution-parameter-outside-value-condition-rejected.

--- Cause 4 of 6: the pending-deletion StartCommandExecution refusal carries the wrong message ---
AWS: after DeleteCommand (HTTP 202) the command reports `pendingDeletion: true`, and a StartCommandExecution naming it is refused with HTTP 400 `ValidationException` whose message is `The command <commandId> is pending for deletion.` — fixed text `The command ` and ` is pending for deletion.` with the command id taken from the request's commandArn.
Emulator: the error class and status are right, but the message is `The command <commandId> has been deprecated.` — the emulator serves the deprecation sentence for the pending-deletion state. A message that differs from AWS's wording is a defect; note this is the same family as the open issue 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md (emulator-authored messages), which does not name this operation or state and therefore does not cover it.
Why: clients and operators that branch on the refusal text (deprecated vs. pending deletion are two different command states with different remedies) are told the wrong thing about why the start was refused.
Fix: the StartCommandExecution pre-flight refusal that inspects the command's state — emit the pending-deletion sentence for `pendingDeletion`, keeping the deprecation sentence for a deprecated command.
Traces: iot.start-command-execution-on-pending-deletion-command-rejected.

--- Cause 5 of 6: a device's command-execution status report is never acknowledged on the reserved accepted topic ---
AWS: recorded behavior only (the reserved `$aws/commands/*` MQTT topics are not in the Smithy model). When a device publishes a status report to `$aws/commands/things/<thingName>/executions/<executionId>/response/json`, AWS IoT applies it AND publishes exactly one acknowledgement to `$aws/commands/things/<thingName>/executions/<executionId>/response/accepted/json`, which the device receives through its `.../response/accepted/json` subscription.
Emulator: the report itself is applied correctly — GetCommandExecution reads `REJECTED` with the device's `statusReason` and a `completedAt`, and ListCommandExecutions(status=REJECTED) lists exactly that execution — but no message is ever delivered on the `response/accepted/json` topic: the device's received list for that topic is empty (`expected the REJECTED report acknowledged once, got []`).
Why: a device has no way to learn that its terminal report was taken. Firmware that waits for the accepted acknowledgement before clearing local state (the pattern the reserved-topic contract exists for) retries or stalls forever, even though the cloud already recorded the outcome.
Fix: the MQTT broker's handler for the reserved `$aws/commands/.../response/json` topic — after applying the reported status, publish the acknowledgement payload to the matching `.../response/accepted/json` topic (and the rejected counterpart for a report it does not accept).
Traces: iot.command-execution-device-rejection-reported-and-listed.

--- Cause 6 of 6: the expire-then-late-report command-execution scenario never reaches a verdict ---
AWS: recorded behavior only for the MQTT leg; `CommandExecutionStatus` includes `TIMED_OUT` and `GetCommandExecution` returns `statusReason`/`completedAt`. An execution started with `executionTimeoutSeconds=10` that the device never answers is moved by AWS IoT to `TIMED_OUT` with `statusReason.reasonCode = $NO_RESPONSE_FROM_DEVICE` shortly after the timeout, is listed by ListCommandExecutions(status=TIMED_OUT) and not under SUCCEEDED; a cloud-set timeout is not terminal, so the device's later `SUCCEEDED` report on `$aws/commands/.../response/json` moves it to SUCCEEDED with a `completedAt` and moves it out of the TIMED_OUT listing into the SUCCEEDED one. The whole sequence is observable in well under a minute.
Emulator: the check never completes — it is cut off at its 60 s budget with no assertion having fired, so none of these transitions is observed in the time AWS needs for all of them. Hypothesis: the emulator either never expires the unanswered execution at `executionTimeoutSeconds` (leaving it CREATED/IN_PROGRESS past the first wait) or never accepts the device's late report over a TIMED_OUT execution, so one of the two state waits blocks indefinitely. Related fixed work on this surface (20261209T134023Z-iot-getcommandexecution-on-a-cloud-side-timed-out-execution.md, 20261211T230858Z-iot-jobs-data-plane-startcommandexecution-wrong-behavior--r2.md) addressed how a timed-out execution is *read*, not whether this expire-then-override sequence completes; neither covers this stall.
Why: a client cannot observe a command timing out or a device's late answer superseding it, and a status-filtered listing of command executions never settles — the executionTimeoutSeconds contract is unobservable.
Fix: the command-execution timeout sweep in the Commands state (expire at `executionTimeoutSeconds` with `$NO_RESPONSE_FROM_DEVICE`) and the reserved-topic report handler's treatment of a TIMED_OUT execution as non-terminal, plus the ListCommandExecutions status index that must follow both transitions.
Traces: iot.list-command-executions-timed-out-filter-follows-device-override.

## Evidence
Suite: 49/56 passed; iot 32/39 (82%), 7 failed; iot-jobs-data 17/17 ✓. No failing check was marked ALREADY FILED or OWNED by an open issue.

Cause 1 — iot.create-job-rolls-out-in-progress-while-a-scheduled-twin-waits and iot.scheduled-job-withheld-from-device-and-delete-without-force-rejected:
  expected: CreateJob with schedulingConfig.startTime ~30+ minutes out -> HTTP 200; DescribeJob status SCHEDULED; no executions rolled out to targets.
  actual:   botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the CreateJob operation: schedulingConfig is not supported: this emulator dispatches a job's executions when the job is created

Cause 2 — iot.cancel-job-cancels-queued-executions-and-spares-started-ones:
  expected: after a plain CancelJob has moved the job to CANCELED (QUEUED execution CANCELED, IN_PROGRESS and SUCCEEDED spared — all verified as passing), `cancel_job(jobId=..., force=True)` -> HTTP 200 and the IN_PROGRESS execution reaches CANCELED while the SUCCEEDED one stays SUCCEEDED.
  actual:   botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the CancelJob operation: Job <jobId> in status CANCELED cannot be canceled.

Cause 3 — iot.start-command-execution-parameter-outside-value-condition-rejected (command parameter `level`, type INTEGER, defaultValue {"I": 50}, valueConditions [{comparisonOperator: IN_RANGE, operand: {numberRange: {min: "20", max: "80"}}}]):
  expected: start_command_execution(parameters={"level": {"I": 19}}) -> HTTP 400 ValidationException, message "Request does not satisfy value conditions" (same for {"I": 81}), and no execution recorded.
  actual:   HTTP 200 {'executionId': '<32 hex chars>'} — the request succeeded.

Cause 4 — iot.start-command-execution-on-pending-deletion-command-rejected:
  expected: ValidationException, message "The command <commandId> is pending for deletion."
  actual:   ValidationException, message "The command <commandId> has been deprecated."
  (AssertionError: StartCommandExecution message 'The command sim2real-cmdgone-<suffix> has been deprecated.' is not 'The command <id> is pending for deletion.')

Cause 5 — iot.command-execution-device-rejection-reported-and-listed:
  expected: after the device publishes {"status":"REJECTED", "statusReason":{...}} to $aws/commands/things/<thing>/executions/<id>/response/json, exactly one message is received on $aws/commands/things/<thing>/executions/<id>/response/accepted/json.
  actual:   AssertionError: expected the REJECTED report acknowledged once, got []
  (the preceding assertions — status REJECTED, statusReason echoed, completedAt present, ListCommandExecutions(status=REJECTED) returning exactly that execution — all passed.)

Cause 6 — iot.list-command-executions-timed-out-filter-follows-device-override:
  expected: the execution started with executionTimeoutSeconds=10 and never answered reaches TIMED_OUT with statusReason.reasonCode "$NO_RESPONSE_FROM_DEVICE", is the only one listed under TIMED_OUT while its answered twin is listed under SUCCEEDED, and the device's late SUCCEEDED report moves it to SUCCEEDED with a completedAt and empties the TIMED_OUT listing.
  actual:   Error: Check timed out after 60.0s — no assertion reached; none of the transitions was observed.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite); all seven failures below are under the `iot` heading.
2. Cause 1: CreateJob with targets=[thingArn], a document, and schedulingConfig={"startTime": "<YYYY-MM-DD>T<HH:MM> ~45 minutes from now"} -> observe HTTP 400 InvalidRequestException "schedulingConfig is not supported: ..." instead of a 200 and a SCHEDULED job. Replay iot.create-job-rolls-out-in-progress-while-a-scheduled-twin-waits and iot.scheduled-job-withheld-from-device-and-delete-without-force-rejected.
3. Cause 2: create a job over three things; let each execution reach QUEUED; have two devices StartNextPendingJobExecution and one of them UpdateJobExecution to SUCCEEDED; CancelJob(jobId, reasonCode, comment) (succeeds, job -> CANCELED); then CancelJob(jobId, force=True) -> observe InvalidRequestException "Job <id> in status CANCELED cannot be canceled." Replay iot.cancel-job-cancels-queued-executions-and-spares-started-ones.
4. Cause 3: CreateCommand with mandatoryParameters=[{name:"level", type:"INTEGER", defaultValue:{I:50}, valueConditions:[{comparisonOperator:"IN_RANGE", operand:{numberRange:{min:"20", max:"80"}}}]}]; StartCommandExecution(commandArn, targetArn, parameters={"level":{"I":19}}) -> observe HTTP 200 with an executionId instead of ValidationException "Request does not satisfy value conditions". Replay iot.start-command-execution-parameter-outside-value-condition-rejected.
5. Cause 4: CreateCommand, DeleteCommand (202), poll GetCommand until pendingDeletion is true, then StartCommandExecution on that commandArn -> observe ValidationException with message "The command <id> has been deprecated." Replay iot.start-command-execution-on-pending-deletion-command-rejected.
6. Cause 5: create a thing with a certificate/policy granting Connect/Publish/Subscribe/Receive on $aws/commands/things/<thing>/executions/*, connect over MQTT, subscribe to $aws/commands/things/<thing>/executions/+/response/accepted/json, StartCommandExecution, then publish {"status":"REJECTED","statusReason":{...}} to .../executions/<id>/response/json -> observe the execution become REJECTED but nothing delivered on the accepted topic. Replay iot.command-execution-device-rejection-reported-and-listed.
7. Cause 6: with the same MQTT device, StartCommandExecution twice (executionTimeoutSeconds=10 and 300), answer only the second, then poll GetCommandExecution on the first -> observe it never reaching TIMED_OUT/$NO_RESPONSE_FROM_DEVICE and the late SUCCEEDED report over the timed-out execution never landing; the check is cut off at its 60 s budget. Replay iot.list-command-executions-timed-out-filter-follows-device-override.
