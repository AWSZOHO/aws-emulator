Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# cloudformation/elbv2: an ALB stack whose access_logs.s3 bucket has no log-delivery grant never settles or rolls back

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack creating an internet-facing ALB whose LoadBalancerAttributes enable access_logs.s3 onto a bucket with no log-delivery grant never reaches a terminal status, so the check is killed at its 60s budget.

AWS: the create fails and the stack rolls back (ROLLBACK_COMPLETE), leaving no load balancer; the same template with the bucket policy grant present deploys to CREATE_COMPLETE and the attributes round-trip through DescribeLoadBalancerAttributes. Recorded behaviour: the check expects the failing stack to settle in a terminal failed state and then asserts no load balancer exists.

Emulator: the stack neither completes nor rolls back within the check's budget — the process outlives its 60s budget and is killed while still polling, so the refusal, the rollback and the no-load-balancer assertion are never observed.

Why: a client deploying an ALB with access logging gets a stack that hangs instead of a clear failure, and cannot tell a misconfigured bucket grant from a stuck deployment; neither the failure reason nor the rollback guarantee (no orphaned load balancer) is available.

Fix: the CloudFormation provisioning path for AWS::ElasticLoadBalancingV2::LoadBalancer attributes — the access_logs.s3 grant check must fail the resource and drive the stack to a terminal rollback state.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Expected: the grant-less stack settles in a terminal failed/rolled-back state creating no load balancer, and the granted variant settles CREATE_COMPLETE with access_logs.s3 attributes round-tripping.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the stack was still non-terminal.

## Steps to Reproduce
1. Create a bucket WITHOUT an elasticloadbalancing log-delivery grant.
2. CreateStack with an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer across two subnets whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to that bucket.
3. Poll DescribeStacks for a terminal status — none is reached.
