Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__codedeploy__lambda.deployment-alarm-override-passes-an-active-alarm-for-that-deployment-only cloudwatch__codedeploy__lambda.missing-alarm-does-not-stop-a-strict-lambda-deployment-until-created-in-alarm
Issue-Key: cloudwatch__codedeploy__lambda.deployment-alarm-override-passes-an-active-alarm-for-that-deployment-only|_refusal#26|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: cloudwatch__codedeploy__lambda.missing-alarm-does-not-stop-a-strict-lambda-deployment-until-created-in-alarm|run#20|AssertionError|assert ok["status"] == "Succeeded", (
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeDeploy alarm gating: an override with no alarm list is accepted, and an alarm CloudWatch does not hold stops the deployment (2 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
This bundle has 2 net-new root causes in CodeDeploy's CloudWatch alarm gating. Both must be closed before submitting.

Cause 1 of 2 — CreateDeployment accepts overrideAlarmConfiguration with no alarm list.
AWS: Smithy CreateDeployment takes overrideAlarmConfiguration -> AlarmConfiguration {enabled, ignorePollAlarmFailure, alarms -> AlarmList} and binds InvalidAlarmConfigException (errorKind client, httpError 400), documented as 'The format of the alarm configuration is invalid' including 'The alarm configuration is enabled, but the alarm list is empty/null'. An override that carries only {enabled: false} and names no alarms member is refused 400 with __type InvalidAlarmConfigException and the fixed sentence `Alarm list cannot be null.` (no request values appear in it), and no deployment is created — the group's deployment list is unchanged.
Emulator: HTTP 200 with a deploymentId; the deployment is created and listed.
Why: an SDK call AWS rejects succeeds, so a client's negative test passes against the emulator and fails against AWS, and the emulator's state holds a deployment AWS never accepted.
Fix: the CreateDeployment handler's validation of overrideAlarmConfiguration, raised before any state is written.
Traces: cloudwatch__codedeploy__lambda.deployment-alarm-override-passes-an-active-alarm-for-that-deployment-only.

Cause 2 of 2 — an alarm name CloudWatch does not hold stops the deployment as if the alarm were active.
AWS: recorded behavior. A deployment group whose alarmConfiguration is {enabled: true, ignorePollAlarmFailure: false, alarms: [{name: <name>}]} where CloudWatch holds NO alarm of that name still deploys: the deployment reaches Succeeded and the Lambda alias moves to the new version — a non-existent alarm is not a poll failure. Only once an alarm of that name exists and is in ALARM does the group's next deployment stop, with errorInformation.code `ALARM_ACTIVE` and the message `One or more alarms have been activated according to the Amazon CloudWatch metrics you selected, and the affected deployments have been stopped. Activated alarms: <alarmName>` (fixed text plus the alarm name(s) in angle brackets).
Emulator: the first deployment ends Stopped with errorInformation {code: 'ALARM_ACTIVE', message: 'The deployment was stopped because the state of the following alarms could not be retrieved from Amazon CloudWatch: <alarmName>'} — a missing alarm is treated as a poll failure AND reported under the ALARM_ACTIVE code with a message of the emulator's own wording.
Why: a client whose group names an alarm created later (or in another account/region) finds every deployment blocked where AWS deploys; and a client branching on the stop reason gets ALARM_ACTIVE for a condition AWS does not call an active alarm, with text that does not match AWS's sentence.
Fix: the deployment's alarm-polling step in the codedeploy service — treat an alarm CloudWatch does not hold as not-a-poll-failure, and reserve the ALARM_ACTIVE code and its sentence for alarms actually in ALARM.
Traces: cloudwatch__codedeploy__lambda.missing-alarm-does-not-stop-a-strict-lambda-deployment-until-created-in-alarm.

## Evidence
Replayed the behavioral suite against the booted emulator: service cloudwatch__codedeploy__lambda 3/5.

Cause 1: AssertionError "expected a refusal, but the call succeeded: {'deploymentId': 'd-GXTHLDB8V', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}" — expected 400 ('InvalidAlarmConfigException', 'Alarm list cannot be null.').

Cause 2: AssertionError "deployment <id> naming a missing alarm ended 'Stopped': {'code': 'ALARM_ACTIVE', 'message': 'The deployment was stopped because the state of the following alarms could not be retrieved from Amazon CloudWatch: <alarmName>'}" — expected status 'Succeeded' with the alias moved to the new version.

## Steps to Reproduce
1. Boot the emulator; point codedeploy, cloudwatch and lambda SDK clients at it.
2. Cause 1: create a Lambda application and a BLUE_GREEN/WITH_TRAFFIC_CONTROL deployment group with an alarmConfiguration, then CreateDeployment(..., overrideAlarmConfiguration={'enabled': False}) with no 'alarms' member. Expect 400 InvalidAlarmConfigException / 'Alarm list cannot be null.' and no new deployment; observe 200 with a deploymentId.
3. Cause 2: create a deployment group whose alarmConfiguration names an alarm that does NOT exist in CloudWatch, with ignorePollAlarmFailure=false, and run a deployment. Expect Succeeded and the alias on the new version; observe Stopped / ALARM_ACTIVE with the 'state ... could not be retrieved' message. Then create that alarm, SetAlarmState ALARM and deploy again: expect Stopped / ALARM_ACTIVE with 'One or more alarms have been activated ... Activated alarms: <alarmName>'.
4. Re-replay the checks in trace_ids.
