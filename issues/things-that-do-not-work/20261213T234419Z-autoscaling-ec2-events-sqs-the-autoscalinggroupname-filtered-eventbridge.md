Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name
Issue-Key: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name|_drain_raw#20|Timeout|msgs = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10,
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 7e70298902675e2a2503670c8c3e549f713027c5

# autoscaling__ec2__events__sqs: the AutoScalingGroupName-filtered EventBridge delivery differential reaches no verdict — the scenario is killed at the budget before any aws.autoscaling launch event lands in either SQS target

> _Note: this issue was identified against the code base at commit `7e70298902675e2a2503670c8c3e549f713027c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRule

## Description
Cause 1 of 1: a rule filtered on detail.AutoScalingGroupName with an SQS target never delivers an Auto Scaling launch event, so the scenario never terminates.

AWS: recorded behavior only (EventBridge pattern matching and Auto Scaling's emitted events are not expressible in the Smithy surface). Creating two Auto Scaling groups with DesiredCapacity 1 makes Auto Scaling emit, for each group, an event with source `aws.autoscaling` and detail-type `EC2 Instance Launch Successful` whose detail carries `AutoScalingGroupName` and `EC2InstanceId` and whose `resources` are the group ARN plus the instance ARN. A rule whose pattern is `{"$or": [{"source":["aws.autoscaling"],"detail-type":["EC2 Instance Launch Successful"],"detail":{"AutoScalingGroupName":["<group-a>"]}}, ...]}` with an SQS target receives group A's launch event and never group B's; the sibling control rule, whose pattern uses `{"prefix": "<base>-"}` on the same field, receives both. The same event reaches both rules under one `id`.

Emulator: the check is killed with `Check timed out after 60.0s` — it reaches no assertion at all. The flow blocks before any verdict: it creates the two rules, attaches the SQS targets, passes the SQS resource policy, and then waits on bounded polls (a PutEvents barrier of a `sim2real.control` nonce through each rule, then `_collect` on each queue for the `EC2 Instance Launch Successful` envelopes). Nothing arrives in the budget, so neither the positive delivery, the negative (group B must not match the name-filtered rule), the single-`id`-two-rules property, nor the envelope fields are ever exercised. Four sibling checks in this service group pass, so the gap is specific to this rule/delivery combination rather than to EventBridge as a whole. Hypothesis: either the `$or` / `prefix` pattern form is not matched, or Auto Scaling group creation emits no `EC2 Instance Launch Successful` event onto the bus.

Why: a client that builds per-group routing — the standard way to fan Auto Scaling lifecycle events to the one queue that owns a group — observes nothing, and worse, observes nothing in a way that is indistinguishable from "the event has not been emitted yet". A consumer waiting on its queue hangs instead of being told the subscription is wrong, and the complementary guarantee (a sibling group's event must *never* match) is unverifiable, so an over-permissive rule would also go unnoticed.

Fix: the EventBridge rule-matching path for `$or`/`prefix` patterns against `detail` members together with the SQS target delivery, and the Auto Scaling group-launch event emission that feeds the bus — whichever of the two does not produce an observable envelope must do so, and in bounded time. Related open issues 20261209T170734Z-autoscaling-ecs-elbv2-the-asg-launch-eventbridge-pattern--r2.md and 20261130T023848Z-autoscaling-ecs-elbv2-the-eventbridge-sqs-target-permission.md describe neighbouring gaps but neither carries this check's replay key.

Traces: autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name.

## Evidence
Expected: after CreateAutoScalingGroup for `<base>-a` and `<base>-b` (DesiredCapacity 1, launch template, one subnet), the prefix-filtered control queue receives exactly two `aws.autoscaling` / `EC2 Instance Launch Successful` envelopes — one per group — and the `AutoScalingGroupName=<base>-a`-filtered queue receives exactly one, for `<base>-a` only, carrying the same event `id` as the control queue's copy, `version` "0", the caller's account and region, a UUID `id`, an ISO-8601 `time` inside the run window, and `resources` == {group ARN, instance ARN}.

Actual: `Error: Check timed out after 60.0s` — the scenario is killed while polling the queues; no envelope of either rule is ever received, so no assertion in the check body is reached.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Replay `autoscaling__ec2__events__sqs.xsvc-autoscaling-1-filtered-by-group-name`.
3. Or by hand: create a VPC/subnet and a launch template on the AL2023 AMI; create two SQS queues and, for each, PutRule + PutTargets with the `$or` patterns above (exact-value filter on detail.AutoScalingGroupName for one queue, `{"prefix": "<base>-"}` for the other) and an SQS resource policy allowing events.amazonaws.com for those rule ARNs.
4. PutEvents a `sim2real.control` nonce and ReceiveMessage on each queue — confirm whether the barrier event arrives through each rule.
5. CreateAutoScalingGroup for `<base>-a` and `<base>-b` with DesiredCapacity 1 and poll both queues for `aws.autoscaling` / `EC2 Instance Launch Successful` envelopes.
