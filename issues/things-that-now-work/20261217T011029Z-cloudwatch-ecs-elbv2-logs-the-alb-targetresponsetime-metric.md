Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudwatch__ecs__elbv2__logs: the ALB TargetResponseTime metric check never completes — the run outlives its 600s budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Cause 1 of 1: TargetResponseTime is never observable.
  AWS:      recorded behavior only. Requests served by an ECS task behind an ALB publish the AWS/ApplicationELB metric TargetResponseTime for the load balancer (and target group) dimensions, readable through CloudWatch within the recorded run's budget.
  Emulator: the check's process outlives its 600 s budget and is killed — it never reaches a state where the metric can be read.
  Why:      latency observability for an ALB is unavailable; dashboards, alarms and autoscaling policies keyed on TargetResponseTime have no data to act on.
  Fix:      the ALB request path's CloudWatch metric emission for TargetResponseTime (and whatever in the ECS-behind-ALB setup path fails to converge within budget).
  Traces:   cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch

## Evidence
Error: the check timed out: its process outlived its 600s budget and was killed. Expected: AWS/ApplicationELB TargetResponseTime datapoints for the load balancer dimension after requests are served.

## Steps to Reproduce
Run an ECS service behind an ALB, send requests through the listener, then read the AWS/ApplicationELB TargetResponseTime metric for the LoadBalancer (and TargetGroup) dimensions from CloudWatch.
