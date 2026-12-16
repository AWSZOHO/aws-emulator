Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: de4ea70896ebb545f703251bcb214c8f5c376fe3

# cloudformation__elbv2__s3: the ALB access-logs-without-bucket-grant rollback check never settles — killed at its 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `de4ea70896ebb545f703251bcb214c8f5c376fe3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the stack that enables ALB access logs to a bucket with no log-delivery grant never reaches a terminal status, so the check is killed at its budget and the rollback it exists to grade is never observed.
AWS: recorded behavior only for the timing (no model states a latency). The behavior the check grades is: a stack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access_logs.s3.enabled against a bucket whose policy does not grant logdelivery.elasticloadbalancing.amazonaws.com fails the load balancer and rolls the stack back, and the failure event's ResourceStatusReason has the standard provisioned-resource shape 'Resource handler returned message: "<service message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)'. Against AWS the stack reaches a terminal status (CREATE_FAILED/ROLLBACK_COMPLETE) inside the check's 60 s budget.
Emulator: the check's process outlived its 60 s budget and was killed — no assertion was reached, so neither the rollback nor the handler reason was graded. Hypothesis: the stack never leaves CREATE_IN_PROGRESS (or the load-balancer resource never fails or completes), so the check's terminal-status poll spins until the budget expires.
Why: a caller deploying this ordinary mis-configuration gets neither a completed stack nor a failure — the stack hangs in a non-terminal status forever, so no client (CLI waiter, CDK, pipeline) can ever proceed, and the refusal that should tell the operator the bucket policy is missing is never produced.
Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer provisioning path in the cloudformation crate together with the elbv2 access-logs validation — the resource must reach a terminal outcome (failing with the service's message when the bucket grant is absent) so the stack settles.
Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

Relation to open issues: 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md owns a different access-logs check and 20261109T153103Z-cloudformation-elbv2-s3-cloudformation-rejects-aws-elasticloadbalancingv2-truststorerevocation.md covers TrustStoreRevocation; neither carries this check's replay key, so this non-settling stack is filed separately.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator; the check is not marked ALREADY FILED or OWNED.

[mismatch] cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack: "Error: the check timed out: its process outlived its 60s budget and was killed" — no assertion line, so no graded value diverged; the process was killed while waiting. The check's own constants show what it waits for: _TERMINAL = {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, GONE}, _LOG_DELIVERY_PRINCIPAL = "logdelivery.elasticloadbalancing.amazonaws.com", and _HANDLER_REASON = ^Resource handler returned message: "(?P<message>.*)" \\(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\\)$.

## Steps to Reproduce
CreateStack with an S3 bucket whose bucket policy does NOT grant logdelivery.elasticloadbalancing.amazonaws.com and an AWS::ElasticLoadBalancingV2::LoadBalancer carrying LoadBalancerAttributes access_logs.s3.enabled=true and access_logs.s3.bucket=<that bucket>; poll DescribeStacks for a terminal status. Expect the load balancer to fail and the stack to reach CREATE_FAILED/ROLLBACK_COMPLETE, with the failing event's ResourceStatusReason matching 'Resource handler returned message: "..." (RequestToken: <uuid>, HandlerErrorCode: <code>)'. Against the emulator the stack never reaches any terminal status within the 60 s budget.
