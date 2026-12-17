Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__cloudwatch.described-group-instances-match-the-in-service-count-cloudwatch-reports autoscaling__cloudwatch.instance-refresh-naming-a-missing-cloudwatch-alarm-rejected-until-it-exists
Issue-Key: autoscaling__cloudwatch.described-group-instances-match-the-in-service-count-cloudwatch-reports|_wait_for#26|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: autoscaling__cloudwatch.instance-refresh-naming-a-missing-cloudwatch-alarm-rejected-until-it-exists|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling__cloudwatch: 2 net-new causes — GroupTotalInstances never falls after a scale-in, and StartInstanceRefresh accepts an AlarmSpecification naming an alarm that does not exist

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Two independent root causes where Auto Scaling publishes to and reads from CloudWatch, grounded in failing checks of the `autoscaling__cloudwatch` suite. Numbered; a fixer must close both before submitting.

Cause 1 of 2 — the group's CloudWatch metrics do not follow a scale-in: GroupTotalInstances stays at the pre-scale-in value.
AWS: with group metrics enabled, Auto Scaling publishes GroupInServiceInstances and GroupTotalInstances (and the rest of the Group* family) to the AWS/AutoScaling namespace, and after the group scales to zero the LATEST datapoint of each reports 0, agreeing with what DescribeAutoScalingGroups reports for the group's Instances list.
Emulator: after the scale-in the latest group metrics read GroupInServiceInstances 0.0 but GroupTotalInstances 1.0 — the total never drops, so the two disagree with each other and with the described group forever.
Why: a client that alarms or dashboards on GroupTotalInstances sees phantom capacity indefinitely; anything reconciling the metric against DescribeAutoScalingGroups never converges.
Fix: the group-metrics publisher (the state it samples for GroupTotalInstances and when it emits after a termination completes).
Traces: autoscaling__cloudwatch.described-group-instances-match-the-in-service-count-cloudwatch-reports.

Cause 2 of 2 — StartInstanceRefresh accepts Preferences.AlarmSpecification naming a CloudWatch alarm that does not exist.
AWS: StartInstanceRefresh whose AlarmSpecification names an alarm that does not exist is refused with ValidationError (HTTP 400) and a message of the fixed form `One or more of the following CloudWatch alarms do not exist or are not valid: [<alarm names>]` — fixed lead, with the offending alarm names from the request rendered as the bracketed list at the end. No refresh is started. Once the alarm is created with PutMetricAlarm, the identical call is accepted.
Emulator: answers HTTP 200 and starts a refresh (returning an InstanceRefreshId) against the non-existent alarm.
Why: a refresh is started with no working rollback trigger — the client believes the alarm guards the refresh when nothing is watching it, which is exactly the failure mode AlarmSpecification exists to prevent.
Fix: the StartInstanceRefresh handler's validation of Preferences.AlarmSpecification (resolve each alarm name against CloudWatch state before admitting the refresh).
Traces: autoscaling__cloudwatch.instance-refresh-naming-a-missing-cloudwatch-alarm-rejected-until-it-exists.

## Evidence
Cause 1: 'AssertionError: timed out waiting for CloudWatch's latest group metrics to report 0 instances after the scale-in; last read {GroupInServiceInstances: 0.0, GroupTotalInstances: 1.0}'.
Cause 2: StartInstanceRefresh returned {'InstanceRefreshId': '00000002-0000-4000-8000-000000000002', ... 'HTTPStatusCode': 200}; expected a ValidationError whose message starts 'One or more of the following CloudWatch alarms do not exist or are not valid:' and ends with '[<alarm name>]'.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the autoscaling and cloudwatch clients.
2. Cause 1: create a group with MetricsCollection enabled and one InService instance, scale it to zero, then poll GetMetricData/GetMetricStatistics for AWS/AutoScaling GroupInServiceInstances and GroupTotalInstances for that group and compare the latest datapoints with DescribeAutoScalingGroups.
3. Cause 2: with no alarm of that name present (verify via DescribeAlarms), call StartInstanceRefresh with Preferences.AlarmSpecification.Alarms=['<name>'] and read the response; then PutMetricAlarm for that name and repeat — AWS refuses the first and accepts the second.
