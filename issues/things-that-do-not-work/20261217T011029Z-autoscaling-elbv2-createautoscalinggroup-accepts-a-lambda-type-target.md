Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__elbv2.group-naming-a-lambda-target-group-rejected
Issue-Key: autoscaling__elbv2.group-naming-a-lambda-target-group-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# autoscaling__elbv2: CreateAutoScalingGroup accepts a lambda-type target group instead of refusing it with ValidationError

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Cause 1 of 1: a lambda-type target group is accepted in TargetGroupARNs.
  AWS:      recorded behavior only. An Auto Scaling group registers EC2 instances, so CreateAutoScalingGroup naming a target group whose TargetType is 'lambda' is refused with code ValidationError and a message whose fixed text reads "Provided Target Group '" <target group ARN> "' has invalid target type. Please ensure all provided Target Groups have target type of instance." — the target group ARN is the only variable part, taken from the request — and no group is created.
  Emulator: returns HTTP 200 (content-length 279) and creates the group.
  Why:      a group bound to a target type it can never register is created; the caller gets no signal and the attachment silently does nothing.
  Fix:      CreateAutoScalingGroup validation of TargetGroupARNs — resolve each group and reject any TargetType other than 'instance'.
  Traces:   autoscaling__elbv2.group-naming-a-lambda-target-group-rejected

## Evidence
AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'RequestId': 'b59f7aff-...', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '279'}}}. The check requires code 'ValidationError' and a message beginning "Provided Target Group '" and ending "' has invalid target type. Please ensure all provided Target Groups have target type of instance."

## Steps to Reproduce
Create a target group with TargetType='lambda', then call CreateAutoScalingGroup with that ARN in TargetGroupARNs and inspect the response and DescribeAutoScalingGroups.
