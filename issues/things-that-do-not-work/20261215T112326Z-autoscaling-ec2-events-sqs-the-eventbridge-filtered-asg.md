Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
Issue-Key: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name|_drain_raw#20|Timeout|msgs = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10,
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5

# autoscaling__ec2__events__sqs: the EventBridge-filtered ASG launch-event scenario never reaches any assertion — no 'EC2 Instance Launch Successful' delivery settles

> _Note: this issue was identified against the code base at commit `ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Cause 1 of 1: an Auto Scaling group that launches its desired capacity produces no observable aws.autoscaling 'EC2 Instance Launch Successful' delivery, so a rule filtered on detail.AutoScalingGroupName and an unfiltered control rule both stay empty and the check never gets to compare them.

AWS: recorded behavior only (the event payload is not in a Smithy model). AWS Auto Scaling emits, for each successful scale-out, an EventBridge event with source "aws.autoscaling", detail-type "EC2 Instance Launch Successful" and a detail object carrying AutoScalingGroupName, so a rule whose pattern matches {"source": ["aws.autoscaling"], "detail-type": ["EC2 Instance Launch Successful"], "detail": {"AutoScalingGroupName": [<group>]}} receives the launch of the group it names and nothing from a sibling group, while a prefix-matched control rule receives both. The recording shows both queues receiving those deliveries.

Emulator: the check is killed by the suite's deadline — "Check timed out after 60.0s" — before it reaches its first assertion. The scenario creates two groups (MinSize=0, MaxSize=1, DesiredCapacity=1) from launch templates and then blocks in _collect() waiting first for the CONTROL queue to receive launch events naming both groups and then for the filtered queue to receive the launch of the group it names; neither arrives. Hypothesis: the autoscaling scale-out path emits no aws.autoscaling lifecycle event at all (the sibling checks in this service that only exercise the rule-liveness barrier with a sim2real.control event pass, so the EventBridge->SQS path itself is live).

Why: a client that reacts to scale-out (registering a new instance, warming a cache, paging an operator, or asserting a filtered rule only sees its own group) sees nothing happen. The absence is indistinguishable from an ASG that never scaled, and any EventBridge pattern filtered on detail.AutoScalingGroupName can never be exercised.

Fix: the autoscaling scale-out path (the state transition that fulfils DesiredCapacity after CreateAutoScalingGroup/SetDesiredCapacity) must publish the 'EC2 Instance Launch Successful' event with source aws.autoscaling and a detail carrying AutoScalingGroupName (and the matching failure/terminate events) onto the event bus, so EventBridge rule matching and SQS delivery can carry it.

Traces: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name (mismatch; "Check timed out after 60.0s"). The open issue 20261209T162225Z-autoscaling-ec2-sns-sqs-an-asg-s-notification.md covers ASG *SNS* notifications under a different service heading and does not carry this check.

## Evidence
Expected: within the scenario, the control queue receives aws.autoscaling / 'EC2 Instance Launch Successful' events whose detail.AutoScalingGroupName names both groups, and the filtered queue receives only the named group's launch.
Actual: no delivery ever arrives; the check blocks in _collect(...) on "the control queue receiving launch events for both <group-a> and <group-b>" and the suite reports "Error: Check timed out after 60.0s". The rule-liveness barrier (a sim2real.control event with a per-run nonce) completes first, so the rules and queue policies are in place.

## Steps to Reproduce
1. Create a VPC/subnet and two launch templates from the AL2023 SSM AMI parameter.
2. Create two SQS queues and two EventBridge rules: one filtered on {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":["<group-a>"]}}, one with a prefix match on the shared name prefix; allow both rules on their queues.
3. Confirm both rules are live by putting a custom sim2real.control event with a nonce and receiving it.
4. CreateAutoScalingGroup for <group-a> and <group-b> with MinSize=0, MaxSize=1, DesiredCapacity=1 and VPCZoneIdentifier set to the subnet.
5. Poll both queues: no 'EC2 Instance Launch Successful' message is ever delivered for either group.
