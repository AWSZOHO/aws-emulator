Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 2a950cab0060a1eea6fbc7aea4eb7c6fe24ae9a7

# cloudformation__elbv2__s3: the stack enabling ALB access logs to a bucket with no log-delivery grant never reaches a terminal status, so the rollback is never graded

> _Note: this issue was identified against the code base at commit `2a950cab0060a1eea6fbc7aea4eb7c6fe24ae9a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause (re-observed): a CloudFormation stack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access_logs.s3 onto an ungranted bucket never reaches a terminal stack status, so the whole rollback scenario is killed at the harness's 60 s process cap with nothing graded.

Cause 1 of 1: neither the failing stack nor its positive control settles.

AWS: CreateStack for an internet-facing ALB whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to a bucket carrying no s3:PutObject grant for logdelivery.elasticloadbalancing.amazonaws.com fails the Alb resource and the stack reaches ROLLBACK_COMPLETE. The Alb resource's failure reason is the handler wrapper 'Resource handler returned message: "<message>" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' whose inner message is ElasticLoadBalancingV2's fixed refusal 'Access Denied for bucket: <bucket-name>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)' — fixed text apart from the bucket name taken from the request and the per-run request id/attempt count. No load balancer survives, so DescribeLoadBalancers(Names=[<name>]) is refused LoadBalancerNotFound "Load balancers '[<name>]' not found". The same template with the log-delivery bucket policy present reaches CREATE_COMPLETE and its access_logs.s3.enabled / .bucket / .prefix attributes round-trip. Recorded behavior only for the settling latency; the Smithy model states no timing.

Emulator: no stack status transition becomes observable. The check waits up to 600 s per stack, but the runner kills the process at its 60 s cap before describe_stacks reports any terminal status, so the ROLLBACK_COMPLETE verdict, the handler failure reason, the LoadBalancerNotFound refusal and the positive control's attribute round-trip are all left ungraded.

Why: a client deploying an ALB through CloudFormation cannot observe either outcome — success or the access-log permission failure — so neither the refusal contract nor the rollback guarantee can be relied on; a deployment pipeline polling DescribeStacks hangs.

Fix: the CloudFormation stack-provisioning progression for AWS::ElasticLoadBalancingV2::LoadBalancer resources (the resource handler's create path and the stack state machine that drives CREATE_FAILED -> ROLLBACK_IN_PROGRESS -> ROLLBACK_COMPLETE), plus the ELBv2 access-log bucket-permission pre-check that must produce the InvalidRequest handler error.

Already-open issues naming the same scenario but not bound to this check's replay key: 20261217T035410Z-cloudformation-elbv2-s3-cloudformation-an-alb-stack-that-enables-access-logs.md, 20261216T180822Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access.md, 20261216T164201Z-cloudformation-elbv2-s3-the-alb-access-logs-without.md and 20261117T120522Z-cloudformation-elbv2-s3-the-stack-that-enables-alb.md. None carried this replay key, so the failure resurfaced unowned in this sweep; a fixer should close it together with those.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack (service heading `cloudformation__elbv2__s3`).

Actual: 'the check timed out: its process outlived its 60s budget and was killed'. describe_stacks never reported any of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED for either stack.

Expected (recording):
- ungranted-bucket stack status == 'ROLLBACK_COMPLETE';
- the Alb resource's status reason parses to ('Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest');
- DescribeLoadBalancers(Names=[<alb-name>]) raises LoadBalancerNotFound "Load balancers '[<alb-name>]' not found";
- the granted-bucket control stack status == 'CREATE_COMPLETE' with access_logs.s3.enabled='true', access_logs.s3.bucket=<bucket>, access_logs.s3.prefix=''.

The check's own stack waits are budgeted at 600 s, so the 60 s kill means no status transition was served at all, not that one assertion disagreed.

## Steps to Reproduce
1. CreateStack from a template containing an AWS::S3::Bucket and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer across two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to that bucket, with NO AWS::S3::BucketPolicy granting s3:PutObject on 'arn:aws:s3:::<bucket>/AWSLogs/<account>/*' to logdelivery.elasticloadbalancing.amazonaws.com.
2. Poll DescribeStacks for a terminal status. Observe that none arrives.
3. Expected: ROLLBACK_COMPLETE, with the Alb resource's StatusReason carrying HandlerErrorCode InvalidRequest and the ElasticLoadBalancingV2 'Access Denied for bucket: <bucket>. Please check S3bucket permission' message, and no load balancer created.
4. Repeat with the bucket policy present: expected CREATE_COMPLETE and the three access_logs.s3 attributes readable through DescribeLoadBalancerAttributes.
