Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2.attach-instances-of-a-stopped-instance-rejected-while-a-running-one-attaches autoscaling__ec2.attach-instances-of-another-groups-member-rejected-until-it-is-detached autoscaling__ec2.batch-terminate-naming-another-groups-instance-rejected autoscaling__ec2.launch-instances-into-a-subnet-outside-the-group-rejected autoscaling__ec2.launch-instances-into-a-zone-outside-the-group-rejected autoscaling__ec2.launch-instances-lands-in-the-zone-ec2-names-by-name-or-id autoscaling__ec2.launch-instances-without-a-zone-on-a-multi-zone-group-rejected autoscaling__ec2.launch-instances-answer-matches-the-instances-ec2-describes autoscaling__ec2.launch-instances-requested-capacity-is-weighted-units autoscaling__ec2.launch-instances-on-a-group-mixing-on-demand-and-spot-rejected autoscaling__ec2.capacity-reservation-target-with-two-reservation-ids-rejected-while-one-id-is-launched-into autoscaling__ec2.group-on-a-launch-template-naming-a-host-id-rejected autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected
Issue-Key: autoscaling__ec2.attach-instances-of-a-stopped-instance-rejected-while-a-running-one-attaches|run#17|AssertionError|assert got == ("ValidationError",
Issue-Key: autoscaling__ec2.attach-instances-of-another-groups-member-rejected-until-it-is-detached|run#17|AssertionError|assert got == ("ValidationError",
Issue-Key: autoscaling__ec2.batch-terminate-naming-another-groups-instance-rejected|run#11|AssertionError|assert got == ("ValidationError", f"The instance {outsider} is not part of Auto Scaling group {name}."), (
Issue-Key: autoscaling__ec2.launch-instances-into-a-subnet-outside-the-group-rejected|run#20|AssertionError|assert got == (
Issue-Key: autoscaling__ec2.launch-instances-into-a-zone-outside-the-group-rejected|run#18|AssertionError|assert got == (
Issue-Key: autoscaling__ec2.launch-instances-lands-in-the-zone-ec2-names-by-name-or-id|run#17|AssertionError|assert got == (
Issue-Key: autoscaling__ec2.launch-instances-without-a-zone-on-a-multi-zone-group-rejected|run#9|AssertionError|assert (code, msg) == expected, f"refusal was {(code, msg)!r}, expected {expected!r}"
Issue-Key: autoscaling__ec2.launch-instances-answer-matches-the-instances-ec2-describes|run#29|KeyError|assert batch["MarketType"] == "on-demand", f"answer market type {batch.get('MarketType')!r}"
Issue-Key: autoscaling__ec2.launch-instances-requested-capacity-is-weighted-units|run#22|AssertionError|assert len(started) == 1, (
Issue-Key: autoscaling__ec2.launch-instances-on-a-group-mixing-on-demand-and-spot-rejected|_refusal#17|AssertionError|raise AssertionError(f"the launch was expected to be refused but was accepted: {answer!r}")
Issue-Key: autoscaling__ec2.capacity-reservation-target-with-two-reservation-ids-rejected-while-one-id-is-launched-into|_error#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: autoscaling__ec2.group-on-a-launch-template-naming-a-host-id-rejected|_refusal#19|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling__ec2: 10 net-new causes — AttachInstances/TerminateInstanceInAutoScalingGroup/LaunchInstances refusal messages diverge, LaunchInstances drops MarketType and ignores weights, and four launch-source validations are missing

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LaunchInstances

## Description
Ten independent root causes where Auto Scaling meets EC2, all grounded in failing checks of the `autoscaling__ec2` suite. Numbered; a fixer must close all ten before submitting.

Cause 1 of 10 — AttachInstances' not-running refusal message.
AWS: attaching an instance that is not in the `running` state is refused with ValidationError (HTTP 400) and the message `Instance <instance id> [{Code: <ec2 state code>,Name: <ec2 state name>}] is not in correct state. Instance(s) must be in 'running' state.` — the bracketed clause carries EC2's own state code/name for that instance (80/stopped for a stopped one); the rest is fixed text. The refused attach adds no member and does not tag the instance.
Emulator: refuses with ValidationError but the message `Instance <id> is in stopped state, not in running state, and cannot be attached.` — different fixed text and no EC2 state tuple.
Why: clients matching the documented wording, and humans correlating the refusal with EC2's state code, get nothing they can use.
Fix: the AttachInstances handler's state-guard message.
Traces: autoscaling__ec2.attach-instances-of-a-stopped-instance-rejected-while-a-running-one-attaches.

Cause 2 of 10 — AttachInstances' already-a-member refusal message.
AWS: attaching an instance that already belongs to another Auto Scaling group is refused with ValidationError and the message `[The Instance: <instance id> is already part of AutoScalingGroup:<owning group name>]` — fixed text with the instance id and owning group name as variables, brackets included.
Emulator: answers `Instance <id> is already part of Auto Scaling group <group>.`
Why: same as above — the refusal is not the one AWS words, so error-text matching and operator diagnosis break.
Fix: the AttachInstances handler's membership guard message.
Traces: autoscaling__ec2.attach-instances-of-another-groups-member-rejected-until-it-is-detached.

Cause 3 of 10 — TerminateInstanceInAutoScalingGroup's not-a-member refusal message.
AWS: a request naming an instance that is not a member of the named group is refused with ValidationError and the message `The instance <instance id> is not part of Auto Scaling group <group name>.` — note the leading `The instance`.
Emulator: answers `Instance <id> is not part of Auto Scaling group <group>.` (`The instance` → `Instance`).
Why: the fixed lead of the message differs from AWS's, breaking exact-match error handling.
Fix: the TerminateInstanceInAutoScalingGroup handler's membership-guard message.
Traces: autoscaling__ec2.batch-terminate-naming-another-groups-instance-rejected.

Cause 4 of 10 — LaunchInstances' placement refusals use generic group-configuration wording instead of LaunchInstances' own messages.
AWS, for LaunchInstances:
  • a Subnets entry the group does not carry → ValidationError `Unrecognized Subnet: <subnet id>. The subnets on the Auto Scaling Group are: <the group's subnet ids>`;
  • an AvailabilityZones entry outside the group → ValidationError `Unrecognized Availability Zone: <zone>. The zones on the Auto Scaling Group are: <the group's zones>`;
  • neither zone nor subnet on a group spanning more than one zone → ValidationError `You must specify 1 of either AvailabilityZones, AvailabilityZoneIds, or Subnets`.
All three are fixed text with the offending value and the group's own list as variables.
Emulator: answers the group-create-style messages instead — `The specified subnets must be included in the subnet configuration of the Auto Scaling group`, `The specified Availability Zones must match or be included in the Availability Zone configuration of the Auto Scaling group`, and `Either AvailabilityZones or SubnetIds must be specified for Auto Scaling groups with multiple Availability Zone configurations`.
Why: the refusal never names which value was rejected or what the group actually carries, so a client cannot repair its request from the message, and text matching fails.
Fix: the LaunchInstances handler's placement validation and its message templates.
Traces: autoscaling__ec2.launch-instances-into-a-subnet-outside-the-group-rejected, autoscaling__ec2.launch-instances-into-a-zone-outside-the-group-rejected, autoscaling__ec2.launch-instances-lands-in-the-zone-ec2-names-by-name-or-id, autoscaling__ec2.launch-instances-without-a-zone-on-a-multi-zone-group-rejected.

Cause 5 of 10 — the LaunchInstances answer omits MarketType.
AWS: each entry of the LaunchInstances answer's Instances list carries MarketType alongside InstanceType, SubnetId, AvailabilityZone, AvailabilityZoneId and InstanceIds; for an On-Demand group it reads `on-demand`.
Emulator: the batch has no MarketType member at all (KeyError on access).
Why: a client reading the answer to learn how the capacity was purchased finds nothing, and strongly-typed SDK consumers see an absent required-in-practice field.
Fix: the LaunchInstances response serializer.
Traces: autoscaling__ec2.launch-instances-answer-matches-the-instances-ec2-describes.

Cause 6 of 10 — LaunchInstances reads RequestedCapacity as an instance count, not as weighted capacity units.
AWS: when the group's MixedInstancesPolicy gives the instance type a WeightedCapacity, RequestedCapacity is expressed in capacity UNITS: asking for 2 units of a type weighted 2 launches ONE instance and raises desired capacity by two.
Emulator: launches 2 instances for 2 units — the weight is ignored.
Why: a client asking for capacity units over-provisions by the weight factor, doubling cost and breaching MaxSize accounting.
Fix: the LaunchInstances handler's capacity accounting (consult the group's override weights).
Traces: autoscaling__ec2.launch-instances-requested-capacity-is-weighted-units.

Cause 7 of 10 — LaunchInstances on a group mixing On-Demand and Spot is accepted.
AWS: LaunchInstances requires the group's MixedInstancesPolicy to resolve to a single market; a policy whose OnDemandPercentageAboveBaseCapacity is neither 0 nor 100 is refused with ValidationError and the message `Your MixedInstancesPolicy must use a single market option in order to use this API 0 your OnDemandPercentageAboveBaseCapacity must be either 0 or 100` (fixed text).
Emulator: answers HTTP 200 and launches instances.
Why: a client gets instances whose market the API cannot report, defeating the single-market contract this operation relies on.
Fix: the LaunchInstances handler's mixed-instances-policy precondition.
Traces: autoscaling__ec2.launch-instances-on-a-group-mixing-on-demand-and-spot-rejected.

Cause 8 of 10 — a CapacityReservationTarget naming more than one reservation id is accepted.
AWS: CreateAutoScalingGroup with a CapacityReservationTarget carrying two CapacityReservationIds is refused with ValidationError and the message `Specifying more than one target CapacityReservationIds or CapacityReservationResoureGroupArns is not supported.` (fixed text — note AWS's own `Resoure` spelling), and leaves no group behind.
Emulator: answers HTTP 200 and creates the group.
Why: an unsupported reservation target is persisted, so launches into it behave arbitrarily and the client never learns the target was rejected.
Fix: CreateAutoScalingGroup validation of CapacityReservationSpecification.CapacityReservationTarget.
Traces: autoscaling__ec2.capacity-reservation-target-with-two-reservation-ids-rejected-while-one-id-is-launched-into.

Cause 9 of 10 — a launch-template version with Placement Tenancy `host` and a HostId is accepted by group create and update.
AWS: EC2 stores such a version, but Auto Scaling refuses a group on it with error code InvalidQueryParameter (HTTP 400) and the message `Incompatible launch template: Tenancy host ID is not supported for Auto Scaling.` (fixed text) — on CreateAutoScalingGroup (leaving no group) and on UpdateAutoScalingGroup (leaving the group on its previous version).
Emulator: both answer HTTP 200.
Why: the group is bound to a template Auto Scaling can never launch, so the failure surfaces later as unexplained launch failures instead of at the API boundary.
Fix: launch-template content validation shared by CreateAutoScalingGroup and UpdateAutoScalingGroup.
Traces: autoscaling__ec2.group-on-a-launch-template-naming-a-host-id-rejected.

Cause 10 of 10 — a launch-template version naming an image that does not exist is accepted by group create/update.
AWS: EC2 stores the version, but Auto Scaling refuses a group on it with ValidationError and the message `You must use a valid fully-formed launch template. The image id '[<image id>]' does not exist` — fixed text with the template's image id (in AWS's bracketed-quoted form) as the variable part. A version naming a real image is accepted.
Emulator: answers HTTP 200.
Why: the group is created against an unlaunchable template; a client never learns its AMI reference is dead.
Fix: the same launch-template content validation as Cause 9 (image resolution against EC2 state).
Traces: autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected.

Note: the resolved issues 20261128T214326Z-autoscaling-group-write-path-launch-source-and-launch.md and 20261127T094414Z-autoscaling-5-net-new-causes-... cover different launch-source validations; none of the ten causes above is covered by them.

## Evidence
Cause 1: got ('ValidationError', 'Instance i-010960b591707b829 is in stopped state, not in running state, and cannot be attached.'); expected ('ValidationError', "Instance i-010960b591707b829 [{Code: 80,Name: stopped}] is not in correct state. Instance(s) must be in 'running' state.").
Cause 2: got ('ValidationError', 'Instance i-014b34a2b69388046 is already part of Auto Scaling group <group-a>.'); expected ('ValidationError', '[The Instance: i-014b34a2b69388046 is already part of AutoScalingGroup:<group-a>]').
Cause 3: got ('ValidationError', 'Instance i-0178fcec99b69ae9d is not part of Auto Scaling group <group>.'); expected ('ValidationError', 'The instance i-0178fcec99b69ae9d is not part of Auto Scaling group <group>.').
Cause 4: got 'The specified subnets must be included in the subnet configuration of the Auto Scaling group' (expected 'Unrecognized Subnet: <subnet>. The subnets on the Auto Scaling Group are: <group subnets>'); got 'The specified Availability Zones must match or be included in the Availability Zone configuration of the Auto Scaling group' (expected 'Unrecognized Availability Zone: us-west-2b. The zones on the Auto Scaling Group are: us-west-2a'); got 'Either AvailabilityZones or SubnetIds must be specified for Auto Scaling groups with multiple Availability Zone configurations' (expected 'You must specify 1 of either AvailabilityZones, AvailabilityZoneIds, or Subnets').
Cause 5: KeyError: 'MarketType' on the LaunchInstances answer batch; expected batch['MarketType'] == 'on-demand'.
Cause 6: '2 units of a type weighted 2 should be one instance; answer held 2'.
Cause 7: LaunchInstances returned HTTPStatusCode 200 with one instance; expected ('ValidationError', 'Your MixedInstancesPolicy must use a single market option in order to use this API 0 your OnDemandPercentageAboveBaseCapacity must be either 0 or 100').
Cause 8: CreateAutoScalingGroup returned HTTPStatusCode 200; expected ('ValidationError', 'Specifying more than one target CapacityReservationIds or CapacityReservationResoureGroupArns is not supported.').
Cause 9: Create (and Update) returned HTTPStatusCode 200; expected ('InvalidQueryParameter', 'Incompatible launch template: Tenancy host ID is not supported for Auto Scaling.').
Cause 10: returned HTTPStatusCode 200; expected ('ValidationError', "You must use a valid fully-formed launch template. The image id '[<missing ami>]' does not exist").

## Steps to Reproduce
1. Boot the emulator from this checkout; use the ec2, ssm and autoscaling clients.
2. Cause 1: run two instances, stop one, then AttachInstances the stopped one to a group.
3. Cause 2: create two groups, let the first launch a member, then AttachInstances that member to the second group.
4. Cause 3: TerminateInstanceInAutoScalingGroup naming one own member and one instance of another group.
5. Cause 4: create a one-subnet/one-zone group and call LaunchInstances with (a) a subnet the group lacks, (b) a zone outside the group; create a two-zone group and call LaunchInstances with neither Subnets nor AvailabilityZones.
6. Cause 5: LaunchInstances on an On-Demand group and inspect the answer's Instances[0] for MarketType.
7. Cause 6: create a group with a MixedInstancesPolicy giving the instance type WeightedCapacity 2, then LaunchInstances with RequestedCapacity=2 and count the launched ids.
8. Cause 7: create a group whose InstancesDistribution has OnDemandPercentageAboveBaseCapacity between 1 and 99, then LaunchInstances.
9. Cause 8: CreateAutoScalingGroup with CapacityReservationTarget {CapacityReservationIds: [cr-a, cr-b]}.
10. Cause 9: CreateLaunchTemplate with Placement {Tenancy: host, HostId: h-...}, then CreateAutoScalingGroup (and UpdateAutoScalingGroup) on that version.
11. Cause 10: CreateLaunchTemplate naming a non-existent ImageId, then CreateAutoScalingGroup on that version.
