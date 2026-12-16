Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudtrail__ec2.deploy-security-group-provisioned-from-cloudformation-address-not-the-callers cloudformation__cloudtrail__ec2.deploy-security-group-refused-by-ec2-is-audited-with-its-error-as-cloudformation
Issue-Key: cloudformation__cloudtrail__ec2.deploy-security-group-provisioned-from-cloudformation-address-not-the-callers|run#31|AssertionError|assert not _in_runner_egress(ctx, theirs["sourceIPAddress"]), (
Issue-Key: cloudformation__cloudtrail__ec2.deploy-security-group-refused-by-ec2-is-audited-with-its-error-as-cloudformation|run#36|AssertionError|assert who == (_INVOKER, _INVOKER), f"the refused call's source and invoker were {who!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ec2#AmazonEC2
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# Calls a CloudFormation stack makes on the caller's behalf are audited as the caller, not as cloudformation.amazonaws.com

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSecurityGroup

## Description
Cause 1 of 1: an EC2 call issued by stack provisioning is recorded with the client's own transport address and no service actor, so an audit consumer cannot distinguish it from a direct call.

AWS: when CloudFormation provisions a resource it calls the downstream service as a service principal. The CloudTrail record for that call carries sourceIPAddress "cloudformation.amazonaws.com" and userIdentity.invokedBy "cloudformation.amazonaws.com" — a fixed service-principal string, not an IP — while a direct SDK call from the same account carries the caller's IP and no invokedBy. This holds for the refused provisioning call too, which additionally carries the EC2 error (errorCode Client.InvalidVpcID.NotFound). Recorded behavior only; the Smithy model does not describe audit identity.

Emulator: both the served and the refused stack-provisioned CreateSecurityGroup records carry the caller's transport address (127.0.0.1) as sourceIPAddress and no invokedBy at all — (sourceIPAddress, invokedBy) = ('127.0.0.1', None), identical to the direct call's record.

Why: a client cannot tell service-initiated activity from user-initiated activity. Audit rules that key on invokedBy == cloudformation.amazonaws.com (or that exclude service traffic from "who touched this resource") never match, and every stack action is attributed to the human caller.

Fix: the CloudTrail record producer's identity/attribution for calls originating in stack provisioning — set sourceIPAddress and userIdentity.invokedBy to the provisioning service principal. Open issue 20261206T170307Z-cloudformation-cloudtrail-a-cloudformation-provisioned-resource-call-is.md reports the missing invokedBy on the SQS path; it does not cover these two EC2 checks or the sourceIPAddress half.

Traces: the two cloudformation__cloudtrail__ec2 checks in trace_ids.

## Evidence
Expected: (sourceIPAddress, userIdentity.invokedBy) == ('cloudformation.amazonaws.com', 'cloudformation.amazonaws.com') for the stack's call, distinct from the direct caller's address.
Actual: AssertionError "the stack's call came from the caller's address: {'direct': ('127.0.0.1', ...), 'stack': ('127.0.0.1', None, None, 'IAMUser')}" and "the refused call's source and invoker were ('127.0.0.1', None)".

## Steps to Reproduce
1. Deploy a stack containing an AWS::EC2::SecurityGroup (once valid, once naming a non-existent VpcId so EC2 refuses).
2. Also call ec2 CreateSecurityGroup directly from the same credentials.
3. Read both CreateSecurityGroup records from cloudtrail LookupEvents and compare sourceIPAddress and userIdentity.invokedBy.
