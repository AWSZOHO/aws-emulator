Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__lambda.lambda-targets-with-health-checks-disabled-report-unavailable
Issue-Key: elbv2__lambda.lambda-targets-with-health-checks-disabled-report-unavailable|run#30|AssertionError|assert descs[0]["TargetHealth"] == _DISABLED, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# elbv2__lambda: DescribeTargetHealth's Target.HealthCheckDisabled description says 'for this target group' instead of 'for this target'

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the health description for a health-check-disabled target has the wrong fixed text.
  AWS:      recorded behavior only (the Smithy model types TargetHealth.Description as a free string). For a Lambda target in a group with HealthCheckEnabled false, DescribeTargetHealth reports TargetHealth {State 'unavailable', Reason 'Target.HealthCheckDisabled', Description 'Health checks are not enabled for this target'}. The whole description is fixed text — nothing in it comes from the request or state.
  Emulator: reports the same State and Reason but Description 'Health checks are not enabled for this target group'.
  Why:      the description is part of the response AWS defines; a client matching or displaying it sees wording AWS never emits, and the trailing ' group' changes what the message claims the setting applies to.
  Fix:      the DescribeTargetHealth serializer's description table for Reason Target.HealthCheckDisabled.
  Traces:   elbv2__lambda.lambda-targets-with-health-checks-disabled-report-unavailable

## Evidence
AssertionError: default group target health read {'State': 'unavailable', 'Reason': 'Target.HealthCheckDisabled', 'Description': 'Health checks are not enabled for this target group'}, expected {'State': 'unavailable', 'Reason': 'Target.HealthCheckDisabled', 'Description': 'Health checks are not enabled for this target'}

## Steps to Reproduce
Create a lambda-type target group with HealthCheckEnabled=false, register a Lambda function as its target, then call DescribeTargetHealth and read TargetHealthDescriptions[0].TargetHealth.Description.
