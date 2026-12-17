Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# An ALB access-logs stack that must roll back never settles: the check is killed at its 60s budget with no terminal stack status

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack whose AWS::ElasticLoadBalancingV2::LoadBalancer enables access logs to a bucket without the log-delivery grant never reaches a terminal status.
AWS: ELBv2 refuses to enable access logging to a bucket whose policy does not grant logdelivery.elasticloadbalancing.amazonaws.com; the resource reaches CREATE_FAILED and the stack settles ROLLBACK_COMPLETE promptly.
Emulator: recorded behavior only — the check never observes a terminal status; its process outlived the 60s budget and was killed, so neither the refusal nor the rollback was produced in time.
Why: a client waiting on this stack sees no terminal status and cannot learn that the bucket policy is the problem.
Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer provisioner's access-logs validation and the stack settling/rollback path for it.
Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Note: the only evidence is a budget timeout, so the exact status/reason AWS returns is not observable from this run; the requirement asserted here is that the stack settles.

## Evidence
Expected (AWS): the stack settles ROLLBACK_COMPLETE after the load balancer's access-logs enablement is refused for the missing bucket grant.
Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — no terminal stack status was reached.

## Steps to Reproduce
CreateStack with an ALB whose access_logs.s3.enabled is true pointing at an S3 bucket whose policy does not grant logdelivery.elasticloadbalancing.amazonaws.com, then poll DescribeStacks -> expect a terminal status (ROLLBACK_COMPLETE) rather than an indefinite in-progress stack.
