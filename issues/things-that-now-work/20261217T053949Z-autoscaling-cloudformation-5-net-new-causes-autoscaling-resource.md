Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__cloudformation.deploy-lifecycle-hook-move-to-missing-group-rejected-original-kept autoscaling__cloudformation.deploy-lifecycle-hook-template-global-timeout-rejected autoscaling__cloudformation.deploy-scaling-policy-group-change-replaces-policy autoscaling__cloudformation.deploy-scaling-policy-template-policy-name-kept-and-read-by-getatt autoscaling__cloudformation.deploy-scheduled-action-name-minted-not-template-set
Issue-Key: autoscaling__cloudformation.deploy-lifecycle-hook-move-to-missing-group-rejected-original-kept|run#18|AssertionError|assert staged == ("Modify", "True", [("Properties", "AutoScalingGroupName", "Always")]), (
Issue-Key: autoscaling__cloudformation.deploy-lifecycle-hook-template-global-timeout-rejected|run#20|AssertionError|assert got == want, f"validation rows {rows!r}, expected {want!r}"
Issue-Key: autoscaling__cloudformation.deploy-scaling-policy-group-change-replaces-policy|run#18|AssertionError|assert stack_outputs(cf, stack_id)["PolicyArn"] == first, "an in-place edit changed the ARN"
Issue-Key: autoscaling__cloudformation.deploy-scaling-policy-template-policy-name-kept-and-read-by-getatt|run#13|AssertionError|assert (listed, got) == ([chosen], chosen), (
Issue-Key: autoscaling__cloudformation.deploy-scheduled-action-name-minted-not-template-set|_assert_minted#13|AssertionError|assert isinstance(name, str) and re.fullmatch(shape, name), (
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling__cloudformation: 5 net-new causes — AutoScaling resource names are minted instead of taken from the template, group-name changes are not replacement-staged, and GlobalTimeout property validation never runs

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Five independent root causes in how CloudFormation provisions AWS::AutoScaling::* resources, grounded in failing checks of the `autoscaling__cloudformation` suite. Numbered; a fixer must close all five before submitting.

Cause 1 of 5 — a lifecycle hook's AutoScalingGroupName change is staged as an in-place Modify.
AWS: AutoScalingGroupName on AWS::AutoScaling::LifecycleHook is a create-only property. A change set that moves the hook to a different group stages the resource as Action `Modify` with Replacement `True` and the ResourceChange detail reporting RequiresRecreation `Always` for Properties/AutoScalingGroupName. Executing it against a group that does not exist then fails the hook's update and ends the stack in UPDATE_ROLLBACK_COMPLETE with the original hook kept.
Emulator: stages the same change as Replacement `False` with RequiresRecreation `Never`.
Why: a client reading the change set is told the move is a harmless in-place edit, when AWS would recreate the resource — the central safety signal of a change set is wrong.
Fix: the resource-type metadata/change-set computation for AWS::AutoScaling::LifecycleHook (create-only property list) in the CloudFormation change-set engine.
Traces: autoscaling__cloudformation.deploy-lifecycle-hook-move-to-missing-group-rejected-original-kept.

Cause 2 of 5 — early property validation of LifecycleHook GlobalTimeout never fires.
AWS: GlobalTimeout is a read-only/unsettable property of AWS::AutoScaling::LifecycleHook; a template that sets it is refused by early property validation. The stack ends ROLLBACK_COMPLETE having provisioned nothing, and the validation report carries a row for logical id `Hook` of type PROPERTY_VALIDATION with status FAILED / FAIL pointing at `/Resources/Hook/Properties/GlobalTimeout`.
Emulator: produces no validation rows at all.
Why: a client gets no machine-readable reason for the failed stack, and templates setting an unsettable property are not caught where AWS catches them.
Fix: the CloudFormation property-validation pass and its validation-row reporting for AWS::AutoScaling::LifecycleHook.
Traces: autoscaling__cloudformation.deploy-lifecycle-hook-template-global-timeout-rejected.

Cause 3 of 5 — an in-place edit of a scaling policy changes its physical id (ARN).
AWS: editing a mutable property of AWS::AutoScaling::ScalingPolicy (e.g. ScalingAdjustment) is an in-place Modify (Replacement False, RequiresRecreation Never) and the policy keeps its ARN — the stack's exported PolicyArn is unchanged after the update. Only a change to the create-only AutoScalingGroupName recreates the policy on the other group.
Emulator: the in-place adjustment edit changes the exported PolicyArn, i.e. the policy is recreated where AWS updates it.
Why: anything holding the policy ARN (alarms, exports, cross-stack references) is invalidated by an edit AWS performs without disturbing it.
Fix: the AWS::AutoScaling::ScalingPolicy update handler in the CloudFormation provisioning engine (update in place rather than re-create; preserve the physical resource id).
Traces: autoscaling__cloudformation.deploy-scaling-policy-group-change-replaces-policy.

Cause 4 of 5 — a template-set PolicyName is discarded and a name is minted instead.
AWS: when AWS::AutoScaling::ScalingPolicy sets PolicyName, the policy keeps exactly that name: DescribePolicies lists it, `Fn::GetAtt PolicyName` reads it, and the physical resource id ends in `:autoScalingGroupName/<group>:policyName/<the chosen name>`. Only when PolicyName is omitted does CloudFormation mint `<stack>-<logical id>-<suffix>`.
Emulator: mints `<stack>-Scale-<12 chars>` even when the template sets PolicyName, and GetAtt reads the minted name.
Why: a client that names its policy to reference it from elsewhere finds a different name in the service, so every reference by that name breaks.
Fix: the AWS::AutoScaling::ScalingPolicy create handler's name resolution (honour the template's PolicyName; mint only when absent).
Traces: autoscaling__cloudformation.deploy-scaling-policy-template-policy-name-kept-and-read-by-getatt.

Cause 5 of 5 — a scheduled action's name is NOT minted where AWS mints it.
AWS: ScheduledActionName on AWS::AutoScaling::ScheduledAction is not settable from the template — CloudFormation always mints the name as the stack name's first 6 characters, the logical id's first 5 characters and a 12-character suffix of capitals and digits (`<stack[:6]>-Actio-<12 chars>`), that minted name is what Ref and `GetAtt ScheduledActionName` return, and the template's requested name is ignored (no validation rows are raised for it).
Emulator: the action takes the template's requested name, so the Ref/GetAtt value is the template-set name and does not match the minted shape.
Why: this is the mirror of Cause 4 — the emulator honours the template where AWS mints and mints where AWS honours; a client cannot predict either resource's real name.
Fix: the AWS::AutoScaling::ScheduledAction create handler's name resolution.
Traces: autoscaling__cloudformation.deploy-scheduled-action-name-minted-not-template-set.

## Evidence
Cause 1: staged as ('Modify', 'False', [('Properties', 'AutoScalingGroupName', 'Never')]); expected ('Modify', 'True', [('Properties', 'AutoScalingGroupName', 'Always')]).
Cause 2: validation rows []; expected [('Hook', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Hook/Properties/GlobalTimeout')].
Cause 3: 'AssertionError: an in-place edit changed the ARN' — the stack output PolicyArn after executing the ScalingAdjustment-only change set differs from the ARN before it.
Cause 4: group lists ['<stack>-Scale-EA7A7CDBEFB2'], GetAtt PolicyName '<stack>-Scale-EA7A7CDBEFB2', while the template set '<stack>-scale-out'; expected both to equal the template-set name and the physical id to end in ':policyName/<template-set name>'.
Cause 5: minted action name '<stack>' (the template's requested name) does not match the required shape '<stack[:6]>-Actio-[A-Z0-9]{12}'.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the cloudformation and autoscaling clients.
2. Cause 1: deploy a stack with an AWS::AutoScaling::AutoScalingGroup and an AWS::AutoScaling::LifecycleHook on it; create a change set whose template points the hook's AutoScalingGroupName at a non-existent group and read the ResourceChange for logical id Hook (Action/Replacement/Details RequiresRecreation).
3. Cause 2: create a stack whose LifecycleHook sets GlobalTimeout and read the stack's validation rows and events.
4. Cause 3: deploy a stack with an AWS::AutoScaling::ScalingPolicy, note the exported PolicyArn, then create/execute a change set that only changes ScalingAdjustment and re-read the output.
5. Cause 4: deploy a stack whose ScalingPolicy sets PolicyName; call DescribePolicies on the group, read GetAtt PolicyName and DescribeStackResource's PhysicalResourceId.
6. Cause 5: deploy a stack whose ScheduledAction sets ScheduledActionName; read Ref/GetAtt ScheduledActionName and compare with the minted shape.
