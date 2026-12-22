Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
Issue-Key: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once|<lambda>#7|Timeout|lambda a=assoc: ec2.disassociate_route_table(AssociationId=a),
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: f0535ce8b0052b77db930e007edbd49fa3ca1d77

# ec2__s3__sqs__ssm: the two-worker/one-queue exactly-once scenario reaches no verdict — the SSM-driven guest work never settles inside the replay budget

> _Note: this issue was identified against the code base at commit `f0535ce8b0052b77db930e007edbd49fa3ca1d77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the EC2 + SSM + SQS + S3 scenario in which two instances drain one SQS queue and write each job's result to S3 exactly once never reaches ANY assertion — the check is killed at the harness's 60 s cap with "Check timed out after 60.0s".

AWS: Smithy (com.amazonaws.ssm#AmazonSSM): SendCommand takes InstanceIds (@length 0..50) and a required DocumentName (@pattern ^[a-zA-Z0-9_\-.:/]{3,128}$) and returns a Command; GetCommandInvocation returns Status (enum CommandInvocationStatus) plus ResponseCode, StandardOutputContent (@length 0..24000) and StandardErrorContent (@length 0..8000). Nothing in the model states the end-to-end timing, so for the scenario itself this is recorded behavior only: on AWS the whole chain settles — two t3.micro instances launched from the AMI named by the SSM public parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 register as managed nodes (DescribeInstanceInformation PingStatus becomes Online), each AWS-RunShellScript SendCommand invocation walks to a TERMINAL CommandInvocationStatus (Success / Failed / Cancelled / TimedOut), the two guests receive and delete the queue's messages, and every job's result object exists in the versioned result bucket with exactly one version.

Emulator: the replay produces no response at all for the scenario — verdict mismatch, detail "Check timed out after 60.0s". The run never gets past the provision → managed-node readiness → SendCommand → in-guest drain chain, so not one of the graded properties is ever observed: the in-flight count while a message is held, the other worker's empty long-poll, the ChangeMessageVisibility ReceiptHandleIsInvalid refusal (message "The input receipt handle is invalid.", which is fixed text with no variable part), the per-job result object or its S3 version count.

Why: a client that provisions EC2 hosts and drives work into them with SSM Run Command gets neither a terminal invocation status nor any in-guest side effect — the call simply never completes. Every workload of this shape (guest polls SQS, guest writes S3 with a conditional PutObject) hangs instead of succeeding or failing, so a consumer can neither observe at-least-once delivery nor rely on SQS visibility-timeout isolation between two competing workers.

Fix: the SSM SendCommand handler and its invocation lifecycle (the path that must carry an AWS-RunShellScript invocation to a terminal CommandInvocationStatus and surface its guest side effects), together with the EC2 instance / SSM managed-node readiness state that DescribeInstanceInformation reports Online from.

Note on existing issues: open issues 20261221T203256Z-ec2-s3-sqs-ssm-the-two-worker-one.md and 20261222T001752Z-ec2-s3-sqs-ssm-the-two-worker-one-0d382b.md report the same symptom but neither carries this check's replay key for this run (the suite did not mark the check OWNED), and 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md covers only the ResponseCode 127 guest-failure mode, not this stall.

Traces: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once (verdict: mismatch, "Check timed out after 60.0s").

## Evidence
Expected (AWS): both launched instances become SSM managed nodes with PingStatus Online; each SendCommand(AWS-RunShellScript) invocation reaches a terminal CommandInvocationStatus; while worker A holds the single message the queue reports ApproximateNumberOfMessages=0 and ApproximateNumberOfMessagesNotVisible=1 and worker B's long polls return nothing; ChangeMessageVisibility with a malformed receipt handle is refused with code ReceiptHandleIsInvalid and message "The input receipt handle is invalid."; after the release worker B receives the same MessageId; and the versioned result bucket holds exactly one version of each job's result key.
Actual (emulator): the check never produces any of those observations. The only output is the harness verdict "Check timed out after 60.0s" (verdict: mismatch) — the run is cut off before the first in-flight/invisible assertion, so no status, error code or object version is ever read back.

## Steps to Reproduce
1. Create a VPC (10.81.0.0/16) with an internet gateway, a public subnet (10.81.10.0/24), a route to 0.0.0.0/0 and a security group.
2. Create a versioned S3 bucket and PUT one input object per job (12 jobs), and create an SQS queue with VisibilityTimeout=90.
3. Resolve the AMI from the SSM public parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 and RunInstances two t3.micro hosts with an instance profile carrying AmazonSSMManagedInstanceCore.
4. Poll DescribeInstanceInformation until both instances report PingStatus Online.
5. SendMessage one job, then SendCommand(AWS-RunShellScript) on worker A to receive and hold it with a 900 s visibility timeout; read ApproximateNumberOfMessages / ApproximateNumberOfMessagesNotVisible and long-poll from worker B.
6. Call ChangeMessageVisibility with a malformed receipt handle, then release with the real handle, then enqueue the remaining jobs and SendCommand both workers to drain the queue and write one result object per job with If-None-Match: *.
7. List object versions for each result key. On AWS every step returns and each key has exactly one version; on the emulator the check never reaches step 5 and is killed at the 60 s harness budget.
