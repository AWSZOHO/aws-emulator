Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal
Issue-Key: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal|_drop_instance_profile#5|Timeout|iam.delete_instance_profile(InstanceProfileName=profile)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# ec2__ssm: the security-group source-group data-plane scenario reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
One root cause, grounded in one failing behavioural check listed under `### ec2__ssm`.

Cause 1 of 1: the in-guest scenario that proves a security-group source-group rule admits only group members — and that a non-member's connection is dropped as a timeout rather than refused — never completes, so none of that behaviour is observed.

AWS: recorded behavior only — the model says nothing about guest networking. The recording shows the whole flow settling inside the replay budget: SSM Run Command invocations on the member and non-member instances reach `Success`, the member's connection to the protected instance is admitted, and the non-member's connection hangs and ends as a connect timeout (no TCP RST, i.e. a silent drop, not a refusal). Those three observations are the contract under test.

Emulator: the check reaches no assertion at all — `Check timed out after 60.0s`. Nothing in the flow produced a command result or a connection outcome, so no status, error code or message can be quoted: the scenario stalls while provisioning the instances or while waiting for an SSM Run Command invocation to finish.

Why: a client that depends on security-group source-group semantics — membership admitting traffic, and a non-member being dropped silently rather than refused — cannot observe any of it. The distinction between a drop and a refusal is exactly what a client uses to tell a security-group deny from a closed port, and here neither outcome is ever produced; the caller simply blocks.

Fix: whichever handler in the SSM Run Command / EC2 guest data-plane path does not settle — identify it from the hang (the instance reaching a managed, command-executable state, or the Run Command invocation reaching a terminal status) and make it settle within a bounded time.

Traces: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal.

Related open issues that do NOT cover this check (named so a fixer does not close them twice): 20261219T195849Z-ec2-ssm-ec2-guest-data-plane-and-inventory.md and 20261222T143203Z-ec2-ssm-2-causes-a-run-command-script.md describe the same family of guest data-plane stalls, but the suite does not report this check as owned by either, so it is still outstanding.

## Evidence
Check ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal:

Expected (real AWS): inside the replay budget, (a) a guest in the source security group reaches the protected instance's port, (b) a guest outside that group does not, and (c) the outside guest's attempt ends as a connect timeout — a silent drop — rather than a connection-refused error.

Actual (emulator):
  Error: Check timed out after 60.0s

No command result and no connection outcome was produced: the check never reached an assertion, so neither the admit, the drop, nor the drop-vs-refusal distinction was graded.

## Steps to Reproduce
1. Create a VPC and subnet; create two security groups — a protected group holding an ingress rule whose source is a second (member) group, and the member group itself.
2. Launch three SSM-managed instances: the protected target in the protected group, a member instance in the member group, and a non-member instance in neither.
3. Wait for all three to be SSM-managed, then ssm SendCommand(DocumentName='AWS-RunShellScript') on the member to connect to the protected instance's port — expect success.
4. ssm SendCommand on the non-member to connect to the same port — expect the attempt to end as a connect timeout (silent drop), not as connection refused.
5. Observe that the flow never completes: the check is killed at the 60 s budget with no command results and no connection outcomes.
