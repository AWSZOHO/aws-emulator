Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.set-desired-capacity-above-max-size-rejected-and-no-instance-is-launched autoscaling.suspended-launch-process-blocks-launch
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.set-desired-capacity-above-max-size-rejected-and-no-instance-is-launched|_holds_for#13|Timeout|val = fn()
Issue-Key: autoscaling.suspended-launch-process-blocks-launch|_assert_stays_false#19|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: bd5a10377da528017663a3a8a4de2f4c8dbc39eb

# autoscaling: 2 net-new causes — a group's capacity reconciliation never produces an InService instance, so neither the SetDesiredCapacity above-MaxSize no-launch guarantee nor the Launch-suspend/resume cycle is observable

> _Note: this issue was identified against the code base at commit `bd5a10377da528017663a3a8a4de2f4c8dbc39eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetDesiredCapacity

## Description
Two net-new root causes in the autoscaling crate, grounded in the only two failing checks of this replay that are NOT marked "ALREADY FILED" and NOT marked "OWNED by" an open issue (every other autoscaling-family failure in this run is marked OWNED by an open issue and is skipped here).

=== Cause 1 of 2: a group created with DesiredCapacity inside its bounds never converges to an InService instance, so the SetDesiredCapacity above-MaxSize refusal and its inertness, and the legal scale-out that follows it, are never observable. Failing check: autoscaling.set-desired-capacity-above-max-size-rejected-and-no-instance-is-launched ===

AWS: Smithy (com.amazonaws.autoscaling#AutoScaling_2011_01_01) models SetDesiredCapacity with input SetDesiredCapacityType{AutoScalingGroupName XmlStringMaxLen255 @length 1..255 @required, DesiredCapacity AutoScalingGroupDesiredCapacity (integer) @required, HonorCooldown boolean}, output Unit, modeled errors ScalingActivityInProgressFault (errorKind client, httpError 400, awsQueryError ScalingActivityInProgress) and ResourceContentionFault (errorKind server, httpError 500, awsQueryError ResourceContention). A group created MinSize=0/MaxSize=2/DesiredCapacity=1 fills that capacity: DescribeAutoScalingGroups reports exactly one Instances[] member whose LifecycleState is "InService", and ec2.DescribeInstances reports that id with State.Name "running". A requested capacity above the group's stored MaxSize is refused — recorded behavior only, because ValidationError is the service's common query-protocol client refusal and is not modeled on this operation: HTTP 400, Error Code "ValidationError", Message "New SetDesiredCapacity value <DesiredCapacity> is above max value <MaxSize> for the AutoScalingGroup." Fixed text: "New SetDesiredCapacity value " / " is above max value " / " for the AutoScalingGroup."; the only variable parts are the DesiredCapacity the request carried and the group's stored MaxSize — never numbers copied from one recording. That refusal is INERT: DescribeAutoScalingGroups keeps reporting the previous DesiredCapacity and exactly the same set of instance ids at every later instant (no launch, no termination). The same call one unit lower (DesiredCapacity == MaxSize) really scales out — a NEW id appears and reaches LifecycleState "InService" while the pre-existing id is retained (an addition, not a replacement).

Emulator: the scenario produces no verdict at all. The replay reports only "Check timed out after 60.0s" — the check's FIRST wait, the poll for the setup group to report one Instances[] member in "InService", never completes, so no 400/ValidationError body, no post-refusal state read and no second InService instance appear anywhere in the output. None of the check's own assertions fired.

Why: a client relying on AWS's behavior cannot establish the property the capacity bound exists for — that a mis-sized capacity change changed nothing — and cannot get capacity at all. Any client or waiter that polls DescribeAutoScalingGroups for its group to reach InService capacity after CreateAutoScalingGroup hangs indefinitely, and a caller retrying after a 400 cannot distinguish a correctly-refusing group from a group that has stopped reconciling capacity.

Fix: the autoscaling crate's group capacity-reconciliation component plus the SetDesiredCapacity handler's bound check — an accepted (or create-time) capacity must materialise its launch and the instance's Pending→InService move so a following DescribeAutoScalingGroups reports it with the id resolvable as "running" in the EC2 store, and the refused path must leave DesiredCapacity and Instances untouched and start no activity.

Note for the fixer: the FIXED issues 20261205T114634Z-autoscaling-the-setdesiredcapacity-above-maxsize-no-launch-guarantee.md, 20261204T113224Z-autoscaling-2-net-new-causes-the-lifecycle-hook.md and 20261126T012541Z-autoscaling-the-setdesiredcapacity-capacity-bound-rejection-scenarios-never.md all claimed this scenario and it fails again with the identical timeout shape; those fixes did not make the cycle observable. This is not a reopened refusal — the call is never reached, so nothing is refused here.

Traces: autoscaling.set-desired-capacity-above-max-size-rejected-and-no-instance-is-launched.

=== Cause 2 of 2: the Launch-suspension cycle does not converge — after ResumeProcesses lifts "Launch", the group never fills the DesiredCapacity it recorded while suspended. Failing check: autoscaling.suspended-launch-process-blocks-launch ===

AWS: Smithy models SuspendProcesses and ResumeProcesses with input ScalingProcessQuery{AutoScalingGroupName XmlStringMaxLen255 @length 1..255 @required, ScalingProcesses ProcessNames}, output Unit (success is HTTP 200 carrying only the response wrapper and ResponseMetadata), modeled errors ResourceInUseFault (client, 400, awsQueryError ResourceInUse) and ResourceContentionFault (server, 500, ResourceContention). Documented behavior (https://docs.aws.amazon.com/autoscaling/ec2/userguide/as-suspend-resume-processes.html): while "Launch" is suspended the group still ACCEPTS and RECORDS capacity intent — SetDesiredCapacity returns 200 and DescribeAutoScalingGroups reports the requested DesiredCapacity — but creates NO instance, so Instances stays empty for as long as the suspension lasts and SuspendedProcesses carries a member with ProcessName "Launch". After ResumeProcesses(ScalingProcesses=["Launch"]), "Launch" is no longer present in SuspendedProcesses and reconciliation then launches until the recorded DesiredCapacity is met, each instance reaching LifecycleState "InService". The fixed text in these projections is the member/enum names themselves ("Launch", "InService", "DesiredCapacity"); the variable parts are the group name from the request and the generated instance ids and capacity numbers from state.

Emulator: the replay ends this scenario with "Check timed out after 60.0s" and none of the check's own assertions fired — the emulator did not carry the group through suspend → record desired capacity → resume → one InService instance inside the budget. The same "Check timed out after 60.0s" shape is what every other non-converging autoscaling reconciliation scenario in this run reports.

Why: a client that uses process suspension as its safety switch — suspend Launch, stage a capacity change, resume — never gets its capacity back. DesiredCapacity reads as satisfied intent while no instance ever appears, so automation that parks and re-arms a group (maintenance windows, blue/green staging, cost parking) deadlocks on its wait for InService capacity.

Fix: the SuspendProcesses/ResumeProcesses handlers' suspension bookkeeping and, principally, the group reconciliation component that fills DesiredCapacity — it must skip launches while "Launch" is in the group's suspended set and must resume filling the recorded DesiredCapacity promptly once "Launch" is resumed — together with the DescribeAutoScalingGroups projection of SuspendedProcesses/Instances/DesiredCapacity the client polls.

Note for the fixer: the FIXED issues 20261123T205628Z-autoscaling-a-launch-suspended-group-never-completes-the.md and 20261123T084535Z-autoscaling-auto-scaling-a-group-whose-launch-process-is.md claimed exactly this scenario; it fails again with the identical timeout, so those fixes did not make the cycle converge. Open issue 20261210T013828Z-autoscaling-5-net-new-causes-putwarmpool-suspendprocesses-setdesiredcapacity.md covers SuspendProcesses/SetDesiredCapacity STATE-GUARD refusals (pending-deletion group, cooldown) and does not carry this check's replay key, so it does not cover this non-convergence.

Traces: autoscaling.suspended-launch-process-blocks-launch.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 485/507 checks passed (95.7%), 21 mismatched + 1 errored, 0 unloadable, bootstrap_signal false — the emulator is up and answering (autoscaling 286/296, autoscaling__ec2 35/35, autoscaling__ec2__elbv2 61/61). Of the 21 failing checks, 19 are marked "OWNED by" an open issue and are skipped; the two below are the remainder.

Cause 1 — [mismatch] autoscaling.set-desired-capacity-above-max-size-rejected-and-no-instance-is-launched
Replay error: "Check timed out after 60.0s" — no assertion verdict and no response body produced.
Expected (AWS):
  - CreateAutoScalingGroup(MinSize=0, MaxSize=2, DesiredCapacity=1) converges to exactly one Instances[] member with LifecycleState == "InService"; DescribeAutoScalingGroups reports MaxSize == 2.
  - SetDesiredCapacity(DesiredCapacity=5, HonorCooldown=false) -> HTTP 400, Error Code "ValidationError", Message "New SetDesiredCapacity value 5 is above max value 2 for the AutoScalingGroup." (fixed text "New SetDesiredCapacity value " / " is above max value " / " for the AutoScalingGroup."; variable parts = the request's DesiredCapacity, 5 in this run, and the group's stored MaxSize, 2 in this run).
  - Over a ~120 s absence window after the refusal: DesiredCapacity stays 1 and the id set in InService/Pending/Pending:Wait stays exactly the pre-refusal set.
  - SetDesiredCapacity(DesiredCapacity=2, HonorCooldown=false) -> two instances reach "InService"; the original id is still present and the new id reports State.Name "running" from ec2.DescribeInstances.
Actual (emulator): none of those observations is produced; the run is killed at the 60 s replay cap during the very first wait (the setup group reaching one InService instance).

Cause 2 — [mismatch] autoscaling.suspended-launch-process-blocks-launch
Replay error: "Check timed out after 60.0s" — none of the check's own assertions fired.
The check performs, in order: CreateAutoScalingGroup(MinSize=0, MaxSize=2, DesiredCapacity=0) from a launch template; SuspendProcesses(ScalingProcesses=["Launch"]) and asserts "Launch" appears in SuspendedProcesses; SetDesiredCapacity(DesiredCapacity=1) and asserts DesiredCapacity == 1; asserts Instances stays empty while Launch is suspended; ResumeProcesses(ScalingProcesses=["Launch"]) and asserts "Launch" is gone from SuspendedProcesses; then waits for exactly one Instance with LifecycleState == "InService".
Expected (AWS): 200 on suspend/resume, DesiredCapacity recorded as 1 with an empty Instances list during the suspension, and exactly one instance reaching LifecycleState "InService" after the resume.
Actual (emulator): the scenario never reaches that terminal state and is cut off at the check budget.

No per-run value (instance id, group name, timestamp, request id) is part of either expectation.

## Steps to Reproduce
Common setup: ssm.GetParameter(Name=/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) for the AMI; ec2.CreateLaunchTemplate(LaunchTemplateData={ImageId=<that AMI>, InstanceType=t3.micro}); two "available" subnets of the shared-network VPC in AZs offering t3.micro for VPCZoneIdentifier.

Cause 1 (check autoscaling.set-desired-capacity-above-max-size-rejected-and-no-instance-is-launched):
1. autoscaling.CreateAutoScalingGroup(AutoScalingGroupName=<name>, LaunchTemplate={LaunchTemplateName=<template>, Version=$Latest}, MinSize=0, MaxSize=2, DesiredCapacity=1, VPCZoneIdentifier="<subnet-a>,<subnet-b>", HealthCheckGracePeriod=0).
2. Poll autoscaling.DescribeAutoScalingGroups(AutoScalingGroupNames=[<name>]) until exactly one Instances[] entry reports LifecycleState "InService" — against the emulator this never happens.
3. autoscaling.SetDesiredCapacity(AutoScalingGroupName=<name>, DesiredCapacity=5, HonorCooldown=false) -> expect HTTP 400, Error Code "ValidationError", Message "New SetDesiredCapacity value 5 is above max value 2 for the AutoScalingGroup."
4. Re-read DescribeAutoScalingGroups repeatedly for ~120 s: DesiredCapacity must stay 1 and the id set in InService/Pending/Pending:Wait must stay exactly the pre-refusal set.
5. autoscaling.SetDesiredCapacity(AutoScalingGroupName=<name>, DesiredCapacity=2, HonorCooldown=false) -> poll until TWO instances report "InService"; the original id must still be present and the new id must report State.Name "running" from ec2.DescribeInstances.

Cause 2 (check autoscaling.suspended-launch-process-blocks-launch):
1. autoscaling.CreateAutoScalingGroup(AutoScalingGroupName=<name>, LaunchTemplate={LaunchTemplateName=<template>, Version=$Latest}, MinSize=0, MaxSize=2, DesiredCapacity=0, VPCZoneIdentifier="<subnet-a>,<subnet-b>", HealthCheckGracePeriod=0).
2. autoscaling.SuspendProcesses(AutoScalingGroupName=<name>, ScalingProcesses=["Launch"]); DescribeAutoScalingGroups must show SuspendedProcesses containing ProcessName "Launch".
3. autoscaling.SetDesiredCapacity(AutoScalingGroupName=<name>, DesiredCapacity=1); DescribeAutoScalingGroups must report DesiredCapacity == 1 with Instances empty, and Instances must STAY empty while Launch is suspended.
4. autoscaling.ResumeProcesses(AutoScalingGroupName=<name>, ScalingProcesses=["Launch"]); "Launch" must no longer appear in SuspendedProcesses.
5. Poll DescribeAutoScalingGroups until exactly one Instance reports LifecycleState "InService" — against the emulator this never happens and the check is killed at its 60 s cap.
