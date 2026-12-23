Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
Issue-Key: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once|<lambda>#7|Timeout|lambda: ec2.delete_security_group(GroupId=s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: e29980aa3e921eacf4066b26c47e69265400bc71

# ec2__s3__sqs__ssm: the two-worker/one-queue exactly-once partition scenario reaches no verdict — the whole flow is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `e29980aa3e921eacf4066b26c47e69265400bc71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the scenario that stands up two EC2 workers polling a single SQS queue and writing each job's result to a versioned S3 bucket never completes. The check is killed at its 60 s budget before any of its assertions run, so the emulator produces no answer at all for SQS visibility-timeout partitioning across two concurrent consumers, for exactly-once result writing (observed through S3 object versions), or for the two modelled refusals the scenario drives (ReceiveMessage/ChangeMessageVisibility with a bogus receipt handle -> "The input receipt handle is invalid.", and the S3 conditional write -> "At least one of the pre-conditions you specified did not hold").

AWS: recorded behavior only for the end-to-end timing — against real AWS this whole estate (VPC + IGW + subnet + route table + security group, a versioned tagged bucket seeded with 12 4 KiB inputs, a queue with VisibilityTimeout=90, an instance role, and two t3.micro AL2023 instances driven by SSM Run Command) builds, runs and tears down inside the check's budget and reaches its assertions. The per-operation requirements it then checks are AWS's documented visibility-timeout semantics (a message held in flight by one consumer is invisible to the other until its visibility timeout elapses or it is released) and the two refusal messages quoted above.

Emulator: the check reports `Error: Check timed out after 60.0s`. No assertion ran and no response was compared, so the divergence is that the flow never settles within the budget rather than any single wrong field. The guest-driven steps are reached through ssm SendCommand on the two instances, so the stall is in the build-and-settle path (instance reaching a managed/ping state, or the Run Command invocation never leaving its pending status) rather than in SQS itself; three sibling checks in this same service group that drive guest work the same way are already filed separately.

Why: a client that provisions two instances and drives them with Run Command gets no completion — every bounded poll in the scenario spins until the caller's own deadline. Nothing in the SQS visibility-timeout contract, the exactly-once S3 result history, or the two refusal wordings above is verified in this emulator, so a regression in any of them would go unnoticed.

Fix: the SSM Run Command invocation lifecycle and the EC2 instance-settle path that it depends on — an invocation must reach a terminal status (Success/Failed/TimedOut/Cancelled) for a guest script, and a freshly launched instance with AmazonSSMManagedInstanceCore must become a managed node, promptly enough for an end-to-end scenario to finish.

Traces: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once.

## Evidence
Expected: the check runs to completion and asserts (a) every one of the 12 jobs has exactly one S3 object version for its result key, (b) a message held in flight under VisibilityTimeout=900 is not returned to the second worker until released, (c) a ReceiveMessage/visibility call with the handle "sim2real-not-a-receipt-handle" is refused with "The input receipt handle is invalid.", and (d) the conditional S3 write is refused with "At least one of the pre-conditions you specified did not hold".

Actual: `Error: Check timed out after 60.0s` — the check is killed during _build/_assert_partition; zero assertions executed, no verdict on any of (a)-(d).

## Steps to Reproduce
1. Create a VPC (10.81.0.0/16) with an internet gateway, a public subnet (10.81.10.0/24) with a default route, and a worker security group.
2. Create a versioned, tagged bucket and put 12 x 4096-byte input objects into it; create a queue with VisibilityTimeout=90; create an instance role carrying AmazonSSMManagedInstanceCore plus the bucket and queue grants.
3. Resolve /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 from SSM and RunInstances with MinCount=MaxCount=2, that instance profile and IMDSv2 required.
4. Wait for both instances to become SSM-managed and drive the worker script on each with SendCommand, then poll for a terminal invocation status.
5. Observe the flow never settles: the scenario consumes its entire 60 s budget and is killed before the visibility-timeout partition and exactly-once assertions are reached.
