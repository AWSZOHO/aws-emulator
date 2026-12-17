Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudformation__elbv2__s3: a stack enabling ALB access logs to a bucket granted only to the owner account reaches CREATE_COMPLETE instead of rolling back

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: access-logs enablement is not validated against the bucket policy.
  AWS:      recorded behavior only. Enabling 'access_logs.s3.enabled' requires the target bucket's policy to grant s3:PutObject to the Elastic Load Balancing log-delivery principal for the region. A bucket policy that grants only the owner's own account is not sufficient: ModifyLoadBalancerAttributes is refused, so the CloudFormation resource fails and the stack rolls back (a terminal ROLLBACK/UPDATE_ROLLBACK state), with no stack resources left serving.
  Emulator: the stack whose bucket policy grants only the owner's account ends 'CREATE_COMPLETE' with no failed resources, i.e. access logging was accepted against a bucket that cannot receive the logs.
  Why:      a client that relies on the stack failing to catch a mis-granted log bucket ships a load balancer whose access logs silently go nowhere; the whole point of the check — that the grant is validated at enable time — is lost.
  Fix:      the ModifyLoadBalancerAttributes handler's access_logs.s3 validation (read the bucket policy and require the ELB log-delivery grant), which the CloudFormation LoadBalancer resource handler then surfaces as a resource failure.
  Traces:   cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack

Related open issue 20261127T105702Z-cloudformation-elbv2-s3-an-alb-that-enables-access.md covers a different access-logs check (a TLS-only bucket refusing a grant to a non-ELB account) and does not carry this check's replay key.

## Evidence
AssertionError: the stack granting the owner's account ended 'CREATE_COMPLETE': [] — the list of failed resources is empty. Expected the stack to reach a terminal rollback state because enabling access_logs.s3 against a bucket whose policy grants only the owner account is refused.

## Steps to Reproduce
Create an S3 bucket whose policy grants s3:PutObject only to the owning account (not to logdelivery.elasticloadbalancing.amazonaws.com / the regional ELB account), then CreateStack with an AWS::ElasticLoadBalancingV2::LoadBalancer whose LoadBalancerAttributes set access_logs.s3.enabled=true and access_logs.s3.bucket to that bucket. Poll DescribeStacks for the terminal status.
