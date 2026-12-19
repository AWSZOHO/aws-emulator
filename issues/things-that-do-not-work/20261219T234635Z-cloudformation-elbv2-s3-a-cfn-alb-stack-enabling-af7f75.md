Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: c3f89ab2af24a779d60c15604d0a9b94aa264fee

# cloudformation__elbv2__s3: a CFN ALB stack enabling access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal StackStatus, so the ELB refusal and the rollback are never graded

> _Note: this issue was identified against the code base at commit `c3f89ab2af24a779d60c15604d0a9b94aa264fee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One root cause.

Cause 1 of 1: a CreateStack whose AWS::ElasticLoadBalancingV2::LoadBalancer sets LoadBalancerAttributes access_logs.s3.enabled=true against a bucket carrying no ELB log-delivery grant never reaches any terminal StackStatus, so neither the resource-handler refusal nor the rollback is observable. Failing check id: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

AWS: Smithy (cloudformation): DescribeStacks returns Stack.StackStatus from the StackStatus enum, which contains the terminal values CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE and ROLLBACK_FAILED; DescribeStackEvents returns StackEvent.ResourceStatus and StackEvent.ResourceStatusReason. Smithy (elasticloadbalancingv2): ModifyLoadBalancerAttributes refuses an access-logs bucket the ELB log-delivery principal cannot write, and DescribeLoadBalancers raises LoadBalancerNotFoundException for a name that does not exist. On AWS the ungranted-bucket stack goes to ROLLBACK_COMPLETE; the Alb resource records exactly one CREATE_FAILED event whose ResourceStatusReason is the registry-handler envelope 'Resource handler returned message: "<service message>" (RequestToken: <token>, HandlerErrorCode: <code>)', where the fixed handler-error code is InvalidRequest and the quoted service message is ELBv2's fixed sentence 'Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' — the fixed text is everything but <bucket> (the request's access_logs.s3.bucket value), the request id and the attempt count, which are per-run values. The rolled-back load balancer must not exist afterwards: DescribeLoadBalancers(Names=[name]) answers LoadBalancerNotFound. The same template with an AWS::S3::BucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com on <bucket-arn>/AWSLogs/<account>/* reaches CREATE_COMPLETE and the three access_logs.s3 attributes round-trip through DescribeLoadBalancerAttributes.

Emulator: the replayed check is killed at its 60s budget with nothing graded — the replay report's only detail is "the check timed out: its process outlived its 60s budget and was killed". The stack never leaves its in-progress status, so no CREATE_FAILED event, no ResourceStatusReason, no ROLLBACK_COMPLETE and no LoadBalancerNotFound verdict is ever produced, and the granted-bucket control stack is never even submitted.

Why: a client that deploys an ALB with access logging and waits on DescribeStacks (which is what cfn deploy, the CLI waiters and every CI pipeline do) hangs instead of being told that the bucket policy is missing. A misconfiguration that AWS surfaces in seconds as a named handler error is indistinguishable from a healthy slow deploy, and the orphan-resource guarantee (no load balancer survives the rollback) cannot be relied on either.

Fix: the CloudFormation stack engine's resource-provisioning and rollback path for AWS::ElasticLoadBalancingV2::LoadBalancer — the handler must call through to the ELBv2 access-logs validation, record the refusal as one CREATE_FAILED event carrying the handler-error envelope and code, and drive the stack to ROLLBACK_COMPLETE — together with the ELBv2 attribute validation that checks the access_logs.s3.bucket policy for the log-delivery principal.

Note on related open issues: many open issues describe this same stall but none carries this check's replay key, so the report did not mark this check as covered — among them 20261219T205745Z-cloudformation-elbv2-s3-cloudformation-elbv2-an-alb-stack-whose-access-logs.md, 20261219T182856Z-cloudformation-elbv2-s3-a-stack-whose-alb-enables-75b572.md, 20261219T180601Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-60c8e5.md, 20261219T163149Z-cloudformation-elbv2-s3-stack-for-an-alb-with-access-logs-on.md, 20261219T151252Z-cloudformation-elbv2-s3-a-stack-whose-alb-enables.md, 20261218T172216Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-2e6e13.md, 20261218T122322Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling-09157d.md, 20261218T084720Z-cloudformation-elbv2-s3-the-alb-access-logs-without-cc36d4.md, 20261217T200726Z-cloudformation-elbv2-s3-a-cfn-alb-stack-enabling.md and 20261216T180822Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access.md. Whoever fixes this should close the matching ones with it.

Traces: behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Expected (AWS): DescribeStacks reports StackStatus ROLLBACK_COMPLETE for the ungranted-bucket stack; DescribeStackEvents holds exactly one CREATE_FAILED event for logical id 'Alb' whose ResourceStatusReason is 'Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — fixed text throughout except <bucket> (taken from the template's access_logs.s3.bucket), and the per-run request id, request token and attempt count; DescribeLoadBalancers(Names=[<alb name>]) then answers LoadBalancerNotFound with "Load balancers '[<alb name>]' not found"; and the same template carrying the log-delivery BucketPolicy reaches CREATE_COMPLETE with access_logs.s3.enabled='true', access_logs.s3.bucket=<bucket>, access_logs.s3.prefix='' reading back from DescribeLoadBalancerAttributes.

Actual (emulator): the check is killed at its 60s budget — replay detail: "the check timed out: its process outlived its 60s budget and was killed". The stack never reaches any of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED, so none of the above is evaluated: no CREATE_FAILED event or reason, no rollback, no LoadBalancerNotFound, and the positive-control stack is never created.

## Steps to Reproduce
1. cloudformation.CreateStack with a template holding: an AWS::S3::Bucket (LogsBucket), an AWS::EC2::SecurityGroup, and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer over two subnets whose LoadBalancerAttributes are access_logs.s3.enabled=true, access_logs.s3.bucket={Ref LogsBucket}, access_logs.s3.prefix='' — and NO AWS::S3::BucketPolicy granting logdelivery.elasticloadbalancing.amazonaws.com.
2. Poll cloudformation.DescribeStacks(StackName=...) for StackStatus to reach a terminal value. Observe it never does; the check is killed at its 60s budget.
3. (Unreached) assert StackStatus == ROLLBACK_COMPLETE, read DescribeStackEvents for the single CREATE_FAILED row on 'Alb' and compare its ResourceStatusReason to the handler envelope above, and assert elbv2.DescribeLoadBalancers(Names=[<alb name>]) answers LoadBalancerNotFound.
4. (Unreached) repeat with the LogsBucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com on ${LogsBucket.Arn}/AWSLogs/${AWS::AccountId}/* and DependsOn it; assert CREATE_COMPLETE and that the three access_logs.s3 attributes round-trip.
