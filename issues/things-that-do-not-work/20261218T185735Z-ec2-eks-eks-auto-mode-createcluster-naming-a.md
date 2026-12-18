Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2__eks — EKS auto-mode CreateCluster naming a nonexistent node role never answers: the check outlives its 60s budget

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an EKS auto-mode CreateCluster whose computeConfig.nodeRoleArn names an IAM role that does not exist does not get an answer; the check's process outlives its 60s budget and is killed.

AWS: recorded behavior only — AWS validates the auto-mode node role up front and refuses the CreateCluster with a client error (HTTP 400) naming the missing role, promptly. The recording completes well inside the check's budget.
Emulator: the request never resolves. The replay reports "the check timed out: its process outlived its 60s budget and was killed" — no status, no error code, no error message is produced at all. Because nothing is answered, this is not a message or code divergence; it is a hang (or an unbounded wait) on the auto-mode node-role path.
Why: a client calling CreateCluster with a bad node role blocks instead of receiving the refusal, so it cannot retry or report; any caller with a timeout shorter than the hang sees a transport failure rather than an AWS error.
Fix: the EKS CreateCluster handler's auto-mode compute-config path — validate computeConfig.nodeRoleArn against the IAM role store and answer the refusal, rather than waiting on a role that will never appear. Also bound any poll/await on that path.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite report, section '### ec2__eks':
#### [mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (from the recording): CreateCluster with an auto-mode computeConfig.nodeRoleArn naming a role that does not exist is refused with a 400 client error naming the missing role, within a few seconds.
Actual: no response at all within 60s; the check process was killed.

## Steps to Reproduce
Boot the emulator and replay check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected: it creates a VPC and subnets in EC2, then calls EKS CreateCluster in auto mode with computeConfig.nodeRoleArn pointing at an IAM role ARN that was never created, and expects a ClientError. The call does not return within the check's 60s budget.
