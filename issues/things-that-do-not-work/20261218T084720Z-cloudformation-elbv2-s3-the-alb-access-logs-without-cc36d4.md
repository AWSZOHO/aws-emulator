Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudformation__elbv2__s3: the ALB access-logs-without-bucket-grant deploy reaches no verdict — the scenario consumes its whole 60 s budget before either stack settles

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new cause.

Cause 1 of 1: the CloudFormation deploy of an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer whose LoadBalancerAttributes turn on access_logs.s3 against a bucket that carries no log-delivery grant never settles inside the check's budget, so neither the refusal nor the positive control is ever observable: the check's process outlived its 60 s budget and was killed with no assertion reached. Failing check: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

AWS: recorded behavior only — the suite's pinned expectation is that the negative stack reaches a terminal CloudFormation status (ROLLBACK_COMPLETE) with a CREATE_FAILED row on the `Alb` resource whose ResourceStatusReason has the fixed resource-handler envelope `Resource handler returned message: "<service message>" (RequestToken: <token>, HandlerErrorCode: <code>)` — fixed text: that envelope, with the HandlerErrorCode naming the refusal class; variable parts: the service message's bucket name and the request token, taken from the request and the run — and that no load balancer is left behind, while the identical template that also declares an AWS::S3::BucketPolicy granting s3:PutObject to logdelivery.elasticloadbalancing.amazonaws.com on arn:<LogsBucket>/AWSLogs/<account-id>/* (with the ALB DependsOn that policy) reaches CREATE_COMPLETE and round-trips its attributes through elbv2 DescribeLoadBalancerAttributes. The emulator never gets far enough for any of that to be read.

Emulator: the replay produced no response comparison at all — `the check timed out: its process outlived its 60s budget and was killed`. The check polls DescribeStacks every 5 s and allows a stack 600 s, so the 60 s cap is hit while a stack is still non-terminal (or while a call in the create path does not return), meaning the stack lifecycle for this template does not converge at the speed every other settling CloudFormation deploy check in this suite does.

Why: a client deploying an ALB with access logging gets neither outcome — no CREATE_COMPLETE and no rollback with a reason — so it hangs instead of learning that the bucket policy is missing; the whole access-log refusal contract (status, HandlerErrorCode and message) is unobservable, and so is the positive path.

Fix: the AWS::ElasticLoadBalancingV2::LoadBalancer provisioning path in the CloudFormation resource handler (the step that applies LoadBalancerAttributes / access_logs.s3 and must fail the resource and roll the stack back when the named bucket does not grant the ELB log-delivery principal) and whatever in that path leaves the stack non-terminal. Open issue 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md covers a different check in this service (the TLS-only bucket refusing a grant to a non-ELB account) and does not carry this failure's replay key, so it does not cover this stall.

Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.

## Evidence
Failing check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack [mismatch]:

    Error: the check timed out: its process outlived its 60s budget and was killed

No assertion was reached, so no response body was graded: the divergence is that the scenario never reaches a verdict.

Expected (AWS): both deploys settle. The grant-less stack ends ROLLBACK_COMPLETE with exactly one CREATE_FAILED row for logical id `Alb`, whose ResourceStatusReason matches `^Resource handler returned message: "(?<message>.*)" \(RequestToken: <token>, HandlerErrorCode: (?<code>[A-Za-z]+)\)$` and names the log bucket; elbv2 then reports no load balancer for that name. The sibling stack that adds the AlbAccessLogDelivery bucket policy (Principal Service logdelivery.elasticloadbalancing.amazonaws.com, Action s3:PutObject, Resource ${LogsBucket.Arn}/AWSLogs/${AWS::AccountId}/*) reaches CREATE_COMPLETE and DescribeLoadBalancerAttributes reads access_logs.s3.enabled=true with the bucket and prefix the template set.

Actual (emulator): the check's process was killed at its 60 s budget with no stack reaching a terminal status. The check's own waiter polls DescribeStacks every 5 s with a 600 s per-stack allowance and treats a ValidationError as "GONE", so the kill means a stack was still in an _IN_PROGRESS status (or a call in the path had not returned) at 60 s — other CloudFormation deploy checks in this same suite settle inside that budget.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Replay check cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack.
3. It creates a stack holding an AWS::S3::Bucket (LogsBucket), an AWS::EC2::SecurityGroup and an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer whose LoadBalancerAttributes set access_logs.s3.enabled=true, access_logs.s3.bucket={"Ref": "LogsBucket"} and access_logs.s3.prefix="", with NO AWS::S3::BucketPolicy granting the ELB log-delivery principal.
4. Poll cloudformation DescribeStacks for that stack: it does not reach a terminal status (ROLLBACK_COMPLETE or any other) before the check's 60 s budget expires and the process is killed.
5. With a longer manual budget, watch the same stack and the sibling stack that adds the AlbAccessLogDelivery bucket policy, and read the CREATE_FAILED ResourceStatusReason for logical id `Alb` and elbv2 DescribeLoadBalancerAttributes for the positive control — neither is reachable within the suite's budget today.
