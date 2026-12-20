Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 84ac47bce046c7a13e4529b856e5c9f518b4fd7e

# cloudformation__elbv2__s3: an ALB stack whose access logs are enabled without a bucket-policy grant never settles, so the check is killed at its budget

> _Note: this issue was identified against the code base at commit `84ac47bce046c7a13e4529b856e5c9f518b4fd7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, grounded in a failing behavioral check this report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: a stack that provisions an S3 bucket WITHOUT a policy granting the ELB log-delivery principal and an AWS::ElasticLoadBalancingV2::LoadBalancer with `access_logs.s3.enabled=true` pointing at it never reaches a terminal stack status, so the check's bounded DescribeStacks poll never ends and the run is killed at its budget.
  AWS: recorded behavior only (the Smithy model does not state settlement timing). The recording the check replays has the stack reach a TERMINAL status — one of CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED / DELETE_COMPLETE (the check's own terminal set) — with the failing load balancer's event reason in CloudFormation's handler-failure form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <Code>)`, because ELBv2 refuses to enable access logging to a bucket whose policy does not allow `logdelivery.elasticloadbalancing.amazonaws.com` to write. Every CloudFormation create ends in a terminal status; a stack that stays IN_PROGRESS indefinitely is not an AWS outcome.
  Emulator: no terminal status is reached — `the check timed out: its process outlived its 60s budget and was killed`, with the process in the DescribeStacks poll. Sibling ELBv2/S3 deploy checks in the same suite settle well inside the same budget, so this is not a blanket budget problem but this provisioning path hanging.
  Why: a client waiting on this stack (the universal create-stack/wait pattern, and every waiter built on it) never returns and never learns why the load balancer could not be provisioned. A refusal it should surface as CREATE_FAILED plus a handler reason becomes an indefinite wait.
  Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer provisioning path and the stack state machine that consumes its outcome — the failed access-logs validation must be reported as a resource failure that drives the stack to a terminal CREATE_FAILED/ROLLBACK_COMPLETE with the handler-failure reason, instead of leaving the stack in progress.

Traces: behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack (its `_stack_status` helper polls DescribeStacks against the terminal set at lines 191429-191448 of the replay report; `_HANDLER_REASON` there is the reason format it then matches).

## Evidence
Behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack [mismatch], replayed against the emulator.

Sequence: CreateStack with an S3 bucket carrying no grant to `logdelivery.elasticloadbalancing.amazonaws.com` plus an Application Load Balancer whose LoadBalancerAttributes enable `access_logs.s3.enabled` against that bucket, then poll DescribeStacks until the status is terminal.
  Expected (AWS, recorded): the stack reaches a terminal status in the check's set {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED} — here a failure/rollback — and the load balancer's event reason is of the form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <Code>)`.
  Actual (emulator): no terminal status within the run; `Error: the check timed out: its process outlived its 60s budget and was killed`.

The bucket name, stack name, request tokens and timings in the run are per-run values; the requirement is that this stack reaches a terminal status carrying the resource's failure reason.

## Steps to Reproduce
1. CreateStack with a template containing (a) an AWS::S3::Bucket with no bucket policy granting `logdelivery.elasticloadbalancing.amazonaws.com` s3:PutObject, and (b) an AWS::ElasticLoadBalancingV2::LoadBalancer of type application whose LoadBalancerAttributes set `access_logs.s3.enabled` to `true` and `access_logs.s3.bucket` to that bucket.
2. Poll DescribeStacks(StackName=<stack>) for a terminal StackStatus. AWS settles into a failure/rollback terminal status; the emulator never leaves the in-progress state.
3. DescribeStackEvents(StackName=<stack>) — AWS shows the load balancer resource failing with a `Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)` reason.
4. Re-replay behavioral check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack to confirm the fix.
