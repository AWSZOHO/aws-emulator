Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: f9201f07f3df4aba01c58b062be52c4a80c4200d

# cloudformation__elbv2__s3: a CFN stack whose ALB enables access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal StackStatus, so the refusal and rollback are never observable

> _Note: this issue was identified against the code base at commit `f9201f07f3df4aba01c58b062be52c4a80c4200d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, grounded in the single failing behavioral check in this replay that the report marks neither ALREADY FILED nor OWNED. Several open issues describe a similar symptom (20261220T045021Z-cloudformation-elbv2-s3-an-alb-stack-whose-access.md, 20261219T205745Z-cloudformation-elbv2-s3-cloudformation-elbv2-an-alb-stack-whose-access-logs.md, 20261217T011029Z-cloudformation-elbv2-s3-a-stack-enabling-alb-access-2c3c57.md, 20261117T120522Z-cloudformation-elbv2-s3-the-stack-that-enables-alb.md); none of them is reported as owning this check's replay key, so it is filed here with that key attached.

Cause 1 of 1: a stack that creates an S3 bucket WITHOUT a policy granting the ELB log-delivery principal and an AWS::ElasticLoadBalancingV2::LoadBalancer of type application whose LoadBalancerAttributes set access_logs.s3.enabled=true / access_logs.s3.bucket=<that bucket> never reaches a terminal stack status, so a bounded DescribeStacks poll never ends and the check is killed at its budget.
  AWS: Smithy (elasticloadbalancingv2) models ModifyLoadBalancerAttributes / CreateLoadBalancer with error InvalidConfigurationRequest; the recording the check replays shows ELBv2 refusing to enable access logging to a bucket whose policy does not allow logdelivery.elasticloadbalancing.amazonaws.com to s3:PutObject, with HTTP 400 and the message 'Access Denied for bucket: <bucket-name>. Please check S3bucket permission' — fixed text 'Access Denied for bucket: ' and ' . Please check S3bucket permission', with the bucket name taken from the request. CloudFormation surfaces that refusal on the Alb resource as a CREATE_FAILED event whose ResourceStatusReason has CloudFormation's handler-failure form 'Resource handler returned message: "<message> (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)' — the parenthetical service/status/request-id and the RequestToken are per-run values filling that template — and the stack then settles into the terminal status ROLLBACK_COMPLETE, creating no load balancer (DescribeLoadBalancers(Names=[<name>]) then raises LoadBalancerNotFound with message "Load balancers '[<name>]' not found"). Every CloudFormation create ends in a terminal status; a stack that stays in progress indefinitely is not an AWS outcome. Recorded behavior only for the settlement timing itself.
  Emulator: the stack never leaves its in-progress status — the check's DescribeStacks poll over the terminal set {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED} never returns and the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. Sibling cloudformation/elbv2/s3 deploy checks in this same suite settle well inside the same budget, so this is the provisioning path hanging rather than a blanket budget shortfall; neither the CREATE_FAILED reason nor the ROLLBACK_COMPLETE status nor the LoadBalancerNotFound follow-up is ever reachable.
  Why: a client using the universal create-stack-and-wait pattern (CloudFormation waiters, CDK/CLI deploys) hangs forever instead of being told, in one terminal status plus one handler reason, that the load balancer could not be provisioned because the log bucket lacks the delivery grant. A misconfiguration AWS reports in seconds becomes an indefinite wait, and the rollback guarantee (no load balancer left behind) can never be checked.
  Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer provisioning path and the stack state machine that consumes its outcome — the access-logs bucket-policy validation must be evaluated during resource creation, its failure reported as a resource-level CREATE_FAILED carrying the handler-failure reason, and the stack driven to the terminal ROLLBACK_COMPLETE with the load balancer removed.
  Traces: behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack [mismatch], replayed against the emulator.

Sequence: CreateStack with (a) an AWS::S3::Bucket with no bucket policy, and (b) an internet-facing application AWS::ElasticLoadBalancingV2::LoadBalancer whose LoadBalancerAttributes are access_logs.s3.enabled=true, access_logs.s3.bucket=<Ref LogsBucket>, access_logs.s3.prefix=""; then poll DescribeStacks until the StackStatus is terminal; then DescribeStackEvents for the Alb resource's CREATE_FAILED reason; then DescribeLoadBalancers(Names=[<alb-name>]).
  Expected (AWS, recorded): StackStatus becomes ROLLBACK_COMPLETE; the Alb resource's single CREATE_FAILED ResourceStatusReason is 'Resource handler returned message: "Access Denied for bucket: <bucket-name>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'; DescribeLoadBalancers(Names=[<alb-name>]) then fails with code LoadBalancerNotFound and message "Load balancers '[<alb-name>]' not found". Fixed text is everything but <bucket-name>/<alb-name> (from the request), and <id>/<n>/<uuid> (per-run values).
  Actual (emulator): no terminal StackStatus is ever reached — 'Error: the check timed out: its process outlived its 60s budget and was killed' while in the DescribeStacks poll. No CREATE_FAILED reason, no rollback, no LoadBalancerNotFound verdict.

The bucket name, ALB name, stack name, request ids and timings are per-run values; the requirement is that the stack settles into a terminal failure/rollback status carrying the resource's refusal reason.

## Steps to Reproduce
1. Create a VPC with two subnets in different AZs.
2. CreateStack with a template containing: an AWS::S3::Bucket (no AWS::S3::BucketPolicy granting logdelivery.elasticloadbalancing.amazonaws.com s3:PutObject on arn:aws:s3:::<bucket>/AWSLogs/<account>/*), and an AWS::ElasticLoadBalancingV2::LoadBalancer of Type=application, Scheme=internet-facing on those subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true, access_logs.s3.bucket=<Ref of the bucket>, access_logs.s3.prefix="".
3. Poll DescribeStacks(StackName=<stack>) for a terminal StackStatus. AWS reaches ROLLBACK_COMPLETE; the emulator never leaves the in-progress state (observed: the check process is killed at its 60 s budget).
4. DescribeStackEvents(StackName=<stack>) — AWS shows one CREATE_FAILED event for the load balancer whose reason is 'Resource handler returned message: "Access Denied for bucket: <bucket>. Please check S3bucket permission (...)" (RequestToken: ..., HandlerErrorCode: InvalidRequest)'.
5. DescribeLoadBalancers(Names=[<alb-name>]) — AWS raises LoadBalancerNotFound, "Load balancers '[<alb-name>]' not found".
6. Deploy the same template WITH the bucket policy granting the log-delivery principal (Alb DependsOn the policy): AWS reaches CREATE_COMPLETE and the three access_logs.s3 attributes round-trip through DescribeLoadBalancerAttributes.
7. Re-replay behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack to confirm the fix.
