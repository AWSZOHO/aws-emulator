Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action|run#25|AssertionError|assert len(done) == 1, f"one breach gave {len(done)} scaling activities: {done!r}"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# application-autoscaling__cloudwatch__ecs: one alarm breach logs two scaling activities — an extra "Attempting to scale due to alarm triggered" record beside the real one

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
Cause 1 of 1: a single alarm-triggered step-scaling execution produces two scaling activities instead of one.
AWS: when a CloudWatch alarm whose AlarmActions name a step-scaling policy ARN enters ALARM, Application Auto Scaling records exactly ONE scaling activity for that execution. Its Description states the capacity change ('Setting desired count to <n>.'), its Cause is 'monitor alarm <alarm name> in state ALARM triggered policy <policy name>' (fixed text with the alarm and policy names taken from the alarm/policy), its StatusCode is Successful and its StatusMessage reports fulfilment ('Successfully set desired count to <n>. Change successfully fulfilled by ecs.'). The 'Attempting to scale ...' wording belongs to the activity's in-progress phase, not to a second terminal record. Recorded behavior only (the Smithy model does not constrain activity counts).
Emulator: DescribeScalingActivities returns TWO new Successful activities for the one breach: the real one ('Setting desired count to 0.', with StatusMessage) plus a second with its own ActivityId, Description 'Attempting to scale due to alarm triggered', StartTime equal to EndTime, StatusCode Successful and no StatusMessage.
Why: a client that counts scaling activities to detect how many times a policy fired (the standard way to assert a cooldown held, or to drive alerting off scaling frequency) sees double, and the extra record's terminal Successful status with no StatusMessage is a shape AWS never emits.
Fix: the Application Auto Scaling scaling-activity recorder — the alarm-triggered execution must open and close ONE activity rather than emitting a separate 'Attempting to scale' terminal record.
Traces: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action.

## Evidence
Expected exactly one new scaling activity for one alarm breach, with Description 'Setting desired count to 0.' and Cause 'monitor alarm <alarm> in state ALARM triggered policy <policy>'; actual two: [{'Description': 'Setting desired count to 0.', 'StatusCode': 'Successful', 'StatusMessage': 'Successfully set desired count to 0. Change successfully fulfilled by ecs.', ...}, {'Description': 'Attempting to scale due to alarm triggered', 'StartTime' == 'EndTime', 'StatusCode': 'Successful', no StatusMessage, ...}] — assertion "one breach gave 2 scaling activities" (check application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action).

## Steps to Reproduce
1. Register an ECS service as a scalable target on ecs:service:DesiredCount and PutScalingPolicy a StepScaling policy with ChangeInCapacity -1, MetricIntervalLowerBound 0 and Cooldown 0.
2. PutMetricAlarm whose AlarmActions is that policy's ARN, then PutMetricData a breaching datapoint.
3. Poll DescribeScalingActivities for the resource id: two new Successful activities appear for the single breach instead of one.
