Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 668dde9a00e3f4b2ac14850aa48707ec3f68d0ce

# cloudformation__elbv2__s3: a CFN ALB stack enabling access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal StackStatus, so the rollback is never graded

> _Note: this issue was identified against the code base at commit `668dde9a00e3f4b2ac14850aa48707ec3f68d0ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack for a stack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access_logs.s3 onto an ungranted bucket never settles into a terminal StackStatus, so neither the expected rollback nor the positive control is ever observed. Failing check: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

AWS: ElasticLoadBalancingV2 validates an access-log destination at the moment the attributes are applied: it writes a test object under AWSLogs/<account-id>/, and when the bucket policy carries no s3:PutObject grant for the service principal logdelivery.elasticloadbalancing.amazonaws.com it refuses with HTTP 400. Recorded behavior only for the sentence, which the check pins: the fixed text is "Access Denied for bucket: " + the bucket name taken from the request's access_logs.s3.bucket attribute + ". Please check S3bucket permission". CloudFormation surfaces that refusal on the load balancer's logical resource as a CREATE_FAILED event whose ResourceStatusReason is Resource handler returned message: "<that message> (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <request id>)" (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest) — the request id, the attempt count and the request token are per-run values, the rest is fixed text — and the stack then reaches the terminal status ROLLBACK_COMPLETE, leaving no load balancer behind (DescribeLoadBalancers by that Name is refused with LoadBalancerNotFound). The identical template with the grant present reaches CREATE_COMPLETE and DescribeLoadBalancerAttributes round-trips access_logs.s3.enabled=true, access_logs.s3.bucket and access_logs.s3.prefix.

Emulator: DescribeStacks for the created stack never reports any of CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or ROLLBACK_FAILED. The check's 5-second status poll never satisfies its terminal-status predicate and the process is killed at its 60 s budget, so nothing is graded: the Alb resource's CREATE_FAILED reason and HandlerErrorCode, the absence of the load balancer after rollback, and the positive control's CREATE_COMPLETE plus the round-trip of the three access_logs.s3 attributes all reach no verdict.

Why: a client that creates a stack and waits for it to settle (every CLI/CDK deploy, every waiter) blocks forever; the refusal that should have rolled the stack back is never reported, so a template with an unauthorized access-log bucket looks neither created nor failed.

Fix: the cloudformation CreateStack handler/stack state machine (resources must drive the stack to a terminal status, and a failed resource must drive rollback), together with the elbv2 access-log destination validation that must refuse the attribute application and surface the handler error to CloudFormation.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack. Related open issues 20261218T122322Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-09157d.md and 20261218T084720Z-cloudformation-elbv2-s3-the-alb-access-logs-without-cc36d4.md describe the same symptom but do not carry this check's replay key, so the check remains ungated.

## Evidence
Expected (AWS): DescribeStacks reaches ROLLBACK_COMPLETE; the Alb resource has exactly one CREATE_FAILED event whose reason parses to message 'Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' with HandlerErrorCode 'InvalidRequest'; DescribeLoadBalancers(Names=[<name>]) is refused with LoadBalancerNotFound; the granted control stack reaches CREATE_COMPLETE and its access_logs.s3.{enabled,bucket,prefix} attributes read back as declared.

Actual (emulator): "Error: the check timed out: its process outlived its 60s budget and was killed" — `_wait_stack` polls DescribeStacks every 5 s for CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED/DELETE_* and never sees one, so the first assertion is never reached.

## Steps to Reproduce
1. CreateStack with a template containing: an AWS::S3::Bucket (no bucket policy), an AWS::EC2::SecurityGroup, and an AWS::ElasticLoadBalancingV2::LoadBalancer (internet-facing, 2 subnets) whose LoadBalancerAttributes set access_logs.s3.enabled=true, access_logs.s3.bucket=<that bucket> and access_logs.s3.prefix="".
2. Poll DescribeStacks for the stack's StackStatus: it never reaches CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or ROLLBACK_FAILED.
3. Expected instead: ROLLBACK_COMPLETE, with the load balancer resource CREATE_FAILED carrying the ElasticLoadBalancingV2 'Access Denied for bucket: <bucket>. Please check S3bucket permission' handler message and HandlerErrorCode InvalidRequest, and no load balancer created.
