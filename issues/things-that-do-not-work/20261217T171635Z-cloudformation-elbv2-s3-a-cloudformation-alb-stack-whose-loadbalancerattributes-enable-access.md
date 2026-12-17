Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: d46682dab242f98eddde7ec051be6f9466c66675

# A CloudFormation ALB stack whose LoadBalancerAttributes enable access_logs.s3 onto an ungranted bucket never settles: CreateStack neither rolls back nor completes

> _Note: this issue was identified against the code base at commit `d46682dab242f98eddde7ec051be6f9466c66675`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack whose AWS::ElasticLoadBalancingV2::LoadBalancer declares access_logs.s3.enabled=true against an S3 bucket carrying no log-delivery grant never reaches a terminal stack status, so the caller is left polling forever.

AWS: CreateStack provisions the load balancer and applies its LoadBalancerAttributes. The attribute write is refused because the bucket grants nothing to the ELB log-delivery principal — Smithy: ModifyLoadBalancerAttributes error InvalidConfigurationRequestException (awsQueryError code InvalidConfigurationRequest, httpError 400). CloudFormation records the Alb resource CREATE_FAILED with the service's refusal as its ResourceStatusReason and HandlerErrorCode InvalidRequest, then rolls the stack back to the terminal status ROLLBACK_COMPLETE within seconds, and the load balancer does not exist: DescribeLoadBalancers(Names=[<name>]) then answers LoadBalancerNotFoundException (code LoadBalancerNotFound, httpError 400) with message "Load balancers '[<name>]' not found". In the recorded behavior the Alb row's reason is the fixed text "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" — the fixed parts are "Access Denied for bucket: ", "Please check S3bucket permission", "(Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: " and "(SDK Attempt Count: "; the variable parts are the bucket name taken from the request's access_logs.s3.bucket attribute, and the per-run request id and attempt count. The same template with the bucket policy granting s3:PutObject to the log-delivery service principal reaches CREATE_COMPLETE and the three access_logs attributes round-trip through DescribeLoadBalancerAttributes.

Emulator: the check never gets a terminal status out of the emulator at all. Its DescribeStacks poll on the ungranted-bucket stack never returns a status in the terminal set (neither ROLLBACK_COMPLETE nor CREATE_COMPLETE nor any *_FAILED), and the check is killed when its process budget expires: "Error: the check timed out: its process outlived its 60s budget and was killed". Sibling checks in this same service deploy comparable ALB + bucket stacks and settle well inside the same budget, so the budget is sufficient and the stack is stuck, not slow. Hypothesis: the Alb resource's provisioning either never applies the attributes or never transitions out of CREATE_IN_PROGRESS when the attribute write should fail, so no CREATE_FAILED event is emitted and no rollback is started.

Why: every client that deploys an ALB with access logging and waits on the stack (the CLI's `cloudformation wait`, CDK/SAM deploys, any DescribeStacks polling loop) hangs indefinitely instead of being told the deployment failed. A client that relies on AWS's behavior never learns the bucket policy is missing, never sees the Access Denied reason, and cannot distinguish a wedged stack from a slow one; the stack also can never be deleted cleanly because it has no terminal status.

Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer resource handler in the CloudFormation provisioner — it must validate/apply access_logs.s3 attributes through the ELBv2 attribute path, surface the refusal as a CREATE_FAILED resource event carrying the ELBv2 message and HandlerErrorCode InvalidRequest, and drive the stack to ROLLBACK_COMPLETE; the ELBv2 ModifyLoadBalancerAttributes validation (bucket log-delivery grant check) feeding it belongs with it.

Traces: behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack. This is NOT the already-open 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md, which records a different check reaching CREATE_COMPLETE (a wrong terminal status); here no terminal status is ever reached.

## Evidence
Expected (AWS): the ungranted-bucket stack settles at ROLLBACK_COMPLETE; the Alb resource row reads ResourceStatus CREATE_FAILED with reason "Access Denied for bucket: <bucket>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" and HandlerErrorCode InvalidRequest; DescribeLoadBalancers(Names=[<alb-name>]) then raises LoadBalancerNotFound / "Load balancers '[<alb-name>]' not found" (HTTP 400); the granted control stack reaches CREATE_COMPLETE with access_logs.s3.enabled=true, access_logs.s3.bucket=<bucket>, access_logs.s3.prefix="".

Actual (emulator): DescribeStacks never reports a terminal StackStatus for the ungranted-bucket stack; the check is killed by its runtime budget — "Error: the check timed out: its process outlived its 60s budget and was killed" — before any assertion could run. No CREATE_FAILED event and no rollback are observed.

## Steps to Reproduce
1. Create an S3 bucket and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer in one stack, with LoadBalancerAttributes access_logs.s3.enabled=true, access_logs.s3.bucket={Ref: LogsBucket}, access_logs.s3.prefix="", and NO AWS::S3::BucketPolicy granting s3:PutObject to the ELB log-delivery service principal.
2. Call CreateStack and poll DescribeStacks(StackName=<id>) every 2s for a terminal StackStatus.
3. Observe the emulator never returns a terminal status (AWS settles at ROLLBACK_COMPLETE within seconds, with the Alb row CREATE_FAILED / "Access Denied for bucket: ... Please check S3bucket permission ..." and HandlerErrorCode InvalidRequest).
4. Control: deploy the same template with the bucket policy present and DependsOn on it — AWS reaches CREATE_COMPLETE and DescribeLoadBalancerAttributes returns the three declared access_logs attributes.
