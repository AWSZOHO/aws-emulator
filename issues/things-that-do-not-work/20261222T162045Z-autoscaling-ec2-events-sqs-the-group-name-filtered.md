Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
Issue-Key: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name|_drain_raw#20|Timeout|msgs = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10,
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 3fa0d67e3edbe7dbe24b526cc17025268beecd23

# autoscaling__ec2__events__sqs: the group-name-filtered ASG launch-event differential reaches no verdict — the check is killed by the 60 s budget before any EC2 Instance Launch Successful event is observable

> _Note: this issue was identified against the code base at commit `3fa0d67e3edbe7dbe24b526cc17025268beecd23`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
ONE root cause. Cause 1 of 1: a scenario that creates two Auto Scaling groups (MinSize 0 / MaxSize 1 / DesiredCapacity 1, launch template, one subnet) and waits for their 'EC2 Instance Launch Successful' events to arrive through two EventBridge rules — one filtered on the exact AutoScalingGroupName, one prefix-filtered as a control — never completes against the emulator; the harness kills it at its 60 s budget with no verdict.
AWS: recorded behavior only (the Smithy model does not describe event emission). Against AWS the same check completes inside the budget: CreateAutoScalingGroup with DesiredCapacity 1 launches an instance, Auto Scaling publishes one 'EC2 Instance Launch Successful' event per group on the default bus with source 'aws.autoscaling', detail.AutoScalingGroupName naming the group, detail.EC2InstanceId naming the instance the group also lists under Instances, and resources == {the group ARN, arn:aws:ec2:<region>:<account>:instance/<instance id>}; the exactly-named rule receives only its own group's event and the control rule receives both, the same event reaching both rules under ONE event id. Every wait inside the check is self-bounded (300 s barrier for rule liveness, 600 s drain, 300 s for the group to list its instance), so the only way it can be killed at 60 s is that the emulator never gets far enough for any of them to settle.
Emulator: 'Check timed out after 60.0s' — no assertion was ever reached, so neither the per-group filtering nor the shared event id was exercised. The preceding rule-liveness barrier (a PutEvents nonce round-tripping through each rule to its queue) and/or the group's launch are what the check is blocked on.
Why: a client that drives capacity through Auto Scaling and reacts to its launch events (fanning out to per-group rules, correlating one event id across two consumers) sees nothing happen at all, and anything built on the launch event — per-group automation, instance registration, audit — never fires. A scenario that cannot even reach its assertions also hides every fidelity defect behind it.
Fix: the Auto Scaling capacity-reconciliation path that must take a new group from DesiredCapacity to a launched, InService instance, and the EventBridge emission that must publish 'EC2 Instance Launch Successful' for it on the default bus (source, detail.AutoScalingGroupName, detail.EC2InstanceId, resources).
Related open issues that do NOT cover this check: 20261209T170734Z-autoscaling-ecs-elbv2-the-asg-launch-eventbridge-pattern--r2.md and 20261214T093626Z-autoscaling-2-net-new-causes-a-group-s.md report the same family of symptom under different service headings and do not carry this check's replay key.
Traces: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
  expected: the check runs to its assertions — the control queue receives launch events for BOTH groups, the name-filtered queue receives only group one's, the filtered and control copies of group one's event share one event id, and each event's resources name the group ARN and the instance ARN.
  actual:   Error: Check timed out after 60.0s — the check never reached any assertion, so no launch event was ever observed. Its own internal waits are 300 s (rule-liveness barrier), 600 s (queue drain) and 300 s (group listing its instance), i.e. all longer than the budget that killed it; nothing in the check succeeds early enough to produce a verdict.
Host, port, group names and instance ids are per-run fill-ins and are not part of the requirement.

## Steps to Reproduce
Boot the emulator. asg = boto3.client('autoscaling', endpoint_url=<emulator>); ec2 = boto3.client('ec2', endpoint_url=<emulator>); events = boto3.client('events', endpoint_url=<emulator>); sqs = boto3.client('sqs', endpoint_url=<emulator>).
1. Create a VPC + subnet and a launch template (t3.micro, AL2023 AMI from SSM) in that subnet.
2. Create two SQS queues and two default-bus rules targeting them: one with EventPattern {'source':['aws.autoscaling'],'detail-type':['EC2 Instance Launch Successful'],'detail':{'AutoScalingGroupName':['<group one>']}}, one prefix-filtered over both group names; grant events.amazonaws.com sqs:SendMessage on each queue scoped to the rule ARNs.
3. Confirm both rules are live by PutEvents of a nonce on each and draining it back from its queue.
4. asg.create_auto_scaling_group for both groups with MinSize=0, MaxSize=1, DesiredCapacity=1, the launch template and VPCZoneIdentifier=<subnet>.
5. Drain both queues. Expected: the control queue receives an 'EC2 Instance Launch Successful' event for EACH group and the filtered queue only group one's, each with detail.EC2InstanceId equal to the instance describe_auto_scaling_groups lists for that group, resources == [group ARN, instance ARN], and the filtered and control copies of group one's event carrying the SAME event id. Observed: the scenario produces no observable launch event and is killed at the 60 s check budget with no verdict.
