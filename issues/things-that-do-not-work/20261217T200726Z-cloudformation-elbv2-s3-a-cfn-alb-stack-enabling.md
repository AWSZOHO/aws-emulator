Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: c8aa0afeccbacfb0689e52a807c29fe35abb127d

# cloudformation__elbv2__s3: a CFN ALB stack enabling access_logs.s3 onto an ungranted bucket never reaches a terminal StackStatus, so its rollback is never observable

> _Note: this issue was identified against the code base at commit `c8aa0afeccbacfb0689e52a807c29fe35abb127d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access_logs.s3 onto a bucket carrying no ELB log-delivery grant never settles — DescribeStacks keeps reporting a non-terminal StackStatus until the check's process budget expires, so neither the expected ROLLBACK_COMPLETE, nor the Alb resource's CREATE_FAILED reason, nor the absence of the load balancer afterwards is ever observable. Failing check id: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

AWS: Smithy (com.amazonaws.cloudformation) — StackStatus is a closed enum whose terminal members include CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE and ROLLBACK_FAILED; every CreateStack converges to one of them. For this template AWS fails the Alb resource and rolls the stack back to ROLLBACK_COMPLETE, and the resource's CREATE_FAILED ResourceStatusReason is the registry-handler form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)`, whose fixed message text is "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" with HandlerErrorCode InvalidRequest — the bucket name, request id and attempt count are the only variable parts, taken from the request and the run. Afterwards DescribeLoadBalancers(Names=[<name>]) is refused LoadBalancerNotFound. The control template, identical but with the log-delivery bucket policy, reaches CREATE_COMPLETE and the three access_logs.s3 attributes round-trip. Terminal convergence itself is recorded behavior only beyond the enum.

Emulator: the check's process outlived its 60 s budget and was killed — the replay reports exactly "the check timed out: its process outlived its 60s budget and was killed". The check polls DescribeStacks every 5 s for any member of {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, GONE} and never saw one, so no assertion in the check body ran: the stack stays in an in-progress status indefinitely. Hypothesis: the stack's resource provisioning (the ALB with access-logs attributes) neither completes nor fails, so the stack machine never transitions to a terminal state and never starts a rollback.

Why: every CloudFormation client — the CLI's `deploy`/`wait stack-create-complete`, CDK, and any SDK waiter — polls DescribeStacks for a terminal StackStatus. A stack that stays in progress forever hangs that client instead of surfacing the deployment failure, and the whole refusal contract behind it (the ELB access-log grant check, the resource's CREATE_FAILED reason and the rollback that leaves no load balancer behind) is unreachable.

Fix: the CloudFormation stack-execution state machine behind CreateStack/DescribeStacks — driving each resource to a settled outcome, failing the AWS::ElasticLoadBalancingV2::LoadBalancer resource when access_logs.s3 names a bucket without the logdelivery.elasticloadbalancing.amazonaws.com PutObject grant, recording that resource's CREATE_FAILED ResourceStatusReason in the registry-handler form, and rolling the stack back to ROLLBACK_COMPLETE.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack (timed out at its 60 s budget, no assertion reached). The open issue 20261217T190323Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access-81afef.md reports a similar non-settling stack for this scenario but does not carry this check's replay key, so this failure is filed here and that issue is named rather than assumed to cover it.

## Evidence
Expected (AWS): DescribeStacks reaches ROLLBACK_COMPLETE for the no-grant stack; DescribeStackEvents holds exactly one CREATE_FAILED row for the Alb resource whose ResourceStatusReason is `Resource handler returned message: "Access Denied for bucket: <bucket>-logs. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`; DescribeLoadBalancers(Names=[<name>]) is refused LoadBalancerNotFound with message "Load balancers '[<name>]' not found"; the control stack (same template plus the log-delivery bucket policy) reaches CREATE_COMPLETE and reads back access_logs.s3.enabled=true, access_logs.s3.bucket=<bucket>, access_logs.s3.prefix="".
Actual (emulator): "Error: the check timed out: its process outlived its 60s budget and was killed" — DescribeStacks never returned any terminal StackStatus while polled every 5 s, so none of the above assertions executed.

## Steps to Reproduce
1. CreateStack with a template containing: an AWS::S3::Bucket (no bucket policy), an AWS::EC2::SecurityGroup, and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer across two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true, access_logs.s3.bucket=<that bucket>, access_logs.s3.prefix="".
2. Poll DescribeStacks(StackName=<stack>) for a terminal StackStatus.
Observed: the status never becomes terminal; the polling process is killed when the check budget expires. Expected: ROLLBACK_COMPLETE, a single Alb CREATE_FAILED event carrying the ElasticLoadBalancingV2 'Access Denied for bucket: <bucket>. Please check S3bucket permission' handler message with HandlerErrorCode InvalidRequest, and no load balancer left behind.
3. Repeat with an AWS::S3::BucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com on <bucket>/AWSLogs/<account>/* (Alb DependsOn it): expected CREATE_COMPLETE with the access_logs attributes round-tripping.
