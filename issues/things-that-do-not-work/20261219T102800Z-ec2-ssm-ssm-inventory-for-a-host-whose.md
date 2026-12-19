Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached
Issue-Key: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached|run#21|Timeout|_call_with_retry(lambda: ec2.stop_instances(InstanceIds=[starved]))
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ec2__ssm: SSM inventory for a host whose instance-profile role lacks the SSM core policy never settles

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInventory

## Description
Cause 1 of 1: the SSM inventory membership flow keyed on the instance profile's attached policy never reaches a terminal state.
AWS: recorded behavior only. An EC2 instance whose instance-profile role does not carry the SSM core managed policy never appears in SSM inventory; attaching that policy makes the host register and appear, and both the absence and the later appearance are readable within the check's budget.
Emulator: the check is killed at its 60 s budget with no verdict ("Check timed out after 60.0s"), so neither the omission nor the post-attach appearance is ever observed.
Why: a client cannot establish that SSM managed-node membership follows the instance profile's permissions at all — a host that should be invisible and a host that should appear are indistinguishable from a flow that never answers.
Fix: the managed-node registration path that gates inventory membership on the instance profile's attached policies, and the inventory/DescribeInstanceInformation projection it feeds.
Traces: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached

## Evidence
Expected: the instance is absent from SSM inventory while its profile role lacks the SSM core policy, and present after the policy is attached, both observed inside the check's budget.
Actual: "Error: Check timed out after 60.0s" — no inventory state was ever observed.

## Steps to Reproduce
1. Create an IAM role and instance profile with no SSM core managed policy attached, and launch an EC2 instance with that profile.
2. Poll SSM inventory / DescribeInstanceInformation for the instance — it should be absent.
3. Attach the SSM core managed policy to the role and poll again — the instance should appear.
4. Observe that the flow never settles and the check is killed at 60 s.
