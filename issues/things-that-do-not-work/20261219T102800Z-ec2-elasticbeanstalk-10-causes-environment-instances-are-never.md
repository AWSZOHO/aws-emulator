Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elasticbeanstalk.dockerrun-bundle-files-land-in-app-current ec2__elasticbeanstalk.enabling-tag-propagation-replaces-the-instance-with-a-tagged-one ec2__elasticbeanstalk.environment-auto-scaling-group-replaces-terminated-instance ec2__elasticbeanstalk.environment-instances-carry-the-stack-that-launched-them ec2__elasticbeanstalk.immutable-update-launches-replacement-from-temporary-group ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer ec2__elasticbeanstalk.removed-instance-type-instance-is-replaced-by-a-listed-type ec2__elasticbeanstalk.security-groups-change-is-applied-to-the-environment-instance ec2__elasticbeanstalk.terminated-environment-keeps-its-application-for-a-new-environment ec2__elasticbeanstalk.terminated-environment-releases-its-elastic-ip-and-instance
Issue-Key: ec2__elasticbeanstalk.dockerrun-bundle-files-land-in-app-current|_wait_for#40|Timeout|time.sleep(pause)
Issue-Key: ec2__elasticbeanstalk.enabling-tag-propagation-replaces-the-instance-with-a-tagged-one|run#31|AssertionError|assert second_id != first_id, "the instance was kept, but the change requires a replacement"
Issue-Key: ec2__elasticbeanstalk.environment-auto-scaling-group-replaces-terminated-instance|_poll#38|AssertionError|raise AssertionError(f"{label}: not reached in {budget_s:.0f}s, last read {value!r}")
Issue-Key: ec2__elasticbeanstalk.environment-instances-carry-the-stack-that-launched-them|run#42|AssertionError|assert stack_arn.fullmatch(seen.get("aws:cloudformation:stack-id", "")), (
Issue-Key: ec2__elasticbeanstalk.immutable-update-launches-replacement-from-temporary-group|run#47|AssertionError|assert len(new_ids) == 1 and not set(new_ids) & set(old_ids), (
Issue-Key: ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer|_until#65|AssertionError|raise AssertionError(f"{label}: not reached in {cap:.0f}s, last read {value!r}")
Issue-Key: ec2__elasticbeanstalk.removed-instance-type-instance-is-replaced-by-a-listed-type|_until#23|Timeout|time.sleep(pause)
Issue-Key: ec2__elasticbeanstalk.security-groups-change-is-applied-to-the-environment-instance|_until#23|Timeout|time.sleep(pause)
Issue-Key: ec2__elasticbeanstalk.terminated-environment-keeps-its-application-for-a-new-environment|run#31|AssertionError|assert refused == (
Issue-Key: ec2__elasticbeanstalk.terminated-environment-releases-its-elastic-ip-and-instance|run#37|AssertionError|assert public_ip, f"the running instance has no public address: {instance.get('NetworkInterfaces')!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ec2__elasticbeanstalk — 10 causes: environment instances are never replaced, the environment's load balancer has no ENIs, instances carry no stack-id tag or public address, and the terminated-environment refusal is misworded

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
Ten net-new root causes in the Elastic Beanstalk-on-EC2 environment lifecycle. Each is grounded in its own failing behavioral check; a fixer must close all ten before submitting.

Cause 1 of 10: a Dockerrun source bundle's files never land in the guest.
AWS: a deployed application version's bundle contents are unpacked into /var/app/current on the environment's instance, readable from the guest once the environment is Ready.
Emulator: the check is killed at its 60 s budget without reaching a verdict, so the bundle contents are never observable in the guest.
Why: a client deploying a Docker application cannot establish that the deployment delivered anything.
Fix: the environment deployment path that materialises an application version onto the instance (its guest filesystem state).
Traces: ec2__elasticbeanstalk.dockerrun-bundle-files-land-in-app-current

Cause 2 of 10: enabling tag propagation does not replace the environment's instance.
AWS: Smithy — UpdateEnvironment takes OptionSettings (ConfigurationOptionSettingsList). Turning on the launch-configuration/launch-template tag-propagation option is a replacing change: the environment's existing instance is terminated and a new, tagged instance takes its place, so the instance id after the update differs from the one before.
Emulator: after the update the environment still lists the same instance id, failing `assert second_id != first_id, "the instance was kept, but the change requires a replacement"`.
Why: a client that reads the new instance's tags to confirm propagation reads the old untagged instance and concludes the option had no effect.
Fix: UpdateEnvironment's option-change classification and the environment's instance state — a replacing option must drive a terminate-and-relaunch, not an in-place no-op. Related open issue 20261111T111216Z-cloudformation-elasticbeanstalk-2-net-new-causes-elastic-beanstalk-in-place.md covers in-place-vs-replacing updates on the CloudFormation path and does not carry this check.
Traces: ec2__elasticbeanstalk.enabling-tag-propagation-replaces-the-instance-with-a-tagged-one

Cause 3 of 10: the environment's Auto Scaling group never replaces a terminated instance.
AWS: an environment's instance is a member of its Auto Scaling group; terminating it out of band drops the group below desired capacity and the group launches a replacement, which the environment then lists in place of the terminated id.
Emulator: the environment keeps listing only the terminated instance id and never a replacement, failing with "the environment listing a replacement instance: not reached in 5s, last read ['i-...']" (the id is this run's; the requirement is that the listed id changes to a live instance).
Why: a client relying on Beanstalk self-healing sees an environment that permanently reports a dead instance.
Fix: the environment's Auto Scaling group reconciliation (desired-capacity enforcement) and the DescribeEnvironmentResources instance projection.
Traces: ec2__elasticbeanstalk.environment-auto-scaling-group-replaces-terminated-instance

Cause 4 of 10: environment instances carry no valid aws:cloudformation:stack-id tag.
AWS: an environment is provisioned through a CloudFormation stack, and every instance it launches carries the system tag aws:cloudformation:stack-id whose value is that stack's ARN in the caller's account and the environment's Region (arn:aws:cloudformation:<region>:<account>:stack/<stack-name>/<stack-id>).
Emulator: the instance's aws:cloudformation:stack-id tag does not match that ARN form for this account and Region, failing `assert stack_arn.fullmatch(seen.get("aws:cloudformation:stack-id", ""))`.
Why: tooling that joins an instance back to the stack and environment that created it (cost allocation, drift, inventory) cannot resolve the stack from the instance.
Fix: the environment-provisioning code that stamps system tags onto launched instances.
Traces: ec2__elasticbeanstalk.environment-instances-carry-the-stack-that-launched-them

Cause 5 of 10: an immutable update launches no replacement instance.
AWS: an immutable update builds a temporary Auto Scaling group, launches the new instance there, and moves it into the environment's group, so after the update the environment lists exactly one instance and it is not one of the pre-update ids.
Emulator: after the update the environment lists one instance and it is the pre-update id — "after the update the environment lists 1 instances, 1 of them from before the update".
Why: a client using immutable updates for safe rollout gets an unchanged fleet while the API reports the update as applied.
Fix: UpdateEnvironment's immutable update strategy and the environment's instance state.
Traces: ec2__elasticbeanstalk.immutable-update-launches-replacement-from-temporary-group

Cause 6 of 10: a load-balanced environment's balancer has no network interfaces in the VPC.
AWS: a load-balanced environment provisions an internal load balancer that owns at least one elastic network interface in the environment's VPC, which DescribeNetworkInterfaces returns.
Emulator: that lookup stays empty — "balancer interfaces in the VPC: not reached in 5s, last read []".
Why: a client cannot find the balancer's addresses, so nothing can be routed to or reached behind the environment's balancer.
Fix: the environment's load-balancer provisioning (its ENI state in EC2). Related open issue 20261217T011029Z-ec2-elasticbeanstalk-elbv2-3-net-new-causes-loadbalancerisshared.md covers shared-ALB options and does not carry this check.
Traces: ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer

Cause 7 of 10: removing an instance type from the environment's option set never replaces the running instance with a listed type.
AWS: narrowing the allowed instance types so the running instance's type is no longer listed makes the environment replace it with an instance of a still-listed type.
Emulator: the check is killed at its 60 s budget with no verdict, so no replacement is ever observed.
Why: a client that removes a type to drain it keeps running on it indefinitely.
Fix: UpdateEnvironment's instance-type option handling and the environment's instance replacement path.
Traces: ec2__elasticbeanstalk.removed-instance-type-instance-is-replaced-by-a-listed-type

Cause 8 of 10: a security-group change is never applied to the environment's instance.
AWS: changing the environment's security-group option updates the groups attached to the environment's instance, as EC2 reports them.
Emulator: the check is killed at its 60 s budget with no verdict, so the change is never seen on the instance.
Why: a client tightening or widening environment network access gets no enforcement, and no error telling it so.
Fix: UpdateEnvironment's security-group option handling and the instance's network-interface group state.
Traces: ec2__elasticbeanstalk.security-groups-change-is-applied-to-the-environment-instance

Cause 9 of 10: the refusal for updating a terminated environment uses the wrong wording.
AWS: recorded behavior only for the text (Smithy declares only InsufficientPrivilegesException and TooManyBucketsException on UpdateEnvironment). UpdateEnvironment naming an environment that is terminated/absent answers HTTP 400 with code InvalidParameterValue and the message "No Environment found for EnvironmentName = '<name>'." — fixed text around one variable, the EnvironmentName taken from the request; the account id does not appear.
Emulator: answers the right code with "Environment not found with Name: <name> in account '<account>'" — different fixed text, and it adds the account id, which AWS's message for this class does not carry.
Why: a client or operator matching AWS's sentence for a missing environment never matches, and the message leaks an account id into an error class that has none.
Fix: the UpdateEnvironment handler's environment-lookup refusal construction. Open issue 20261217T001832Z-elasticbeanstalk-environment-not-found-is-reported-with-the-wrong.md reports the same wording family under service 'elasticbeanstalk' and does not carry this check.
Traces: ec2__elasticbeanstalk.terminated-environment-keeps-its-application-for-a-new-environment

Cause 10 of 10: the environment's running instance has no public address.
AWS: a single-instance environment in a public subnet launches an instance whose primary network interface carries an Association with a public IP (and the environment's elastic IP is released when the environment is terminated), so DescribeInstances reports a public address for the running instance.
Emulator: the running instance's NetworkInterfaces list carries no Association and no public address at all — only the private address — failing `assert public_ip`.
Why: a client cannot reach the environment's instance from outside the VPC, and nothing can verify the address is released on termination.
Fix: the environment-provisioning path that requests a public address / elastic IP for the instance, and the EC2 network-interface Association state it should produce.
Traces: ec2__elasticbeanstalk.terminated-environment-releases-its-elastic-ip-and-instance

## Evidence
Cause 1 — expected: bundle files readable under /var/app/current; actual: "Check timed out after 60.0s".
Cause 2 — expected: a new instance id after enabling tag propagation; actual: AssertionError: the instance was kept, but the change requires a replacement.
Cause 3 — expected: the environment lists a replacement instance; actual: AssertionError: the environment listing a replacement instance: not reached in 5s, last read ['i-0270e2ae62d28ac26'] (the terminated id).
Cause 4 — expected: aws:cloudformation:stack-id == arn:aws:cloudformation:<region>:<account>:stack/<name>/<id>; actual: AssertionError: the instance's stack-id tag is not that stack's ARN in this account and region.
Cause 5 — expected: exactly one instance, none of them pre-update; actual: AssertionError: after the update the environment lists 1 instances, 1 of them from before the update.
Cause 6 — expected: at least one balancer ENI in the VPC; actual: AssertionError: balancer interfaces in the VPC: not reached in 5s, last read [].
Cause 7 — expected: instance replaced by a still-listed type; actual: "Check timed out after 60.0s".
Cause 8 — expected: the new security groups on the instance; actual: "Check timed out after 60.0s".
Cause 9 — expected: ('InvalidParameterValue', "No Environment found for EnvironmentName = '<name>'."); actual: ('InvalidParameterValue', "Environment not found with Name: <name> in account '000000000000'").
Cause 10 — expected: a public address on the instance's primary ENI; actual: NetworkInterfaces carries only PrivateIpAddress 10.61.4.4 with no Association member at all.

## Steps to Reproduce
1. CreateApplication and CreateEnvironment on a single-instance solution stack; wait for Ready.
2. DescribeEnvironmentResources / DescribeInstances for the environment's instance; read its tags (expect aws:cloudformation:stack-id to be the stack ARN) and its NetworkInterfaces (expect a public Association) — causes 4 and 10.
3. UpdateEnvironment turning on the launch tag-propagation option and re-read the instance id — cause 2.
4. TerminateInstances on the environment's instance and poll the environment's instance list for a replacement — cause 3.
5. UpdateEnvironment with an immutable update strategy and compare the instance ids before and after — cause 5.
6. Create a load-balanced environment and DescribeNetworkInterfaces in its VPC for the balancer's ENIs — cause 6.
7. UpdateEnvironment narrowing the InstanceTypes option, and separately changing the SecurityGroups option, and poll the instance for the change — causes 7 and 8.
8. Deploy a Dockerrun source bundle and read /var/app/current in the guest — cause 1.
9. TerminateEnvironment, then UpdateEnvironment on that environment name and read the error code and message — cause 9.
