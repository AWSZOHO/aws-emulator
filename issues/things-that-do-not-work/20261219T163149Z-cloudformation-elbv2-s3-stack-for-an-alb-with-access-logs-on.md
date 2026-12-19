Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: b7acb9dd088de1e02ab1ca2d1ae9e2fa76d5ec81

# Stack for an ALB with access logs on an ungranted bucket never reaches a terminal status (check killed at its budget)

> _Note: this issue was identified against the code base at commit `b7acb9dd088de1e02ab1ca2d1ae9e2fa76d5ec81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack that declares an AWS::ElasticLoadBalancingV2::LoadBalancer with access_logs.s3.enabled=true against a bucket whose policy carries no log-delivery grant never settles to a terminal stack status, so the create/rollback sequence never converges.

AWS: Smithy for cloudformation models DescribeStacks returning Stacks[].StackStatus, and ValidationError once the stack record is gone; the failure wording itself is recorded behavior only. On AWS this stack cannot create: the load balancer resource fails because the bucket grants nothing to the log-delivery principal logdelivery.elasticloadbalancing.amazonaws.com, the stack's resource-status reason reads the fixed template 'Resource handler returned message: "<the service's message>" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — the quoted message and HandlerErrorCode InvalidRequest are fixed text, the request token is a per-run value — and the stack settles at ROLLBACK_COMPLETE. After the rollback DescribeLoadBalancers on the rolled-back name raises LoadBalancerNotFound with the message "Load balancers '[<name>]' not found", where <name> is the name from the request. The same template over a bucket that does carry the grant settles at CREATE_COMPLETE and the load balancer reads back access_logs.s3.enabled=true, access_logs.s3.bucket=<the stack's bucket> and access_logs.s3.prefix="".

Emulator: the check's process outlived the suite's 60 s budget and was killed (verdict mismatch, detail "the check timed out: its process outlived its 60s budget and was killed"). Every wait in the check is a DescribeStacks poll every 5 s for one of CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED or the stack being gone, so being killed means no stack in the scenario ever reported any of those statuses: the emulator leaves the stack in a non-terminal in-progress status instead of failing the load-balancer resource and rolling back (or, for the control template, instead of completing). Hypothesis: the AWS::ElasticLoadBalancingV2::LoadBalancer resource handler for a stack that enables access logs has no terminal outcome for the missing-bucket-grant case, so the stack's state machine stalls.

Why: a client that creates such a stack and waits on it — the console, the CLI's `cloudformation wait`, or any CI step — hangs instead of being told the deployment failed and rolled back, and never learns the real cause (the missing log-delivery grant on the bucket). The negative control that AWS answers in seconds is unobservable.

Fix: the cloudformation stack state machine and the AWS::ElasticLoadBalancingV2::LoadBalancer resource handler it drives — the handler must return a terminal failure (resource CREATE_FAILED carrying the handler message and HandlerErrorCode InvalidRequest, stack ROLLBACK_COMPLETE) when access_logs.s3.enabled is set on a bucket with no log-delivery grant, and the stack must reach a terminal status in both the failing and the granted-bucket control path.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack. The open issue 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md covers a different ALB access-log check and the suite does not mark this check as owned by it.

## Evidence
Expected (AWS): DescribeStacks reports the failing stack ROLLBACK_COMPLETE, the Alb resource's status reason matches 'Resource handler returned message: "..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)', DescribeLoadBalancers(Names=[<rolled-back name>]) raises LoadBalancerNotFound "Load balancers '[<name>]' not found", and the granted-bucket control stack reaches CREATE_COMPLETE with access_logs.s3.enabled=true / access_logs.s3.bucket=<bucket> / access_logs.s3.prefix="".
Actual (emulator): no terminal stack status is ever reported; the check process outlived its 60 s budget and was killed while polling DescribeStacks (suite verdict: [mismatch] ... "the check timed out: its process outlived its 60s budget and was killed").

## Steps to Reproduce
1. CreateStack with a template holding an S3 bucket with NO bucket policy granting logdelivery.elasticloadbalancing.amazonaws.com, plus an AWS::ElasticLoadBalancingV2::LoadBalancer whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to that bucket.
2. Poll DescribeStacks for a terminal StackStatus (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED / DELETE_COMPLETE / DELETE_FAILED).
3. Observe the stack never leaves its in-progress status, so the poll never ends; on AWS it settles at ROLLBACK_COMPLETE with the Alb resource's InvalidRequest handler failure.
4. Repeat with the same template plus the bucket policy grant and observe the control stack likewise never reaches CREATE_COMPLETE.
