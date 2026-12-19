Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 104391d5c4c18484ce57c8e8f6e760a6748d9595

# cloudformation__elbv2__s3: a stack whose ALB enables access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal StackStatus, so the refusal and its rollback reach no verdict

> _Note: this issue was identified against the code base at commit `104391d5c4c18484ce57c8e8f6e760a6748d9595`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose AWS::ElasticLoadBalancingV2::LoadBalancer declares LoadBalancerAttributes access_logs.s3.enabled=true against an AWS::S3::Bucket carrying no log-delivery bucket policy never settles — DescribeStacks keeps reporting an *_IN_PROGRESS StackStatus until the replay process is killed, so nothing downstream of the stack settling is ever observed.

AWS: CloudFormation drives every stack to a terminal StackStatus. Smithy: cloudformation#StackStatus is an enum whose terminal members are CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, UPDATE_COMPLETE, UPDATE_FAILED, UPDATE_ROLLBACK_COMPLETE, UPDATE_ROLLBACK_FAILED, IMPORT_COMPLETE, IMPORT_ROLLBACK_COMPLETE and IMPORT_ROLLBACK_FAILED; the *_IN_PROGRESS members are transient. For this template AWS refuses the load balancer at provisioning time and the stack reaches ROLLBACK_COMPLETE. The Alb resource's CREATE_FAILED ResourceStatusReason is the handler-wrapped form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`, whose fixed text is `Resource handler returned message: "` ... `" (RequestToken: ` ... `, HandlerErrorCode: ` ... `)` and whose variable parts are the inner service message, the request token and the handler error code. The inner message, as ELBv2 words it for an access-log bucket the log-delivery principal may not write to, is `Access Denied for bucket: <bucket-name>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)` — fixed text `Access Denied for bucket: `, `. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: `, `) (SDK Attempt Count: `, `)`; variable parts are the bucket name from the request, the service's request id and the attempt count. After the rollback no load balancer exists, so DescribeLoadBalancers(Names=[<name>]) is refused with error code LoadBalancerNotFound and message `Load balancers '[<name>]' not found` (fixed text `Load balancers '[`, `]' not found`; the variable part is the requested name). The same template with an AWS::S3::BucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com reaches CREATE_COMPLETE and the three declared access_logs.s3 attributes round-trip through DescribeLoadBalancerAttributes.

Emulator: the replayed check is killed at its 60s budget with no terminal stack status recorded — `Error: the check timed out: its process outlived its 60s budget and was killed`. The check polls DescribeStacks every 5s and never sees a status in the terminal set, so neither the refusal wording, nor the LoadBalancerNotFound refusal, nor the granted positive control is ever exercised. Against an emulator a stack of three resources (bucket, security group, load balancer) should settle in seconds, so the 60s expiry is evidence the stack state machine stops advancing rather than evidence of a slow runner.

Why: a client that creates a stack and waits for it — every CloudFormation SDK waiter, `aws cloudformation deploy`, CDK and the Serverless framework all do — blocks forever. The access-log misconfiguration is never surfaced as a resource failure, so a caller cannot distinguish "still working" from "will never finish", and the rollback that AWS guarantees (leaving no load balancer behind) never happens.

Fix: the CloudFormation stack engine's provisioning/rollback driver — the code that advances a stack from CREATE_IN_PROGRESS through resource provisioning to CREATE_COMPLETE or ROLLBACK_COMPLETE — for the AWS::ElasticLoadBalancingV2::LoadBalancer handler path, plus the ELBv2 CreateLoadBalancer/ModifyLoadBalancerAttributes validation that must refuse access_logs.s3.enabled against an unauthorized bucket so the rollback has something to report.

Related open issues describe the same symptom but do not carry this check's replay key: 20261219T151252Z-cloudformation-elbv2-s3-a-stack-whose-alb-enables.md, 20261219T163149Z-cloudformation-elbv2-s3-stack-for-an-alb-with-access-logs-on.md, 20261218T172216Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-2e6e13.md and 20261217T123328Z-cloudformation-elbv2-s3-an-alb-access-logs-stack-that-must-roll.md.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Expected (AWS): CreateStack for the no-grant template settles at StackStatus ROLLBACK_COMPLETE; DescribeStackEvents shows the Alb resource CREATE_FAILED with ResourceStatusReason `Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`; DescribeLoadBalancers(Names=[<name>]) then answers error code LoadBalancerNotFound with message `Load balancers '[<name>]' not found`; the granted twin reaches CREATE_COMPLETE and DescribeLoadBalancerAttributes returns access_logs.s3.enabled="true", access_logs.s3.bucket=<bucket> and access_logs.s3.prefix="".

Actual (emulator): no terminal StackStatus is ever returned. The replay reports `Error: the check timed out: its process outlived its 60s budget and was killed` while polling DescribeStacks every 5s, so none of the above assertions is reached — the stack is still in an *_IN_PROGRESS status when the process is killed.

## Steps to Reproduce
1. Boot the emulator and pick a VPC with at least two subnets in different AZs.
2. CreateStack with a template containing: an AWS::S3::Bucket (no bucket policy), an AWS::EC2::SecurityGroup, and an AWS::ElasticLoadBalancingV2::LoadBalancer of Type=application, Scheme=internet-facing over those two subnets, whose LoadBalancerAttributes set access_logs.s3.enabled=true, access_logs.s3.bucket={Ref bucket} and access_logs.s3.prefix="".
3. Poll DescribeStacks(StackName=<stack>) for StackStatus.
4. Observe the status never enters the terminal set (CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED/...); AWS reaches ROLLBACK_COMPLETE.
5. Replay check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack to confirm.
