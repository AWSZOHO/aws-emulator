Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# cloudformation: an ALB stack that enables access logs without the bucket-policy grant never reaches its rollback within the check budget

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables `access_logs.s3.enabled` against a bucket with no log-delivery grant never settles within the replay budget.
AWS: recorded behavior only — the load balancer's create fails (the access-log bucket cannot be validated) and the stack rolls back to ROLLBACK_COMPLETE; no log files are ever written.
Emulator: the check's process outlived its 60-second budget and was killed, so the stack never reached a terminal state.
Why: a caller that deploys a misconfigured access-log bucket gets neither the resource-level failure nor the rollback it needs to diagnose the missing grant; the stack is stuck.
Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer handler's access-log bucket validation and the stack's progression to a terminal state when that create fails.
Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack. Note for the fixer: this is a timeout, not an asserted value — establish on re-replay whether the stack reaches any terminal state at all.

## Evidence
`Error: the check timed out: its process outlived its 60s budget and was killed`. Expected: the stack reaching ROLLBACK_COMPLETE with the load balancer reported CREATE_FAILED.

## Steps to Reproduce
1. CreateStack with a VPC/subnets, a bucket with NO ELB log-delivery statement in its policy, and an AWS::ElasticLoadBalancingV2::LoadBalancer whose LoadBalancerAttributes set `access_logs.s3.enabled=true` and `access_logs.s3.bucket` to that bucket.
2. Poll DescribeStacks for a terminal state.
