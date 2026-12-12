Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting|_holds_for#18|Timeout|raise AssertionError(f"{description} stopped holding; observed {val!r}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 2e2f07189e36116d0a84992055b1953b838ec150

# autoscaling: two EC2_INSTANCE_LAUNCHING hooks still never hold a launching instance at Pending:Wait, so CompleteLifecycleAction's consumed-action refusal and its hold/admit semantics reach no verdict

> _Note: this issue was identified against the code base at commit `2e2f07189e36116d0a84992055b1953b838ec150`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteLifecycleAction

## Description
One net-new root cause under the `autoscaling` heading of this replay. The replay marked this check neither "ALREADY FILED" nor "OWNED by" any open issue, so it is filed here. Nearest open neighbours, named for the fixer: 20261211T224810Z-autoscaling-launching-lifecycle-hooks-never-hold-an-instance.md describes the same symptom for the same check but does not carry this replay key (the replay did not attribute ownership to it), and 20261209T103655Z-autoscaling-lifecycle-hook-setup-path-refuses-group-and-hook.md covers only name-charset validation on the hook SETUP path, not hook execution. Note for the fixer: several resolved issues claimed this same ground (20261206T004053Z-autoscaling-a-launch-under-two-ec2-instance-launching.md, 20261204T215718Z-autoscaling-the-two-launching-hook-completelifecycleaction-reuse-round.md, 20261204T113224Z-autoscaling-2-net-new-causes-the-lifecycle-hook.md); this is not a refusal regression but the same never-converging hold, so the hook-evaluation path of the launch reconciler should be re-verified end to end rather than patched at the CompleteLifecycleAction edge.

Cause 1 of 1: with TWO autoscaling:EC2_INSTANCE_LAUNCHING lifecycle hooks installed on a group (HeartbeatTimeout 3600, DefaultResult CONTINUE), raising DesiredCapacity from 0 to 1 never produces an instance whose DescribeAutoScalingGroups Instances[].LifecycleState is "Pending:Wait". Everything that depends on a held instance is therefore never graded: the 200 response of the first CompleteLifecycleAction that consumes exactly ONE hook's action while the instance stays held, the ValidationError refusal of that same call repeated on the already-consumed action, the absence-of-effect hold proving the refused call released nothing, and the positive control in which the remaining hook's own CompleteLifecycleAction admits the SAME instance id to InService. Failing check id: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting.

AWS: Smithy (com.amazonaws.autoscaling#AutoScaling_2011_01_01, awsQuery) models PutLifecycleHook{LifecycleHookName @required, AutoScalingGroupName @required, LifecycleTransition, HeartbeatTimeout, DefaultResult} with errors LimitExceededFault and ResourceContentionFault, and CompleteLifecycleAction{LifecycleHookName @required, AutoScalingGroupName @required, LifecycleActionResult @required, LifecycleActionToken @length 36..36, InstanceId} with only ResourceContentionFault modeled; the hold semantics and the consumed-action refusal are therefore recorded behavior only (plus the EC2 Auto Scaling User Guide section on lifecycle hooks). Recorded AWS behavior: while any EC2_INSTANCE_LAUNCHING hook action is outstanding the launching instance is reported at LifecycleState "Pending:Wait" for up to HeartbeatTimeout; CompleteLifecycleAction with LifecycleActionResult=CONTINUE addressed by InstanceId consumes exactly one hook's action and answers HTTP 200 while the instance remains Pending:Wait if another hook is still outstanding; repeating that same call for the hook whose action was already consumed is refused with HTTP 400, Error.Code "ValidationError" and Error.Message "No active Lifecycle Action found with instance ID <instance-id> and HookName <hook-name>" — the fixed text is "No active Lifecycle Action found with instance ID " and " and HookName ", and the instance id and hook name are taken verbatim from the request, never from one recording; that refused call has no effect, and completing the LAST outstanding hook's action moves that same instance id to LifecycleState "InService" with EC2 State.Name "running" and no replacement instance.

Emulator: the check is killed at the replay's 60 s cap with no assertion verdict (reported detail: "Error: Check timed out after 60.0s"). Its pre-hold steps pass — PutLifecycleHook accepts both hooks and DescribeLifecycleHooks lists both — and the first awaited condition after SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false), "exactly one instance at Pending:Wait" (the check allows itself 600 s for it), is never observed, so no later step runs. Hypothesis: the group's launch/capacity reconciliation either creates no launching instance or creates one without evaluating the installed EC2_INSTANCE_LAUNCHING hooks, so no lifecycle action ever exists to consume, to refuse on reuse, or to complete.

Why: lifecycle hooks are the supported way to run bootstrap/registration work before an instance serves traffic. Against the emulator a client that installs a launching hook never sees the Pending:Wait state it is supposed to act on; its CompleteLifecycleAction calls are indistinguishable from no-ops, a double completion is not refused, and a workflow of the form "one hook satisfied, instance still held, last hook admits it" blocks until the client's own timeout instead of progressing.

Fix: the Auto Scaling group launch/reconciliation state that must evaluate installed EC2_INSTANCE_LAUNCHING hooks and park a launching instance at LifecycleState "Pending:Wait" (as projected by DescribeAutoScalingGroups.Instances[].LifecycleState), together with the CompleteLifecycleAction handler and its validation: consume exactly one outstanding hook action per call, keep the instance held while any other hook action is outstanding, advance the SAME instance to InService when the last one completes, and refuse a call naming a hook whose action is already consumed with the ValidationError wording above. Not the check.

Traces: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 482/507 checks passed (95.1%), 24 mismatched + 1 errored, bootstrap_signal false. The emulator is up and answering (the `autoscaling` heading scored 287/296), so this is a fidelity gap and not a bootstrap failure. Every other failure under this and the composite autoscaling headings is marked "OWNED by" an open issue and was skipped; this is the only surviving failure in the whole report.

[mismatch] autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Reported detail: "Error: Check timed out after 60.0s" — no assertion verdict reached.

Expected (AWS):
1. PutLifecycleHook twice (hook A, hook B; LifecycleTransition autoscaling:EC2_INSTANCE_LAUNCHING, HeartbeatTimeout 3600, DefaultResult CONTINUE) -> 200, both listed by DescribeLifecycleHooks (the emulator already does this).
2. SetDesiredCapacity DesiredCapacity=1 HonorCooldown=false -> DescribeAutoScalingGroups reports exactly one Instances[] entry at LifecycleState "Pending:Wait".
3. CompleteLifecycleAction(hook A, CONTINUE, InstanceId=<id>) -> 200; that instance is STILL "Pending:Wait" because hook B's action is outstanding.
4. the SAME call repeated -> HTTP 400, Error.Code "ValidationError", Error.Message "No active Lifecycle Action found with instance ID <id> and HookName <hookA>" (fixed text plus the request's instance id and hook name).
5. the instance's LifecycleState stays exactly {"Pending:Wait"} for the next 120 s — the refused call released nothing.
6. CompleteLifecycleAction(hook B, CONTINUE, same InstanceId) -> the SAME instance id reaches "InService" and ec2 DescribeInstances reports State.Name "running"; no replacement instance.

Actual (emulator): step 2 never becomes true — no instance is ever observed at "Pending:Wait" for the group within the check's 600 s budget — and the run is cut off at the 60 s replay cap. Steps 3-6, including the ValidationError refusal of the consumed action, the 120 s absence hold and the admit-to-InService control, are never exercised, so the emulator's status/code/message on those paths is unobservable.

## Steps to Reproduce
1. Build and boot the emulator.
2. ssm get-parameter --name /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 to resolve an AMI id; ec2 create-launch-template with that ImageId and InstanceType t3.micro.
3. autoscaling create-auto-scaling-group --min-size 0 --max-size 1 --desired-capacity 0 --launch-template LaunchTemplateName=<template>,Version='$Latest' --vpc-zone-identifier <two subnets of the shared VPC> --health-check-grace-period 0.
4. autoscaling put-lifecycle-hook --lifecycle-hook-name <hookA> --auto-scaling-group-name <group> --lifecycle-transition autoscaling:EC2_INSTANCE_LAUNCHING --heartbeat-timeout 3600 --default-result CONTINUE; repeat for <hookB>; confirm both with autoscaling describe-lifecycle-hooks.
5. autoscaling set-desired-capacity --auto-scaling-group-name <group> --desired-capacity 1 --no-honor-cooldown.
6. Poll autoscaling describe-auto-scaling-groups for exactly one Instances[] entry with LifecycleState "Pending:Wait". AWS reaches it; the emulator never does — this is where the check dies at the 60 s cap.
7. autoscaling complete-lifecycle-action --lifecycle-hook-name <hookA> --auto-scaling-group-name <group> --lifecycle-action-result CONTINUE --instance-id <id>: expect 200 and the instance still "Pending:Wait".
8. Repeat the exact call from step 7: expect HTTP 400 ValidationError "No active Lifecycle Action found with instance ID <id> and HookName <hookA>", with nothing released — the instance stays "Pending:Wait" for at least the next 120 s.
9. autoscaling complete-lifecycle-action for <hookB> with the same instance id: the same instance id must reach "InService" and ec2 describe-instances must show State.Name "running".
