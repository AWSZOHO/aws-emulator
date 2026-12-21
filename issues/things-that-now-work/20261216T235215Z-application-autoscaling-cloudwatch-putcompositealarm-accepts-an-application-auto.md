Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch.composite-alarm-with-a-scaling-policy-action-rejected
Issue-Key: application-autoscaling__cloudwatch.composite-alarm-with-a-scaling-policy-action-rejected|_refusal#22|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__cloudwatch: PutCompositeAlarm accepts an Application Auto Scaling policy ARN as an alarm action instead of refusing it with ValidationError "[Auto Scaling] action type(s) not supported for Composite Alarms"

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCompositeAlarm

## Description
Cause 1 of 1 — a composite alarm is allowed to carry a scaling-policy action.
AWS: CloudWatch refuses an Application Auto Scaling scaling-policy ARN in a composite alarm's AlarmActions (on PutCompositeAlarm create and on update) with HTTP 400 and error code ValidationError, message "[Auto Scaling] action type(s) not supported for Composite Alarms" — the whole message is fixed text, no request values are interpolated. A metric alarm takes the very same policy ARN, and an action-free composite alarm saves (recorded behavior; the AWS alarm-actions documentation states composite alarms do not support Auto Scaling actions).
Emulator: PutCompositeAlarm answers HTTP 200 with an empty body and stores the composite alarm with the scaling-policy action attached — no refusal at all.
Why: a client gets a composite alarm AWS would never have created; the invalid action is accepted silently, so code that depends on CloudWatch rejecting unsupported action types (and on the alarm not existing afterwards) diverges, and the alarm can never actually drive the policy.
Fix: the PutCompositeAlarm handler's AlarmActions validation (reject action ARNs whose service/type is not supported for composite alarms, before the alarm is stored).
Traces: the failing check below exercises create and update with a dynamodb:table:WriteCapacityUnits policy ARN.

## Evidence
AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}. Expected ('ValidationError', '[Auto Scaling] action type(s) not supported for Composite Alarms') and no composite alarm stored.

## Steps to Reproduce
Register a dynamodb:table:WriteCapacityUnits scalable target, PutScalingPolicy to get a policy ARN, confirm PutMetricAlarm accepts that ARN as an AlarmAction, then call PutCompositeAlarm with AlarmActions=[<policy ARN>]; repeat as an update on an existing action-free composite alarm. Replay check application-autoscaling__cloudwatch.composite-alarm-with-a-scaling-policy-action-rejected.
