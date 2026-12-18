Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 1121c74f901901d4ba4682c73dd70e3a91fbfa72

# cloudformation__elbv2__s3: a stack enabling ALB access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal StackStatus, so the rollback and its Access-Denied reason are never graded

> _Note: this issue was identified against the code base at commit `1121c74f901901d4ba4682c73dd70e3a91fbfa72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose `AWS::ElasticLoadBalancingV2::LoadBalancer` declares `access_logs.s3.enabled=true` against a bucket that carries no log-delivery grant never settles. The replayed check `cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack` is killed at its 60s budget ('its process outlived its 60s budget and was killed') having graded nothing.

AWS: enabling S3 access logs is validated against the bucket policy at the time the attribute is set. Smithy (elasticloadbalancing-v10): `ModifyLoadBalancerAttributes` declares `InvalidConfigurationRequestException` (errorKind client, httpError 400, awsQueryError code `InvalidConfigurationRequest`); recorded behavior shows the refusal message `Access Denied for bucket: <bucket-name>. Please check S3bucket permission` — fixed text apart from `<bucket-name>`, which is the bucket named by `access_logs.s3.bucket` in the request. CloudFormation wraps that refusal into the resource's CREATE_FAILED `ResourceStatusReason`: `Resource handler returned message: "Access Denied for bucket: <bucket-name>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)` — exactly one CREATE_FAILED row for that logical id, with `HandlerErrorCode: InvalidRequest`; the Request ID, attempt count and RequestToken are per-run values. The stack then reaches `ROLLBACK_COMPLETE` and no load balancer survives: `DescribeLoadBalancers(Names=[<name>])` is refused with `LoadBalancerNotFound` and message `Load balancers '[<name>]' not found`. The same template with the `logdelivery.elasticloadbalancing.amazonaws.com` s3:PutObject grant present reaches `CREATE_COMPLETE` and the three access_logs attributes round-trip from DescribeLoadBalancerAttributes.

Emulator: nothing is graded. The replay ends with 'the check timed out: its process outlived its 60s budget and was killed' — DescribeStacks never reports a terminal status for the ungranted stack (the check polls for CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED/DELETE_* and sees none), so the Access-Denied CREATE_FAILED reason, the ROLLBACK_COMPLETE verdict, the LoadBalancerNotFound refusal and the granted-bucket positive control are all unreachable.

Why: a client that relies on CloudFormation to refuse an access-log configuration its bucket does not permit sees a stack that neither completes nor rolls back. CreateStack appears to hang forever, the load balancer's existence after the failure is unknowable, and no automation can distinguish a mis-granted log bucket from a slow deploy.

Fix: the CloudFormation stack engine's progression to a terminal status plus the rollback path for the `AWS::ElasticLoadBalancingV2::LoadBalancer` resource handler, and the ELBv2 access-log validation that must refuse `access_logs.s3.enabled=true` onto an ungranted bucket with `InvalidConfigurationRequest` (HTTP 400) so the handler has a failure to report.

Related open issues that do NOT cover this check (none carries its replay key): 20261216T164201Z-cloudformation-elbv2-s3-the-alb-access-logs-without.md, 20261216T180822Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access.md, 20261217T061836Z-cloudformation-elbv2-s3-the-stack-enabling-alb-access.md, 20261217T123328Z-cloudformation-elbv2-s3-an-alb-access-logs-stack-that-must-roll.md, 20261217T171635Z-cloudformation-elbv2-s3-a-cloudformation-alb-stack-whose-loadbalancerattributes-enable-access.md, 20261217T190323Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access-81afef.md, 20261217T200726Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling.md, 20261117T120522Z-cloudformation-elbv2-s3-the-stack-that-enables-alb.md (ROLLBACK_FAILED instead of ROLLBACK_COMPLETE) and 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md (owner-only grant accepted). This failure is the same scenario those describe; if one of them is fixed, re-replaying this check confirms it.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Expected (AWS): CreateStack (LogsBucket with no policy + ALB with access_logs.s3.enabled=true/access_logs.s3.bucket=<LogsBucket>/prefix "") -> DescribeStacks StackStatus ROLLBACK_COMPLETE; exactly one CREATE_FAILED event for logical id 'Alb' whose reason is 'Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'; DescribeLoadBalancers(Names=[<alb-name>]) refused with code LoadBalancerNotFound, message "Load balancers '[<alb-name>]' not found"; the same template WITH the logdelivery.elasticloadbalancing.amazonaws.com s3:PutObject grant -> CREATE_COMPLETE with access_logs.s3.enabled='true', access_logs.s3.bucket=<bucket>, access_logs.s3.prefix='' read back.

Actual (emulator): no status is ever terminal. Suite report under '### cloudformation__elbv2__s3': '[mismatch] cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack / Error: the check timed out: its process outlived its 60s budget and was killed'. No CREATE_FAILED reason, no ROLLBACK_COMPLETE, no LoadBalancerNotFound refusal and no positive-control attributes were obtained.

## Steps to Reproduce
1. CreateStack with: an S3 bucket (LogsBucket) and NO bucket policy, plus an internet-facing application load balancer in two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true, access_logs.s3.bucket={Ref LogsBucket}, access_logs.s3.prefix=''.
2. Poll DescribeStacks until StackStatus is terminal: expect ROLLBACK_COMPLETE.
3. DescribeStackEvents: expect exactly one CREATE_FAILED row for logical id 'Alb' with reason 'Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'.
4. DescribeLoadBalancers(Names=[<alb name>]): expect LoadBalancerNotFound / "Load balancers '[<name>]' not found".
5. Repeat step 1 with an added AWS::S3::BucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com on arn:aws:s3:::<bucket>/AWSLogs/<account>/* and DependsOn that policy: expect CREATE_COMPLETE and the three access_logs attributes to round-trip.
Observed: step 2 never terminates; the check process is killed at the 60s budget with nothing graded.
