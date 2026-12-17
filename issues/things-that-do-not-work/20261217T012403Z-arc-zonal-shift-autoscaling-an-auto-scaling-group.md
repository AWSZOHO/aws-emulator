Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-zonal-shift__autoscaling.group-zonal-shift-policy-registers-with-arc-and-disabling-it-deregisters arc-zonal-shift__autoscaling.start-zonal-shift-on-group-without-zonal-shift-enabled-rejected
Issue-Key: arc-zonal-shift__autoscaling.group-zonal-shift-policy-registers-with-arc-and-disabling-it-deregisters|_until#16|AssertionError|raise AssertionError(f"timed out waiting for {what}")
Issue-Key: arc-zonal-shift__autoscaling.start-zonal-shift-on-group-without-zonal-shift-enabled-rejected|_until#11|AssertionError|raise AssertionError(f"timed out waiting for {what}")
Issue-Finder-Service: com.amazonaws.arczonalshift#PercDataPlane
Issue-Trace-Services: com.amazonaws.arczonalshift#PercDataPlane com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# arc-zonal-shift__autoscaling: an Auto Scaling group with AvailabilityZoneImpairmentPolicy.ZonalShiftEnabled=true is never registered as an ARC managed resource

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetManagedResource

## Description
Cause 1 of 1: enabling zonal shift on an Auto Scaling group does not make the group an ARC managed resource.
AWS: recorded behavior only for the cross-service registration (the arc-zonal-shift model has no registration operation; the behavior is documented at https://docs.aws.amazon.com/autoscaling/ec2/userguide/ec2-auto-scaling-zonal-shift.html). Recorded behavior: after CreateAutoScalingGroup (or UpdateAutoScalingGroup) with AvailabilityZoneImpairmentPolicy={'ZonalShiftEnabled': true, ...} over subnets in two AZs, ARC registers the group: GetManagedResource(resourceIdentifier=<group ARN>) stops refusing and returns a managed resource whose arn is the group ARN, whose name is the group name and whose zonalShifts is [] (Smithy: ManagedResourceSummary.arn/name/availabilityZones/zonalShifts), and ListManagedResources lists that ARN. Until registration completes the read is refused with AccessDeniedException ('Requested resource is not available.') or ResourceNotFoundException; after the policy is turned off again (ZonalShiftEnabled=false) the group is deregistered and the read goes back to that refusal and the ARN leaves ListManagedResources.
Emulator: the refusal never ends. Both checks poll GetManagedResource on the group ARN until their budget expires and the emulator keeps answering the not-available refusal, so the group is never a managed resource, never appears in ListManagedResources, and the whole ARC-on-ASG surface (StartZonalShift on a group, the rejection of a shift on a group whose policy is off, deregistration on disable) is unreachable.
Why: a client that enables zonal shift on an Auto Scaling group and then drives ARC against it waits forever and then sees a not-available error, instead of a managed resource it can shift. Every ARC workflow whose resource is an Auto Scaling group rather than a load balancer is impossible to exercise.
Fix: the cross-service registration path — the Auto Scaling group's AvailabilityZoneImpairmentPolicy state change must register (and on disable deregister) the group in the ARC managed-resource state that GetManagedResource and ListManagedResources read, with the group ARN as arn, the group name as name, the group's AZs as availabilityZones and an empty zonalShifts.
Traces: arc-zonal-shift__autoscaling.group-zonal-shift-policy-registers-with-arc-and-disabling-it-deregisters, arc-zonal-shift__autoscaling.start-zonal-shift-on-group-without-zonal-shift-enabled-rejected.

## Evidence
AssertionError: timed out waiting for ARC to register the group as a managed resource (check group-zonal-shift-policy-registers-with-arc-and-disabling-it-deregisters, after the group describes AvailabilityZoneImpairmentPolicy == {'ZonalShiftEnabled': True, 'ImpairedZoneHealthCheckBehavior': 'IgnoreUnhealthy'}).
AssertionError: timed out waiting for ARC to register the enabled group (check start-zonal-shift-on-group-without-zonal-shift-enabled-rejected).
Expected: GetManagedResource(resourceIdentifier=<autoScalingGroup ARN>) eventually returns {'arn': <group ARN>, 'name': <group name>, 'zonalShifts': [], ...} and ListManagedResources includes that ARN. Actual: GetManagedResource keeps answering the not-available refusal for the whole polling budget and the ARN never appears.

## Steps to Reproduce
Create two subnets in two AZs and a launch template, then CreateAutoScalingGroup(MinSize=0, MaxSize=1, DesiredCapacity=0, VPCZoneIdentifier=<both subnets>, AvailabilityZoneImpairmentPolicy={'ZonalShiftEnabled': True, 'ImpairedZoneHealthCheckBehavior': 'IgnoreUnhealthy'}). Confirm DescribeAutoScalingGroups echoes the policy, then poll arc-zonal-shift GetManagedResource(resourceIdentifier=<AutoScalingGroupARN>) and ListManagedResources: the group never registers. Then UpdateAutoScalingGroup(AvailabilityZoneImpairmentPolicy={'ZonalShiftEnabled': False}) and observe that deregistration cannot be observed either.
