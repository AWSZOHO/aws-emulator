Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.list-command-executions-timed-out-filter-follows-device-override
Issue-Key: iot.list-command-executions-timed-out-filter-follows-device-override|_wait_for#38|Timeout|value = read()
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1

# iot: the Commands plane never settles an unanswered command execution at executionTimeoutSeconds, so the TIMED_OUT listing and a device's late report over it never reach a verdict

> _Note: this issue was identified against the code base at commit `e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommandExecutions

## Description
One net-new root cause in the emulator's IoT Commands execution plane, grounded in the behavioral check the suite lists under `### iot` as `iot.list-command-executions-timed-out-filter-follows-device-override`. The suite did NOT mark this check ALREADY FILED or OWNED by any open issue, so it is filed here. Naming the neighbours explicitly: the open issue 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md owns the other six `### iot` failures of this run and describes this scenario in prose, and the resolved work on reading a timed-out execution (20261209T134023Z-iot-getcommandexecution-on-a-cloud-side-timed-out-execution.md, 20261211T230858Z-iot-jobs-data-plane-startcommandexecution-wrong-behavior--r2.md) addressed how such an execution is read, not whether the cloud ever sets the timeout; none of them carries this check's current replay key, so none of them covers it.

--- Cause 1 of 1: an unanswered command execution is never expired to TIMED_OUT, and a device's late report over a timed-out execution is never applied, so the status-filtered listing never settles ---

AWS: Smithy `CommandExecutionStatus` enumerates `CREATED, IN_PROGRESS, SUCCEEDED, FAILED, REJECTED, TIMED_OUT`; `GetCommandExecution` (GET /command-executions/{executionId}, 200) returns `status`, `statusReason -> StatusReason {reasonCode (required, @pattern ^[A-Z0-9_-]+$), reasonDescription}`, `completedAt`, `executionTimeoutSeconds` (@range min 1); `ListCommandExecutions` (POST /command-executions, 200) filters by `status`, `targetArn` and `startedTimeFilter` and pages with `nextToken`. For the MQTT leg the reserved `$aws/commands/...` topics are not in the model, so: recorded behavior only. The recording shows that an execution started with `executionTimeoutSeconds=10` that the device never answers is moved by AWS IoT to `TIMED_OUT` shortly after that timeout, carrying `statusReason.reasonCode = $NO_RESPONSE_FROM_DEVICE` (the cloud-authored reason code, fixed text; the execution id and target ARN come from the request/state); while in that state it is the only execution `ListCommandExecutions(targetArn, status="TIMED_OUT")` returns for the target and its answered twin is the only one returned for `status="SUCCEEDED"`. A cloud-set timeout is NOT terminal: when the device later publishes `{"status": "SUCCEEDED"}` to `$aws/commands/things/<thingName>/executions/<executionId>/response/json`, the execution moves to `SUCCEEDED` with a `completedAt`, leaves the `TIMED_OUT` listing (which becomes empty for the target) and joins the `SUCCEEDED` listing (which then holds both executions). The whole sequence is observable well inside a minute against real AWS.

Emulator: the check reaches no verdict at all — it is cut off at its 60 s budget (`Error: Check timed out after 60.0s`) with no assertion having fired, so not one of those transitions is observed in the time AWS needs for all of them. The preceding setup (CreateThing, CreateKeysAndCertificate, CreatePolicy/AttachPolicy/AttachThingPrincipal, CreateCommand, DescribeEndpoint, the MQTT CONNECT/SUBSCRIBE, and both StartCommandExecution calls) is inside that same budget, so the stall is in the first state wait that follows: the poll of `GetCommandExecution` on the unanswered execution for a status outside `(CREATED, IN_PROGRESS)`. Hypothesis: the emulator runs no expiry sweep over command executions, so the unanswered execution stays `CREATED`/`IN_PROGRESS` forever and the `$NO_RESPONSE_FROM_DEVICE` reason is never written; a second reachable cause on the same path is that a device report arriving over an already-`TIMED_OUT` execution is treated as terminal-state-locked and dropped instead of overriding it.

Why: a client cannot observe `executionTimeoutSeconds` having any effect. An execution dispatched to a device that is offline or wedged stays indefinitely in a non-terminal status, so a fleet operator polling `GetCommandExecution` or filtering `ListCommandExecutions(status="TIMED_OUT")` never sees a failed dispatch, never retries it, and a status-filtered listing of a target's executions never settles. Firmware that answers late — the case the non-terminal timeout exists for — has its report silently discarded, so the cloud and device disagree about the outcome permanently.

Fix: the Commands state's command-execution timeout sweep (expire a non-terminal execution once `executionTimeoutSeconds` has elapsed since it started, setting `status = TIMED_OUT`, `statusReason.reasonCode = $NO_RESPONSE_FROM_DEVICE` and `lastUpdatedAt`), the reserved-topic `$aws/commands/.../response/json` report handler (treat `TIMED_OUT` as non-terminal and let a device report supersede it, stamping `completedAt`), and the `ListCommandExecutions` status index/filter that must follow both transitions across pages.

Traces: iot.list-command-executions-timed-out-filter-follows-device-override.

## Evidence
Suite: 49/56 passed (87.5%); iot 32/39 (82%), 7 failed; iot-jobs-data 17/17 ✓. Six of the seven iot failures are marked "OWNED by 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md" and are skipped; this one carries no ownership marking.

Failing check: [mismatch] iot.list-command-executions-timed-out-filter-follows-device-override
  reported detail: `Error: Check timed out after 60.0s`

  expected (AWS): StartCommandExecution(commandArn, targetArn, executionTimeoutSeconds=10) on a thing whose MQTT device never answers ->
    - GetCommandExecution(executionId, targetArn) leaves (CREATED, IN_PROGRESS) shortly after 10 s and reads status == "TIMED_OUT" with statusReason.reasonCode == "$NO_RESPONSE_FROM_DEVICE";
    - ListCommandExecutions(targetArn, status="TIMED_OUT", startedTimeFilter={after: ...}) over all pages returns exactly {the unanswered executionId};
    - ListCommandExecutions(..., status="SUCCEEDED") returns exactly {the answered twin's executionId};
    - after the device publishes {"status": "SUCCEEDED"} to $aws/commands/things/<thing>/executions/<id>/response/json, GetCommandExecution reads status == "SUCCEEDED" and carries completedAt;
    - ListCommandExecutions(..., status="SUCCEEDED") then returns both execution ids and ListCommandExecutions(..., status="TIMED_OUT") returns the empty set.
  actual (emulator): the check is cut off at its 60 s budget with no assertion having fired — the first wait (GetCommandExecution leaving CREATED/IN_PROGRESS, budget 90 s) never completes, so none of the TIMED_OUT state, the $NO_RESPONSE_FROM_DEVICE reason code, the status-filtered listings or the late-report override is ever observed.

Model facts cited: CommandExecutionStatus = [CREATED, IN_PROGRESS, SUCCEEDED, FAILED, REJECTED, TIMED_OUT]; GetCommandExecutionResponse members status/statusReason/completedAt/executionTimeoutSeconds; StatusReason.reasonCode required, @length 0..64, @pattern ^[A-Z0-9_-]+$; ListCommandExecutions input status/targetArn/startedTimeFilter, paginated on nextToken/commandExecutions. The reserved $aws/commands/* MQTT topics are not modeled — recorded behavior only.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite); the failure appears under the `### iot` heading as [mismatch] iot.list-command-executions-timed-out-filter-follows-device-override, with detail `Check timed out after 60.0s`.
2. CreateThing; CreateKeysAndCertificate(setAsActive=true); CreatePolicy granting iot:Connect on client/<thing> and iot:Publish/iot:Receive/iot:Subscribe on $aws/commands/things/<thing>/executions/*; AttachPolicy to the certificate ARN and AttachThingPrincipal.
3. CreateCommand(commandId, namespace="AWS-IoT", payload={content, contentType: application/json}).
4. DescribeEndpoint(endpointType="iot:Data-ATS"), connect an MQTT client over TLS with the device certificate on port 8883 and subscribe to $aws/commands/things/<thing>/executions/+/response/accepted/json.
5. StartCommandExecution(commandArn, targetArn=<thingArn>, executionTimeoutSeconds=10) -> the "silent" execution; StartCommandExecution(..., executionTimeoutSeconds=300) -> the "answered" one. Publish {"status": "SUCCEEDED"} to $aws/commands/things/<thing>/executions/<answered>/response/json only.
6. Poll GetCommandExecution(executionId=<silent>, targetArn=<thingArn>) -> observe it never leaving CREATED/IN_PROGRESS: no TIMED_OUT, no statusReason.reasonCode "$NO_RESPONSE_FROM_DEVICE", long past the 10 s executionTimeoutSeconds.
7. ListCommandExecutions(targetArn, status="TIMED_OUT", startedTimeFilter={after: "2020-01-01T00:00"}) -> observe it never lists the silent execution.
8. Publish {"status": "SUCCEEDED"} to $aws/commands/things/<thing>/executions/<silent>/response/json and re-read GetCommandExecution -> observe the late report does not produce SUCCEEDED + completedAt, and the TIMED_OUT/SUCCEEDED listings never settle to {} / {silent, answered}.
9. Replay iot.list-command-executions-timed-out-filter-follows-device-override to confirm.
