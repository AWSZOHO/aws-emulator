Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

# cloudformation__elbv2__s3: a CFN ALB stack enabling access_logs.s3 onto an ungranted bucket never reaches a terminal StackStatus, so its rollback and the handler's Access Denied reason are never graded

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access_logs.s3 onto a bucket with no ELB log-delivery grant never settles into any terminal StackStatus, so the whole scenario is killed at its per-check budget. Failing check id: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

AWS: recorded behavior only (neither the CloudFormation nor the ElasticLoadBalancingV2 model states this rule; the ELBv2 model carries no error shape for it, so the refusal surfaces only through the resource handler's reason). On real AWS, creating an internet-facing ALB whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to a bucket whose policy does NOT grant s3:PutObject to the service principal logdelivery.elasticloadbalancing.amazonaws.com fails the Alb resource, CloudFormation rolls the stack back, and DescribeStacks reports StackStatus ROLLBACK_COMPLETE. The Alb logical resource gets exactly one CREATE_FAILED stack event whose ResourceStatusReason is a resource-handler failure reason of the form:
  Resource handler returned message: "Access Denied for bucket: <bucket-name>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)
Its fixed text is "Access Denied for bucket: ", ". Please check S3bucket permission", the "(Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: ...)" and "(SDK Attempt Count: ...)" suffixes and HandlerErrorCode InvalidRequest; the bucket name is the one the template named, and the request id, attempt count and request token are per-run values. After the rollback the load balancer must not exist: DescribeLoadBalancers(Names=[<name>]) is refused with LoadBalancerNotFound and the message "Load balancers '[<name>]' not found". The same template with the log-delivery grant present (and the ALB DependsOn the bucket policy) reaches CREATE_COMPLETE and the three access_logs.s3 attributes round-trip through DescribeLoadBalancerAttributes.

Emulator: the replay never gets a verdict. The check process is killed when it outlives the 60 s budget ("the check timed out: its process outlived its 60s budget and was killed") while polling DescribeStacks for the stack to reach any of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED. No terminal StackStatus is ever reported, so neither the rollback, nor the Alb CREATE_FAILED reason and its HandlerErrorCode, nor the post-rollback LoadBalancerNotFound refusal, nor the positive control is exercised.

Why: a client that deploys an ALB with access logging — the ordinary way of turning on ELB access logs — can neither see the stack succeed nor see it fail. A misconfigured bucket grant, which on AWS is reported promptly as a rolled-back stack with a diagnosable handler message, is indistinguishable from a stack that is merely slow, so no deployment pipeline gated on stack status can proceed.

Fix: the CloudFormation stack state machine must drive a create whose resource handler fails to a terminal ROLLBACK_COMPLETE (with the per-resource CREATE_FAILED event and its handler reason), and the AWS::ElasticLoadBalancingV2::LoadBalancer resource handler / the ELBv2 access-log attribute validation must refuse a log bucket lacking the logdelivery.elasticloadbalancing.amazonaws.com s3:PutObject grant instead of hanging.

Several open issues describe the same symptom for this scenario — nearest are 20261218T013513Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access-34f168.md, 20261217T200726Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling.md and 20261218T084720Z-cloudformation-elbv2-s3-the-alb-access-logs-without-cc36d4.md — but the replay report marks this check as owned by none of them, so it is filed here with its own replay key.

## Evidence
Expected (AWS): DescribeStacks(StackName=<bad stack>) settles at StackStatus 'ROLLBACK_COMPLETE'; the Alb resource's single CREATE_FAILED ResourceStatusReason parses to message 'Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' with HandlerErrorCode 'InvalidRequest'; DescribeLoadBalancers(Names=[<alb-name>]) then raises LoadBalancerNotFound with message "Load balancers '[<alb-name>]' not found"; and the granted control stack reaches CREATE_COMPLETE with access_logs.s3.enabled='true', access_logs.s3.bucket=<bucket>, access_logs.s3.prefix=''.

Actual (emulator): the stack reports no terminal StackStatus at all within the budget; the check is killed — 'Error: the check timed out: its process outlived its 60s budget and was killed'. No CREATE_FAILED event, no handler reason, no rollback.

## Steps to Reproduce
1. CreateStack with a template containing: an AWS::S3::Bucket (LogsBucket, no bucket policy), an AWS::EC2::SecurityGroup, and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer over two subnets whose LoadBalancerAttributes are access_logs.s3.enabled=true, access_logs.s3.bucket={Ref LogsBucket}, access_logs.s3.prefix=''.
2. Poll DescribeStacks(StackName=...) for a status in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}. The emulator never reaches one; AWS reaches ROLLBACK_COMPLETE.
3. Read DescribeStackEvents and look for the Alb resource's CREATE_FAILED ResourceStatusReason (expected: the 'Access Denied for bucket: ... Please check S3bucket permission' handler message with HandlerErrorCode InvalidRequest).
4. Call DescribeLoadBalancers(Names=[<alb name>]) and expect LoadBalancerNotFound.
5. Repeat with the LogsBucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com on <LogsBucket.Arn>/AWSLogs/<account>/* and the ALB DependsOn it: expect CREATE_COMPLETE.
6. Replay check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack to confirm.
