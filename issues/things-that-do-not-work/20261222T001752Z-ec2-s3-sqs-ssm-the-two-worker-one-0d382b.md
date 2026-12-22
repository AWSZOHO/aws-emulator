Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
Issue-Key: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once|_assert_vpc_gone#7|Timeout|still = ec2.describe_vpcs(VpcIds=[vpc])["Vpcs"]
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2__s3__sqs__ssm: the two-worker/one-queue exactly-once scenario never settles — the guest work driven by SSM never completes inside the replay budget

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the EC2 + SSM + SQS + S3 'two workers drain one queue, every job result written exactly once' scenario reaches no verdict at all — the check is killed at its 60s budget.

AWS: recorded behavior only (no single modelled member states this). On AWS the check's sequence completes: two instances launched from the AL2023 AMI named by the SSM public parameter register as managed nodes, SSM SendCommand with AWS-RunShellScript reaches each node and its invocation walks to a terminal CommandInvocationStatus (Success/Failed/Cancelled/TimedOut), the two workers receive and delete the queue's messages, and each job's result object is written to S3 exactly once with no duplicate and no gap.

Emulator: "Check timed out after 60.0s" — the scenario never reaches the stage where any partitioning of the queue's jobs between the two workers can be observed. Nothing in the deploy → managed-node readiness → SendCommand → in-guest drain chain settles, so the exactly-once property is never graded.

Why: a client that provisions instances and drives work through SSM Run Command gets no terminal invocation and no in-guest side effects; every workload of this shape (guest reads SQS, writes S3) hangs rather than succeeding or failing, and the at-least/at-most-once semantics a queue consumer depends on cannot be exercised at all.

Fix: the EC2 instance/SSM managed-node readiness path and the SSM SendCommand invocation execution that must carry AWS-RunShellScript to a terminal status with its guest side effects (service-com-amazonaws-ssm-amazonssm plus the EC2 guest runtime).

Traces: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once (verdict: mismatch, "Check timed out after 60.0s"). Open issue 20261221T203256Z-ec2-s3-sqs-ssm-the-two-worker-one.md reports the same symptom but does not carry this check's replay key, and 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md covers only the ResponseCode 127 failure mode, not this stall.

## Evidence
Expected (AWS): both instances become managed nodes, each SendCommand invocation reaches a terminal status, the two workers between them consume every queued job, and S3 holds exactly one result object per job.
Actual (emulator): "Check timed out after 60.0s" — the run is cut off before any result object or invocation status is read; no exactly-once assertion is ever evaluated.

## Steps to Reproduce
1. Create a VPC/subnet, resolve the AL2023 AMI from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 and launch two t3.micro instances with an instance profile carrying AmazonSSMManagedInstanceCore.
2. Create an SQS queue and enqueue the job messages, plus an S3 bucket for results.
3. Wait for both instances to appear as SSM managed nodes, then SendCommand(AWS-RunShellScript) on each to drain the queue and write one result object per job.
4. Poll the command invocations for a terminal status and list the bucket: on AWS every job has exactly one result object; on the emulator the run never reaches that point and is killed at the 60s budget.
