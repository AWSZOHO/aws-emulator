Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.cancel-without-waiting-ends-refresh-while-launch-is-held autoscaling.start-refresh-while-cancel-waits-on-held-launch-rejected autoscaling.rollback-of-a-refresh-cancelled-without-waiting-rejected autoscaling.refresh-to-a-mixed-instances-policy-relaunches-on-its-first-override autoscaling.start-instance-refresh-bake-time-above-two-days-rejected
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.cancel-without-waiting-ends-refresh-while-launch-is-held|run#19|AssertionError|assert held != original, "the held instance must be the refresh's replacement, not the original"
Issue-Key: autoscaling.start-refresh-while-cancel-waits-on-held-launch-rejected|run#19|AssertionError|assert held != original, "the held instance must be the refresh's replacement, not the original"
Issue-Key: auto-scaling|CompleteLifecycleAction|ValidationError
Issue-Key: autoscaling.refresh-to-a-mixed-instances-policy-relaunches-on-its-first-override|run#29|AssertionError|assert "LaunchTemplate" not in group, (
Issue-Key: autoscaling.start-instance-refresh-bake-time-above-two-days-rejected|_wait#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling: 3 net-new causes — an instance refresh never launches a hook-held replacement, UpdateAutoScalingGroup to a MixedInstancesPolicy keeps the top-level LaunchTemplate, and the BakeTime bound reaches no verdict

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartInstanceRefresh

## Description
Three independent root causes in the instance-refresh path of the `autoscaling` suite. Numbered; a fixer must close all three before submitting.

Cause 1 of 3 — an instance refresh does not launch a replacement instance, so a launching lifecycle hook holds the ORIGINAL member instead of the refresh's replacement.
AWS: StartInstanceRefresh replaces members by launching a NEW instance for each one it retires. When the group carries an `autoscaling:EC2_INSTANCE_LAUNCHING` hook, that replacement sits in Pending:Wait with its own lifecycle action, while the original member stays InService until the replacement is completed; CancelInstanceRefresh then ends the refresh while the replacement is still held, and CompleteLifecycleAction/RollbackInstanceRefresh act on that replacement. (recorded behavior: the recordings show the held instance is the replacement, not the original.)
Emulator: the held instance is the original group member — no replacement is ever launched by the refresh. Downstream, CompleteLifecycleAction against the expected replacement is refused with `An error occurred (ValidationError) when calling the CompleteLifecycleAction operation: No active Lifecycle Action found with instance ID <instance id>`, because no such action exists.
Why: a client cannot observe or drive the hook-gated replacement that is the entire point of a refresh with launch hooks; cancel, rollback and checkpoint flows built on the replacement's lifecycle action all fail, and a refresh reports progress over instances it never replaced.
Fix: the instance-refresh engine (its launch step and its interaction with launching lifecycle hooks) and the lifecycle-action state it must register for the replacement.
Traces: autoscaling.cancel-without-waiting-ends-refresh-while-launch-is-held, autoscaling.start-refresh-while-cancel-waits-on-held-launch-rejected, autoscaling.rollback-of-a-refresh-cancelled-without-waiting-rejected.

Cause 2 of 3 — UpdateAutoScalingGroup to a MixedInstancesPolicy leaves the group's top-level LaunchTemplate in place.
AWS: a group's launch source is either a top-level LaunchTemplate/LaunchConfiguration or a MixedInstancesPolicy, never both. Updating a group onto a MixedInstancesPolicy clears the top-level LaunchTemplate, and DescribeAutoScalingGroups then reports only MixedInstancesPolicy; the subsequent refresh relaunches on the policy's first override. (Smithy: AutoScalingGroup has mutually-exclusive LaunchTemplate / MixedInstancesPolicy members; recorded behavior for the clearing.)
Emulator: after the update the group still names a top-level launch template (DescribeAutoScalingGroups reports both LaunchTemplate and MixedInstancesPolicy), so the refresh does not relaunch on the policy's first override.
Why: a client reading the group back cannot tell which launch source is authoritative, and tooling that branches on the presence of LaunchTemplate takes the wrong branch.
Fix: the UpdateAutoScalingGroup handler's launch-source state transition (clear the previous source when a MixedInstancesPolicy is set).
Traces: autoscaling.refresh-to-a-mixed-instances-policy-relaunches-on-its-first-override.

Cause 3 of 3 — StartInstanceRefresh with Preferences.BakeTime above the maximum reaches no verdict: the check is killed at its 60 s budget.
AWS: StartInstanceRefresh with a BakeTime greater than 172800 seconds (two days) is refused with ValidationError (HTTP 400) and the model-constraint message `1 validation error detected: Value '<value>' at 'preferences.bakeTime' failed to satisfy constraint: Member must have value less than or equal to 172800` — fixed text with the request's value and the modeled maximum as its variable parts.
Emulator: the scenario never completes — the check's process outlives its 60 s budget, so the refusal is never observed. The emulator either hangs or takes unboundedly long on the surrounding refresh setup.
Why: the bound cannot be exercised at all, and whatever makes this flow not settle also stalls any client doing the same sequence.
Fix: the StartInstanceRefresh handler's BakeTime validation, plus whatever in the refresh setup path does not settle (same engine as Cause 1).
Traces: autoscaling.start-instance-refresh-bake-time-above-two-days-rejected.

## Evidence
Cause 1: 'AssertionError: the held instance must be the refresh's replacement, not the original' (both cancel-without-waiting and start-refresh-while-cancel-waits), and 'botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CompleteLifecycleAction operation: No active Lifecycle Action found with instance ID i-01da25db3a9b06abc' for the rollback check.
Cause 2: 'AssertionError: the group still names a top-level launch template: {LaunchTemplateId: lt-..., LaunchTemplateName: ..., Version: $Latest}' after UpdateAutoScalingGroup set a MixedInstancesPolicy; expected no top-level LaunchTemplate.
Cause 3: 'Error: Check timed out after 60.0s' — expected ('ValidationError', "1 validation error detected: Value '172801' at 'preferences.bakeTime' failed to satisfy constraint: Member must have value less than or equal to 172800").

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Cause 1: create a group with one InService member and an autoscaling:EC2_INSTANCE_LAUNCHING lifecycle hook; call StartInstanceRefresh; poll DescribeAutoScalingGroups and observe which instance is in Pending:Wait — AWS holds a newly launched replacement, the emulator holds the original. Then CancelInstanceRefresh and try CompleteLifecycleAction / RollbackInstanceRefresh against the replacement.
3. Cause 2: create a group with a top-level LaunchTemplate, then UpdateAutoScalingGroup with a MixedInstancesPolicy; DescribeAutoScalingGroups and check that LaunchTemplate is gone.
4. Cause 3: call StartInstanceRefresh with Preferences={'BakeTime': 172801} on a group and read the refusal; observe the flow does not settle within a minute.
