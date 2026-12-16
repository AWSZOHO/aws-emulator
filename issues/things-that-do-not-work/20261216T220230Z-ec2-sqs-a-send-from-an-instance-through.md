Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__sqs.instance-send-outside-sqs-endpoint-policy-rejected
Issue-Key: ec2__sqs.instance-send-outside-sqs-endpoint-policy-rejected|_until#39|AssertionError|raise AssertionError(f"{what}: last read {value!r} after {limit:.0f}s")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ec2__sqs: a send from an instance through an SQS interface endpoint never reaches the queue the endpoint policy allows

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage (through a VPC interface endpoint from an EC2 instance)

## Description
Cause 1 of 1: with an SQS interface VPC endpoint whose policy allows one queue and denies another, the allowed send never arrives.

AWS: recorded behaviour only. An in-guest job that sends to the allowed queue through the endpoint succeeds and its report appears on that queue, while a send to the queue outside the endpoint policy is refused and nothing reaches it. The positive leg is the control that proves the endpoint path works at all.

Emulator: the allowed queue stayed empty — the check polled for the instance's report for 28s and read `[]` — so the guest's send through the endpoint never landed, and the negative leg (nothing on the blocked queue) is vacuous.

Why: a client that routes SQS traffic through an interface endpoint (the standard private-subnet pattern) loses every message: the call appears to be made but the queue is never written, and an endpoint-policy test cannot distinguish 'correctly denied' from 'nothing works'.

Fix: the EC2 interface-endpoint data path for the SQS endpoint (endpoint DNS/routing and endpoint-policy evaluation) — an allowed send must reach the queue.

Traces: ec2__sqs.instance-send-outside-sqs-endpoint-policy-rejected.

## Evidence
Expected: the instance's report on the allowed queue, and nothing on the blocked queue.
Actual: AssertionError: the instance's report on the allowed queue: last read [] after 28s.

## Steps to Reproduce
1. Create two queues and an SQS interface VPC endpoint whose policy allows sends to one of them only.
2. Run an in-guest job on an instance in that VPC that sends to both queues and reports the outcome to the allowed queue.
3. Poll the allowed queue: nothing arrives.
