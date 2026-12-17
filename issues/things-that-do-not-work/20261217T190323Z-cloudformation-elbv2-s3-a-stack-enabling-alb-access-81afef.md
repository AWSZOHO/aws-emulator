Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 5d6a6de3dd493d4e3b11015817ea1243ecf19ccc

# cloudformation__elbv2__s3: a stack enabling ALB access logs to a bucket with no log-delivery grant never reaches a terminal StackStatus, so the rollback and its handler failure reason are never graded

> _Note: this issue was identified against the code base at commit `5d6a6de3dd493d4e3b11015817ea1243ecf19ccc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, grounded in the single failing behavioral check listed under `### cloudformation__elbv2__s3`. (The suite did not mark this check OWNED or ALREADY FILED. Open issues `20261217T061836Z-cloudformation-elbv2-s3-the-stack-enabling-alb-access.md` and `20261216T180822Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access.md` describe a similar symptom for the same scenario and carry no replay key for this check; they are named here so the work can be reconciled rather than duplicated.)

Cause 1 of 1: a CreateStack whose `AWS::ElasticLoadBalancingV2::LoadBalancer` enables `access_logs.s3.enabled=true` onto a bucket carrying no ELB log-delivery grant never reaches any terminal `StackStatus`, so neither the rollback nor the resource handler's failure reason is ever observable.

AWS: Smithy: `CloudFormation#StackStatus` enum — the terminal values a create can settle in are CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE and ROLLBACK_FAILED. AWS creates the load balancer only after ELB verifies it may write to the named access-log bucket; with no `logdelivery.elasticloadbalancing.amazonaws.com` s3:PutObject grant that verification fails, the Alb resource goes CREATE_FAILED and the stack settles at ROLLBACK_COMPLETE, leaving no load balancer. Recorded behavior: the Alb resource's single CREATE_FAILED `ResourceStatusReason` is a resource-handler failure of the fixed form `Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` — the quoted sentence, the service name, the status code and `HandlerErrorCode: InvalidRequest` are fixed text; the bucket name, request id, request token and attempt count are values from the request and the run. DescribeLoadBalancers for the rolled-back name then answers `LoadBalancerNotFound` with `Load balancers '[<name>]' not found`.

Emulator: the check's process is killed by the harness: `Error: the check timed out: its process outlived its 60s budget and was killed`. The scenario's only blocking step is polling DescribeStacks for a terminal StackStatus (5 s interval), so the emulator leaves the stack in a non-terminal status; the ROLLBACK_COMPLETE verdict, the Alb handler failure reason and the LoadBalancerNotFound read-back are never reached. This is not a runner fault: no tool, DNS or TLS step and no live-account value is involved.

Why: a client (console, CLI `deploy`, CDK, any CreateStack + waiter) blocks forever on a stack that AWS fails fast and rolls back. The refusal is invisible: the operator sees neither the rollback nor the "Access Denied for bucket" diagnosis that tells them to add the log-delivery bucket policy, and the stack cannot be deleted and retried.

Fix: the CloudFormation stack-progression state machine (create → resource failure → ROLLBACK_IN_PROGRESS → ROLLBACK_COMPLETE) in the cloudformation service crate, plus the `AWS::ElasticLoadBalancingV2::LoadBalancer` resource handler's access-log bucket-permission check, which must fail the resource with the InvalidRequest handler error rather than leave it pending.

Traces: failing check `cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack` (verdict: mismatch; detail: the check timed out at its 60s budget).

## Evidence
Expected: DescribeStacks on the stack reports a terminal StackStatus of ROLLBACK_COMPLETE; DescribeStackEvents holds exactly one CREATE_FAILED row for logical id `Alb` whose ResourceStatusReason is the resource-handler form `Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)`; DescribeLoadBalancers(Names=[<name>]) answers LoadBalancerNotFound with `Load balancers '[<name>]' not found`.

Actual: none of these are reached. The suite reports, verbatim: `Error: the check timed out: its process outlived its 60s budget and was killed`. The stack never leaves a non-terminal StackStatus, so no rollback, no handler failure reason and no load-balancer absence can be read back.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::S3::Bucket (no bucket policy), a security group, and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer across two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to that bucket.
2. Poll DescribeStacks for a terminal StackStatus.
3. Observe the stack never settles; the behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack is killed at its 60s budget before it can assert ROLLBACK_COMPLETE, read the Alb CREATE_FAILED reason, or confirm the load balancer is absent.
