Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 2d9edd99488b9b61d45969787add6af80f49d799

# cloudformation__elbv2__s3: a stack whose ALB enables access_logs.s3 onto a bucket with no log-delivery grant never settles, so the ROLLBACK_COMPLETE and the Access-Denied handler reason are never reached

> _Note: this issue was identified against the code base at commit `2d9edd99488b9b61d45969787add6af80f49d799`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, filed for the service heading `cloudformation__elbv2__s3`. It is adjacent to, but not covered by, the open issue 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md (that one carries the sibling check deploy-alb-access-logs-tls-only-bucket-refuses-a-grant-to-a-non-elb-account); this check reaches no verdict at all.

=== Cause 1 of 1: the ALB access-logs stack never reaches a terminal stack status, so the whole check is killed before its first assertion ===
AWS: CreateStack of a template whose AWS::ElasticLoadBalancingV2::LoadBalancer sets the `access_logs.s3.enabled` / `access_logs.s3.bucket` LoadBalancerAttributes onto a bucket that carries no log-delivery grant is ACCEPTED, and the stack then settles: the load-balancer resource reaches CREATE_FAILED, the stack rolls back and reaches ROLLBACK_COMPLETE, no load balancer survives (DescribeLoadBalancers on the name is refused `LoadBalancerNotFound` with message `Load balancers '[<name>]' not found`), and the resource's CREATE_FAILED ResourceStatusReason is the registry-handler envelope whose message is `Access Denied for bucket: <bucket-name>. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)` with HandlerErrorCode `InvalidRequest`. The control template — the same stack with the bucket policy granting the ELB log-delivery principal — reaches CREATE_COMPLETE and the three access_logs attributes round-trip through DescribeLoadBalancerAttributes. The point AWS guarantees here is that the stack SETTLES: every stack operation leaves IN_PROGRESS for a terminal status, which is what makes `wait`/poll loops terminate.
Emulator: the stack never leaves an in-progress status within the check's budget. The check's process outlived its 60s budget and was killed before `_wait_stack` returned, so none of the behaviour above was observed: no ROLLBACK_COMPLETE, no CREATE_FAILED reason, no DescribeLoadBalancers refusal, and the control stack was never attempted.
Why: a client that creates this stack waits forever. Every poll-until-terminal client — `aws cloudformation wait`, the CDK/SAM/Serverless deployers, any CI step that blocks on a stack — hangs rather than being told the deployment failed and was rolled back, and the operator never learns the cause (the bucket is missing the ELB log-delivery grant). A stack stuck in progress also cannot be updated or deleted, so the resources it provisioned cannot be reclaimed.
Fix: the CloudFormation provisioning/state-machine path for AWS::ElasticLoadBalancingV2::LoadBalancer in the cloudformation service crate — the resource handler that applies LoadBalancerAttributes through elbv2 must surface the elbv2 refusal as a resource-level CREATE_FAILED (with the handler-reason envelope above) and drive the stack to ROLLBACK_COMPLETE, instead of leaving the resource and the stack in an in-progress status indefinitely.
Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Replay report, service heading `cloudformation__elbv2__s3`:

#### [mismatch] cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Error: the check timed out: its process outlived its 60s budget and was killed

The check blocks on `status = _wait_stack(cfn, bad_stack)` and then asserts, in order:
  assert status == "ROLLBACK_COMPLETE"
  assert handler_reason == ("Access Denied for bucket: <name>-logs. Please check S3bucket permission (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", "InvalidRequest")
  assert DescribeLoadBalancers(Names=[<name>]) raises ("LoadBalancerNotFound", "Load balancers '[<name>]' not found")
  and, for the granted control stack, status == "CREATE_COMPLETE" with access_logs.s3.enabled/bucket/prefix reading back.

expected (AWS): the stack reaches a TERMINAL status (ROLLBACK_COMPLETE for the ungranted bucket, CREATE_COMPLETE for the control).
actual (emulator): no terminal status within the budget — the wait never returns and the process is killed, so not one of those assertions is ever evaluated.

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or reproduce directly with botocore clients pointed at the emulator endpoint:

1. Create an S3 bucket with NO bucket policy granting the ELB log-delivery principal.
2. cf.create_stack(...) with a template containing an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer across two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket=<that bucket>.
3. Poll cf.describe_stacks(StackName=<stack>)['Stacks'][0]['StackStatus'] in a loop.

Observe the status never becomes terminal (no ROLLBACK_COMPLETE, no CREATE_FAILED row for the load-balancer resource), so the poll loop never exits.
