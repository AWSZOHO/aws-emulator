Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.attach-eleven-target-groups-in-one-call-rejected autoscaling.detach-of-eleven-target-groups-in-one-call-rejected autoscaling.enter-standby-with-twenty-one-instance-ids-rejected autoscaling.exit-standby-more-than-twenty-instances-rejected autoscaling.delete-tags-by-key-alone-removes-tag-and-wrong-value-keeps-it autoscaling.delete-tags-with-a-mismatched-value-keeps-the-tag autoscaling.delete-tags-aws-reserved-prefix-key-rejected autoscaling.create-group-none-reservation-preference-with-target-rejected autoscaling.create-group-reservation-target-beside-none-preference-rejected autoscaling.update-group-reservation-target-beside-default-preference-rejected autoscaling.spot-instance-pools-beside-price-capacity-optimized-rejected autoscaling.update-weights-on-only-some-overrides-rejected autoscaling.retain-on-abandon-policy-without-an-abandon-termination-hook-rejected autoscaling.execute-disabled-scaling-policy-rejected-until-reenabled autoscaling.exit-standby-activity-reconciles-with-described-activity
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.attach-eleven-target-groups-in-one-call-rejected|run#19|AssertionError|assert refused == (
Issue-Key: autoscaling.detach-of-eleven-target-groups-in-one-call-rejected|run#26|AssertionError|assert (code, msg) == ("ValidationError", (
Issue-Key: autoscaling.enter-standby-with-twenty-one-instance-ids-rejected|run#17|AssertionError|assert got == want, f"EnterStandby with 21 ids gave {got!r}, expected {want!r}"
Issue-Key: autoscaling.exit-standby-more-than-twenty-instances-rejected|run#23|AssertionError|assert over == (
Issue-Key: autoscaling.delete-tags-by-key-alone-removes-tag-and-wrong-value-keeps-it|run#16|AssertionError|assert final == {"sim2real": CHECK, "shape": "square"}, (
Issue-Key: autoscaling.delete-tags-with-a-mismatched-value-keeps-the-tag|run#18|AssertionError|assert seen == wanted, (
Issue-Key: autoscaling.delete-tags-aws-reserved-prefix-key-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: autoscaling.create-group-none-reservation-preference-with-target-rejected|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: autoscaling.create-group-reservation-target-beside-none-preference-rejected|_rejection#6|AssertionError|raise AssertionError(f"the request was accepted, but a refusal was expected: {resp!r}")
Issue-Key: autoscaling.update-group-reservation-target-beside-default-preference-rejected|_refusal_of#8|AssertionError|raise AssertionError(f"UpdateAutoScalingGroup accepted a request it should refuse: {out!r}")
Issue-Key: autoscaling.spot-instance-pools-beside-price-capacity-optimized-rejected|_refusal#14|AssertionError|raise AssertionError(f"the request was accepted instead of refused: {answer!r}")
Issue-Key: autoscaling.update-weights-on-only-some-overrides-rejected|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: autoscaling.retain-on-abandon-policy-without-an-abandon-termination-hook-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {answer!r}")
Issue-Key: autoscaling.execute-disabled-scaling-policy-rejected-until-reenabled|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, got a success: {result!r}")
Issue-Key: autoscaling.exit-standby-activity-reconciles-with-described-activity|run#23|AssertionError|assert sorted(act) == sorted([
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling: 10 net-new causes — DeleteTags ignores tag values and the aws: prefix, capacity-reservation/mixed-instances/lifecycle-policy validation is missing, ExecutePolicy ignores Enabled, and four refusal messages diverge

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTags

## Description
Ten independent root causes on the Auto Scaling control plane, all grounded in failing behavioral checks of the `autoscaling` suite. Each is numbered; a fixer must close all ten before submitting.

Cause 1 of 10 — AttachLoadBalancerTargetGroups / DetachLoadBalancerTargetGroups over-limit message.
AWS: both operations refuse a call naming more than 10 target groups with ValidationError (HTTP 400) and the message `Trying to update too many Load Balancers/Target Groups at once. The limit is <limit>` — fixed text, with the limit (10) as the only variable part. The limit is shared across Load Balancers and Target Groups, which is why AWS words it that way. (recorded behavior only for the exact string; Smithy models AttachLoadBalancerTargetGroups.TargetGroupARNs with no list bound, so the limit is a service rule, not a model constraint.)
Emulator: refuses with ValidationError but the message `Trying to update too many Target Groups at once. The limit is 10` — the `Load Balancers/` segment of the fixed text is missing.
Why: a client that matches on the refusal text (or a human reading it) cannot tell this is the shared load-balancer/target-group batch limit, and message-asserting code breaks.
Fix: the message template in the AttachLoadBalancerTargetGroups and DetachLoadBalancerTargetGroups handlers' validation.
Traces: autoscaling.attach-eleven-target-groups-in-one-call-rejected, autoscaling.detach-of-eleven-target-groups-in-one-call-rejected.

Cause 2 of 10 — EnterStandby / ExitStandby instance-id count refusal is the generic model-constraint message.
AWS: EnterStandby with more than 20 ids is refused with ValidationError and the operation's own message `List exceeds the maximum number of instances to place into Standby. Please retry your request with fewer instances.`; ExitStandby's counterpart is `List exceeds the maximum number of instances to move out of Standby. Please retry your request with fewer instances.` Both are entirely fixed text. At exactly 20 ids the count passes and membership refuses instead, with `The instances <comma-separated ids> are not part of Auto Scaling group <group>.`
Emulator: answers ValidationError with the generic constraint rendering `1 validation error detected: Value with 21 items at 'instanceIds' failed to satisfy constraint: Member must have length less than or equal to 20` for both operations.
Why: the emulator reports a model-shape violation where AWS reports a service rule; clients keying on the documented standby wording see an unknown message, and the two operations are no longer distinguishable.
Fix: the EnterStandby and ExitStandby handlers' validation — the id-count check must precede/replace the generic list-length constraint rendering and emit the operation-specific text.
Traces: autoscaling.enter-standby-with-twenty-one-instance-ids-rejected, autoscaling.exit-standby-more-than-twenty-instances-rejected.

Cause 3 of 10 — DeleteTags matches on Key alone and ignores the supplied Value.
AWS: DeleteTags removes a tag only when the entry matches the stored tag; an entry naming the right Key with a different Value does NOT remove the stored tag (the call still returns 200). Smithy: DeleteTags.Tags is a list of Tag{ResourceId, ResourceType, Key, Value}. (recorded behavior for the match semantics.)
Emulator: deletes the tag whenever the Key matches, discarding Value. After a mismatched-value delete of `shape` (stored `square`) the tag is gone; after DeleteTags with value `beta` for a tag stored as `alpha`, DescribeTags no longer lists that key.
Why: a client that passes the value it believes a tag holds silently destroys a tag it did not intend to touch — a data-loss divergence, not a cosmetic one.
Fix: the DeleteTags handler's matching predicate in the tag state layer: compare Value when the request supplies one.
Traces: autoscaling.delete-tags-by-key-alone-removes-tag-and-wrong-value-keeps-it, autoscaling.delete-tags-with-a-mismatched-value-keeps-the-tag.

Cause 4 of 10 — DeleteTags accepts a reserved `aws:`-prefixed key.
AWS: deleting a tag whose key begins with the reserved `aws:` prefix is refused with ValidationError (HTTP 400) and the message `Your account is not allowed to delete tag <key>` — fixed lead, with the request's key as the only variable part. The group's tags are left unchanged.
Emulator: returns 200 for `DeleteTags(Key="aws:origin")`.
Why: a client can delete AWS-reserved tags in the emulator that real AWS protects, so tag-protection behavior cannot be exercised.
Fix: the DeleteTags handler's validation (reserved-prefix guard, before the state mutation).
Traces: autoscaling.delete-tags-aws-reserved-prefix-key-rejected.

Cause 5 of 10 — CapacityReservationSpecification preference/target conflict is not validated on create or update.
AWS: a request whose CapacityReservationSpecification sets CapacityReservationPreference to `none` or `default` AND also supplies a CapacityReservationTarget is refused with ValidationError (HTTP 400) and the message `You can't specify CapacityReservationPreference as default or none and provide a CapacityReservationTarget in the same request.` (all fixed text). The refused CreateAutoScalingGroup leaves no group behind, and the refused UpdateAutoScalingGroup leaves the stored specification unchanged.
Emulator: answers HTTP 200 for all three shapes (preference `none` + target on create, target beside a `none` preference on create, target beside a `default` preference on update) and stores the contradictory specification.
Why: an invalid capacity-reservation configuration is persisted, so a client never learns its request was self-contradictory and later launches behave arbitrarily.
Fix: CreateAutoScalingGroup and UpdateAutoScalingGroup validation of CapacityReservationSpecification.
Traces: autoscaling.create-group-none-reservation-preference-with-target-rejected, autoscaling.create-group-reservation-target-beside-none-preference-rejected, autoscaling.update-group-reservation-target-beside-default-preference-rejected.

Cause 6 of 10 — SpotInstancePools beside a non-lowest-price allocation strategy is accepted.
AWS: a MixedInstancesPolicy whose InstancesDistribution sets SpotInstancePools together with SpotAllocationStrategy `price-capacity-optimized` is refused with ValidationError and the message `SpotInstancePools option is only available with the lowest-price allocation strategy.` (fixed text).
Emulator: answers HTTP 200.
Why: a client gets a group whose spot allocation strategy and pool count contradict each other, with no signal.
Fix: MixedInstancesPolicy/InstancesDistribution validation shared by CreateAutoScalingGroup and UpdateAutoScalingGroup.
Traces: autoscaling.spot-instance-pools-beside-price-capacity-optimized-rejected.

Cause 7 of 10 — WeightedCapacity set on only some overrides is accepted.
AWS: a MixedInstancesPolicy whose LaunchTemplate.Overrides give WeightedCapacity to some but not all instance types is refused with ValidationError and the message `Not all instance types have a defined WeightedCapacity. Specify missing weights, or remove all weights, and try again.` (fixed text).
Emulator: UpdateAutoScalingGroup answers HTTP 200 for a partially weighted override list.
Why: weighted capacity is then undefined for some types, so desired-capacity accounting silently diverges from what AWS would compute.
Fix: MixedInstancesPolicy override validation in the UpdateAutoScalingGroup (and CreateAutoScalingGroup) handler.
Traces: autoscaling.update-weights-on-only-some-overrides-rejected.

Cause 8 of 10 — InstanceLifecyclePolicy retain-on-abandon without an ABANDON terminate hook is accepted.
AWS: CreateAutoScalingGroup with `InstanceLifecyclePolicy={RetentionTriggers:{TerminateHookAbandon: retain}}` and a terminate lifecycle hook whose DefaultResult is CONTINUE is refused with error code InvalidQueryParameter (HTTP 400) and the message `InstanceLifecyclePolicy requires at least one terminate lifecycle hook with default result ABANDON. Configure a terminate lifecycle hook with ABANDON result, or remove InstanceLifecyclePolicy and try again.` (fixed text), leaving no group behind. The same request with DefaultResult ABANDON is accepted.
Emulator: answers HTTP 200 for the CONTINUE-only hook and creates the group.
Why: a retention policy that can never fire is accepted, so a client believes instances will be retained on abandon when nothing can abandon them.
Fix: CreateAutoScalingGroup validation, cross-checking InstanceLifecyclePolicy against LifecycleHookSpecificationList.
Traces: autoscaling.retain-on-abandon-policy-without-an-abandon-termination-hook-rejected.

Cause 9 of 10 — ExecutePolicy ignores a policy's Enabled=false.
AWS: ExecutePolicy against a scaling policy that has been disabled is refused with ValidationError (HTTP 400) and a message of the fixed form `Cannot execute a disabled policy. Enable the <policy name> policy and try again` — fixed lead `Cannot execute a disabled policy. Enable the `, the request's policy name, fixed tail ` policy and try again`. Re-enabling the policy makes the same call succeed.
Emulator: answers HTTP 200 and executes the disabled policy.
Why: disabling a policy is not an effective control in the emulator — a client's safety switch does nothing.
Fix: the ExecutePolicy handler's guard on the stored policy's Enabled flag.
Traces: autoscaling.execute-disabled-scaling-policy-rejected-until-reenabled.

Cause 10 of 10 — the Activity in the ExitStandby answer carries an extra AutoScalingGroupARN member.
AWS: the Activity returned by ExitStandby carries exactly ActivityId, AutoScalingGroupName, Cause, Description, Details, Progress, StartTime and StatusCode. (Smithy: Activity has an optional AutoScalingGroupARN, but AWS does not populate it on this answer — recorded behavior.)
Emulator: the returned activity carries an additional AutoScalingGroupARN member alongside those eight.
Why: clients that reconcile the ExitStandby answer against DescribeScalingActivities by exact member set see a shape AWS never serves.
Fix: the ExitStandby response serializer (which Activity members it projects).
Traces: autoscaling.exit-standby-activity-reconciles-with-described-activity.

## Evidence
Cause 1: expected ('ValidationError', 'Trying to update too many Load Balancers/Target Groups at once. The limit is 10'); got ('ValidationError', 'Trying to update too many Target Groups at once. The limit is 10') on both attach and detach of 11 target groups.
Cause 2: expected ('ValidationError', 'List exceeds the maximum number of instances to place into Standby. Please retry your request with fewer instances.'); got ('ValidationError', "1 validation error detected: Value with 21 items at 'instanceIds' failed to satisfy constraint: Member must have length less than or equal to 20"). ExitStandby likewise, where AWS says '...to move out of Standby...'.
Cause 3: after a mismatched-value delete of key `shape` (stored value `square`) and a matching delete of `size`, DescribeTags lists only the check marker — `shape` was expected to survive with value `square`. Second check: after DeleteTags with value 'beta' for a tag stored as 'alpha', DescribeTags gave {'owner-team': 'platform', 'sim2real': ...}; expected the 'cost-centre': 'alpha' entry to remain.
Cause 4: DeleteTags(Key='aws:origin') returned HTTPStatusCode 200; expected ('ValidationError', 'Your account is not allowed to delete tag aws:origin').
Cause 5: all three requests returned HTTPStatusCode 200; expected ('ValidationError', "You can't specify CapacityReservationPreference as default or none and provide a CapacityReservationTarget in the same request.").
Cause 6: returned HTTPStatusCode 200; expected ('ValidationError', 'SpotInstancePools option is only available with the lowest-price allocation strategy.').
Cause 7: UpdateAutoScalingGroup returned HTTPStatusCode 200; expected ('ValidationError', 'Not all instance types have a defined WeightedCapacity. Specify missing weights, or remove all weights, and try again.').
Cause 8: CreateAutoScalingGroup returned HTTPStatusCode 200; expected ('InvalidQueryParameter', 'InstanceLifecyclePolicy requires at least one terminate lifecycle hook with default result ABANDON. Configure a terminate lifecycle hook with ABANDON result, or remove InstanceLifecyclePolicy and try again.').
Cause 9: ExecutePolicy returned HTTPStatusCode 200; expected code ValidationError with message starting 'Cannot execute a disabled policy. Enable the ' and ending ' policy and try again'.
Cause 10: the returned activity carries fields ['ActivityId', 'AutoScalingGroupARN', 'AutoScalingGroupName', 'Cause', 'Description', 'Details', 'Progress', 'StartTime', 'StatusCode']; expected that set without AutoScalingGroupARN.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point an autoscaling client at it.
2. Cause 1: create a group, attach 11 target groups in one AttachLoadBalancerTargetGroups call (and 11 in one DetachLoadBalancerTargetGroups call); read the refusal message.
3. Cause 2: with one group member, call EnterStandby with 21 instance ids, then ExitStandby with 21 ids; read the refusal messages.
4. Cause 3: CreateOrUpdateTags a group tag {Key: shape, Value: square}, then DeleteTags with {Key: shape, Value: circle}; DescribeTags.
5. Cause 4: DeleteTags with Key 'aws:origin' on a group.
6. Cause 5: CreateAutoScalingGroup with CapacityReservationSpecification {CapacityReservationPreference: none, CapacityReservationTarget: {CapacityReservationIds: [cr-...]}}; repeat with preference `default` via UpdateAutoScalingGroup.
7. Cause 6: CreateAutoScalingGroup with MixedInstancesPolicy InstancesDistribution {SpotAllocationStrategy: price-capacity-optimized, SpotInstancePools: 2}.
8. Cause 7: UpdateAutoScalingGroup with a MixedInstancesPolicy whose Overrides set WeightedCapacity on only some instance types.
9. Cause 8: CreateAutoScalingGroup with InstanceLifecyclePolicy RetentionTriggers.TerminateHookAbandon=retain and a single EC2_INSTANCE_TERMINATING hook with DefaultResult CONTINUE.
10. Cause 9: PutScalingPolicy, then UpdateAutoScalingGroup/PutScalingPolicy to set Enabled=false, then ExecutePolicy.
11. Cause 10: EnterStandby then ExitStandby one instance and inspect the member set of the returned Activity.
Each step: compare status, error code and message against the AWS behavior described above.
