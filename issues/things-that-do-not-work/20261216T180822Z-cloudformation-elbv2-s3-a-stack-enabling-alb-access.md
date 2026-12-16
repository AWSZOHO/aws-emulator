Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# cloudformation__elbv2__s3: a stack enabling ALB access logs to a bucket with no log-delivery grant never reaches a terminal status, so the rollback and its handler reason are never produced

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access_logs.s3.enabled against a bucket whose policy does not grant logdelivery.elasticloadbalancing.amazonaws.com never settles, so the check is killed at its budget with nothing graded. Failing check: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

AWS: recorded behavior only for the latency (no model states a settling time). The graded behavior is: at enable time ELB verifies it can write to the destination bucket, so a LoadBalancer whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket=<a bucket with no logdelivery.elasticloadbalancing.amazonaws.com grant> FAILS, and CloudFormation rolls the stack back to a terminal CREATE_FAILED/ROLLBACK_COMPLETE. The failing resource's ResourceStatusReason carries the standard provisioned-resource handler shape — fixed text 'Resource handler returned message: "' + the service's own message + '" (RequestToken: ' + a uuid + ', HandlerErrorCode: ' + the handler error code + ')' — where the service message, the request token and the handler error code are the variable parts and the surrounding sentence is fixed. Whatever the outcome, the stack reaches SOME terminal status.

Emulator: no terminal status at all. The replay records only `Error: the check timed out: its process outlived its 60s budget and was killed` — no assertion was reached, so neither the rollback nor the handler reason was graded. Hypothesis: the stack never leaves CREATE_IN_PROGRESS because the AWS::ElasticLoadBalancingV2::LoadBalancer resource neither completes nor fails, so the check's poll over its terminal set {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, GONE} spins until the budget expires.

Why: an operator deploying this very ordinary mis-configuration gets neither a working stack nor a failure. No CLI waiter, CDK deploy or pipeline step can ever proceed, and the refusal that should tell them the bucket policy is missing the ELB log-delivery grant is never produced — the stack is wedged in a non-terminal status.

Fix: the cloudformation crate's AWS::ElasticLoadBalancingV2::LoadBalancer provisioning path together with the elbv2 access-logs destination validation — the resource must reach a terminal outcome, failing with the service's own message (wrapped in the handler-reason sentence above) when the destination bucket does not grant logdelivery.elasticloadbalancing.amazonaws.com, so the stack settles.

Relation to open issues: 20261216T164201Z-cloudformation-elbv2-s3-the-alb-access-logs-without.md already describes this same non-settling stack, and 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md owns a different access-logs check; the replay report binds NEITHER to this check (it is marked neither ALREADY FILED nor OWNED), so it is filed again here with its replay key. A fixer closing either must re-replay the check named in trace_ids.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3088/3434 passed (89.9%); 290 mismatched, 56 errored. The check appears under the report's `### cloudformation__elbv2__s3` heading with no ALREADY FILED and no OWNED by marker.

[mismatch] cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
  Error: the check timed out: its process outlived its 60s budget and was killed

No assertion line is reported, so no graded value diverged — the process was killed while polling for a terminal stack status. The check's own constants show exactly what it waits for and grades: _TERMINAL = {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, GONE}; _LOG_DELIVERY_PRINCIPAL = "logdelivery.elasticloadbalancing.amazonaws.com"; _HANDLER_REASON = ^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$ . The request token and the inner service message are per-run values; the fixed requirement is that a terminal status is reached and that the failure reason has that shape.

Expected: DescribeStacks reaches CREATE_FAILED/ROLLBACK_COMPLETE and the LoadBalancer's failing event carries a ResourceStatusReason matching _HANDLER_REASON.
Actual: the stack reaches no terminal status inside the 60 s budget; the emulator produced no outcome of any kind for the resource.

## Steps to Reproduce
1. CreateStack with an AWS::S3::Bucket whose bucket policy does NOT grant logdelivery.elasticloadbalancing.amazonaws.com, plus an AWS::ElasticLoadBalancingV2::LoadBalancer carrying LoadBalancerAttributes access_logs.s3.enabled=true and access_logs.s3.bucket=<that bucket>.
2. Poll DescribeStacks for a status in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED} or for the stack to be gone.
3. Expect the load balancer to fail and the stack to reach CREATE_FAILED/ROLLBACK_COMPLETE, with the failing event's ResourceStatusReason matching 'Resource handler returned message: "<service message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)'.
4. Against the emulator the stack never reaches any terminal status and the check is killed at its 60 s budget.
5. Re-replay: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.
