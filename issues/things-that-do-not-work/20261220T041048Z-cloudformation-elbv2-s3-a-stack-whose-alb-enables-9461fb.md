Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: c54e363b2fb2475b0fa57baaf1a617000c66c1ac

# cloudformation__elbv2__s3: a stack whose ALB enables access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal StackStatus, so the refusal and the rollback are never observed

> _Note: this issue was identified against the code base at commit `c54e363b2fb2475b0fa57baaf1a617000c66c1ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new behavioral root cause, grounded in the single non-owned failing check of the cloudformation__elbv2__s3 group of the simparity-behavioral-aws-v1 replay (cloudformation__elbv2__s3 1/5 passed).

Cause 1 of 1: CreateStack is accepted for a template whose AWS::ElasticLoadBalancingV2::LoadBalancer sets LoadBalancerAttributes access_logs.s3.enabled=true against a bucket carrying no ELB log-delivery grant, and the stack then never reaches any terminal StackStatus — neither CREATE_COMPLETE nor a rollback — so the whole scenario reaches no verdict and the check is killed at its budget.

AWS: recorded behavior. CreateStack returns a StackId, the load balancer resource fails because the destination bucket's policy does not grant the ELB log-delivery principal (logdelivery.elasticloadbalancing.amazonaws.com) the write, the resource is reported CREATE_FAILED with a resource-handler failure reason of the form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <Code>)` — the quoted wrapper and the RequestToken/HandlerErrorCode key names are fixed text, while the message, the token and the code come from the handler and the request — and the stack settles at ROLLBACK_COMPLETE leaving no load balancer behind. The same template WITH the bucket-policy grant present settles at CREATE_COMPLETE and the access_logs.s3 attributes round-trip through DescribeLoadBalancerAttributes. The check's terminal set is {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED} plus the stack being gone (DescribeStacks answering ValidationError).

Emulator: DescribeStacks never reports any of those statuses for the grant-less stack. The replay verdict is "Error: the check timed out: its process outlived its 60s budget and was killed" — the process is killed while still polling a non-terminal stack. The CREATE_FAILED reason, its HandlerErrorCode, the ROLLBACK_COMPLETE settle and the follow-on assertion that no load balancer was left behind are therefore never produced, and the granted-bucket control arm is never reached either.

Why: a client deploying an ALB with access logging cannot distinguish a misconfigured bucket grant from a stuck deployment. CreateStack answers successfully and then the stack hangs indefinitely: there is no failure reason to read, no rollback guarantee that no orphaned load balancer remains, and no way to drive the stack to a terminal state in order to delete and retry it.

Fix: the CloudFormation provisioning path for AWS::ElasticLoadBalancingV2::LoadBalancer attributes — the access_logs.s3 destination-grant check must fail the resource with a resource-handler failure reason and drive the stack through rollback to a terminal status, and every stack create must reach a terminal StackStatus rather than remaining in progress forever.

Related open issues describe the same family but were NOT reported as owning this check's replay key in this report (a timed-out check yields no replay key, so the report cannot mark it owned): 20261219T234635Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-af7f75.md, 20261219T205745Z-cloudformation-elbv2-s3-cloudformation-elbv2-an-alb-stack-whose-access-logs.md, 20261219T182856Z-cloudformation-elbv2-s3-a-stack-whose-alb-enables-75b572.md, 20261219T180601Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-60c8e5.md, 20261219T163149Z-cloudformation-elbv2-s3-stack-for-an-alb-with-access-logs-on.md, 20261219T151252Z-cloudformation-elbv2-s3-a-stack-whose-alb-enables.md, 20261219T150033Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-e7d967.md, 20261218T172216Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-2e6e13.md, 20261218T122322Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-09157d.md, 20261217T035410Z-cloudformation-elbv2-s3-cloudformation-an-alb-stack-that-enables-access-logs.md. This cause is one and the same as those; closing it should close them.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; cloudformation__elbv2__s3 1/5 passed, 4 failed (the other three are OWNED by already-filed issues).

[mismatch] cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): DescribeStacks on the grant-less stack reaches a terminal status in the set {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED} — in the recording a rolled-back one — with exactly one CREATE_FAILED event for the load balancer whose ResourceStatusReason matches `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <Code>)`, and no load balancer is left in place; the same template with the logdelivery.elasticloadbalancing.amazonaws.com grant present settles CREATE_COMPLETE and its access_logs.s3 attributes read back through DescribeLoadBalancerAttributes.

Actual (emulator): no terminal StackStatus is ever reported. The check is killed while still polling DescribeStacks, so no CREATE_FAILED event, no handler message, no HandlerErrorCode, no rollback and no "no load balancer remains" assertion were ever evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an S3 bucket WITHOUT any bucket-policy grant to the ELB log-delivery principal logdelivery.elasticloadbalancing.amazonaws.com.
3. CreateStack with a template containing an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer across two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to that bucket.
4. Poll DescribeStacks for a terminal StackStatus: none is ever reached. On AWS the stack settles at ROLLBACK_COMPLETE and DescribeStackEvents carries one CREATE_FAILED row for the load balancer with a `Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)` reason.
5. Repeat with the bucket-policy grant present: AWS settles CREATE_COMPLETE and DescribeLoadBalancerAttributes round-trips access_logs.s3.enabled/bucket.
6. Re-replay the check id listed in trace_ids.
