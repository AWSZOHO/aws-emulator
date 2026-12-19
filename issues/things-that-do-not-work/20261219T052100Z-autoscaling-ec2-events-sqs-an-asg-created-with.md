Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
Issue-Key: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name|_drain_raw#20|Timeout|msgs = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10,
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 7f84fe0742d6e214929549681bdb16485e397164

# autoscaling__ec2__events__sqs: an ASG created with DesiredCapacity=1 publishes no 'EC2 Instance Launch Successful' event, so the AutoScalingGroupName pattern differential reaches no verdict

> _Note: this issue was identified against the code base at commit `7f84fe0742d6e214929549681bdb16485e397164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Cause 1 of 1: an Auto Scaling group whose DesiredCapacity is reconciled by launching an instance never produces the Auto Scaling launch notification on the EventBridge default bus, so no consumer of aws.autoscaling launch events ever observes a launch.

AWS: recorded behavior only (EventBridge notification content is not in the Auto Scaling Smithy model; the Auto Scaling Smithy model only covers the control-plane shapes CreateAutoScalingGroup.DesiredCapacity / DescribeAutoScalingGroups.AutoScalingGroups[].Instances). CreateAutoScalingGroup with MinSize=0, MaxSize=1, DesiredCapacity=1 and a LaunchTemplate reconciles capacity by launching exactly one instance from that template; DescribeAutoScalingGroups then lists that instance, and Auto Scaling publishes ONE event to the default event bus per launch with:
  - source = "aws.autoscaling"
  - detail-type = "EC2 Instance Launch Successful"
  - detail.AutoScalingGroupName = the group's name (value taken from the request)
  - detail.EC2InstanceId = the id of the instance the group launched (value taken from state)
  - resources = exactly {the group's AutoScalingGroupARN, "arn:aws:ec2:<region>:<account-id>:instance/<instance-id>"} — fixed template, with region, account id and instance id taken from state
The same single event (same envelope `id`) is delivered once to every rule whose pattern matches, so a rule filtered on detail.AutoScalingGroupName = one group receives only that group's launch and never a sibling group's, while a rule filtered on {"prefix": <shared prefix>} receives both.

Emulator: nothing of this is observable. After creating two groups (each DesiredCapacity=1) behind an already-live group-name-filtered rule and a prefix-filtered control rule, neither the filtered SQS queue nor the control queue ever receives a launch event, and the check is killed at the harness's 60 s cap ("Check timed out after 60.0s") before it can evaluate a single assertion — the differential reaches NO verdict at all, neither pass nor fail.

Why: a client that drives instance lifecycle off EventBridge (fleet registration, warm-up automation, inventory, alarms keyed on EC2 Instance Launch Successful) sees nothing happen when a group scales out. Worse, the negative half of the contract (a group-name-scoped rule must NOT receive a sibling group's launch) can never be validated against this emulator, because the positive half never fires: silence is indistinguishable from correct filtering.

Fix: the Auto Scaling group capacity-reconciliation state (the path that turns DesiredCapacity into launched instances recorded on the group) and the EventBridge publication that emits the aws.autoscaling "EC2 Instance Launch Successful" envelope (its detail and resources assembly) for each reconciled launch. Related open issues describe the same silence from other entry points but do not carry this check's replay key: 20261214T093626Z-autoscaling-2-net-new-causes-a-group-s.md (capacity reconciliation never yields an InService instance), 20261209T170734Z-autoscaling-ecs-elbv2-the-asg-launch-eventbridge-pattern--r2.md (SetDesiredCapacity produces no observable launch) and 20261209T162225Z-autoscaling-ec2-sns-sqs-an-asg-s-notification.md (notification configuration never publishes).

Traces: behavioral check autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name.

## Evidence
Check: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name (verdict: mismatch).
Reported error: "Check timed out after 60.0s".

Expected (AWS): after both groups are created with DesiredCapacity=1, the control queue receives launch events whose detail.AutoScalingGroupName covers BOTH group names and the filtered queue receives exactly the one group it names, each envelope carrying source="aws.autoscaling", detail-type="EC2 Instance Launch Successful", detail.EC2InstanceId equal to the instance DescribeAutoScalingGroups lists for that group, and resources == {group ARN, arn:aws:ec2:<region>:<account-id>:instance/<instance-id>}; group one's event reaches both rules as ONE event with the same envelope id.

Actual (emulator): no launch event is delivered to either queue. The check blocks in its collect loop (which itself allows up to 600 s) and is killed by the harness at 60 s, so none of the above assertions is ever reached — the scenario yields no verdict. Note the check's own internal budgets (600 s drain, 300 s instance-listing poll) are far larger than the 60 s harness cap, i.e. the emulator produced nothing at all in the first minute, not merely something late.

## Steps to Reproduce
1. Create a VPC + subnet and a launch template (t3.micro, AL2023 AMI from SSM).
2. Create two SQS queues and two EventBridge rules on the default bus, both confirmed live with a control PutEvents:
   - filtered: {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":["<group-a>"]}}
   - control:  {"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":[{"prefix":"<shared-prefix>"}]}}
3. CreateAutoScalingGroup twice (<group-a>, <group-b>) with MinSize=0, MaxSize=1, DesiredCapacity=1, that launch template and VPCZoneIdentifier=<subnet>.
4. Receive from both queues.
Observed: no message ever arrives on either queue; DescribeAutoScalingGroups never lists a launched instance; the check is killed at its 60 s cap.
Expected: one "EC2 Instance Launch Successful" event per group on the control queue and exactly <group-a>'s event on the filtered queue, with the detail and resources fields described above.
