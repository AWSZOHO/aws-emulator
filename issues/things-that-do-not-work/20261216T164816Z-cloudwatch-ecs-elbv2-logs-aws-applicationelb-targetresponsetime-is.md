Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# cloudwatch__ecs__elbv2__logs: AWS/ApplicationELB TargetResponseTime is never measurable from a real ALB->ECS request path, so the latency-metric check reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
1 net-new root cause in the ALB -> ECS -> CloudWatch latency path: the scenario that proves AWS/ApplicationELB TargetResponseTime reflects real measured backend latency (and not a stub constant) never converges — the check process is killed at its 600 s wall budget with no assertion fired.

Cause 1 of 1: the chain that must settle before TargetResponseTime can be read does not settle: the ECS service never reaches runningCount >= 1 with status ACTIVE, and/or the target group's targets never all report TargetHealth.State 'healthy', and/or no TargetResponseTime datapoints are ever published for the LoadBalancer dimension after real HTTP traffic.
  AWS:      Smithy (com.amazonaws.cloudwatch#GetMetricStatistics) returns Datapoints for a Namespace/MetricName/Dimensions window; Smithy (com.amazonaws.elasticloadbalancingv2#DescribeTargetHealth) returns TargetHealthDescriptions whose TargetHealth.State becomes 'healthy' once a registered ip target passes the configured health check; Smithy (com.amazonaws.ecs#DescribeServices) reports runningCount/status. AWS's ALB CloudWatch metric reference (https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-cloudwatch-metrics.html) specifies TargetResponseTime in AWS/ApplicationELB, dimensioned by LoadBalancer (the `app/<name>/<id>` suffix of the load-balancer ARN), published at 1-minute resolution as the measured seconds between the ALB forwarding a request and receiving the target's response — so for a trivial static page it is strictly positive and well under a second.
  Emulator: "the check timed out: its process outlived its 600s budget and was killed" — the check is killed with no assertion fired, so none of the three gates (service running, targets healthy, datapoints present) is ever observed to pass, and no TargetResponseTime value is produced for comparison at all.
  Why:      a client cannot observe the latency of its own ALB-fronted service: nothing it builds on TargetResponseTime (latency alarms, SLO dashboards, rollback gates) can ever fire, and because the request path itself never settles there is no signal distinguishing "no traffic" from "no metric".
  Fix:      the ECS task/service reconciliation and ELBv2 ip-target registration/health path that must make an awsvpc Fargate task a healthy target of its target group, and the ALB request-path metric publication that must emit AWS/ApplicationELB TargetResponseTime (LoadBalancer dimension) from measured request timings; not the GetMetricStatistics serializer.
  Emulator-side note: nothing runner-attributable is involved — no missing tool, no TLS/name-resolution failure of the runner itself, and no assertion on an account-specific or live-only value. The HTTP traffic is driven through the harness's own endpoint route, so an unserved or misannounced ALB endpoint is the emulator's.
  Traces:   failing check cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch. Related open issues on this and neighbouring headings, none of which carries this check's replay key: 20261105T143800Z-cloudwatch-ecs-elbv2-logs-3-net-new-causes.md, 20261110T220525Z-cloudwatch-ecs-elbv2-logs-an-alb-answers-502-47cb37.md, 20261116T034914Z-cloudwatch-ecs-elbv2-logs-an-alb-registered-ecs.md.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1259/1343 passed, 58 mismatched, 26 errored, bootstrap_signal false.

Service heading `### cloudwatch__ecs__elbv2__logs`: 20/22 (91%), 1 failed (1 unloadable). The check below is NOT marked ALREADY FILED and NOT marked OWNED by any open issue.

[mismatch] cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch
  Error: the check timed out: its process outlived its 600s budget and was killed

Expected (AWS): DescribeServices reports the Fargate service ACTIVE with runningCount >= 1; DescribeTargetHealth reports every registered ip target as 'healthy'; at least 10 of 30 HTTP GETs through the ALB DNS name answer 200; GetMetricStatistics(Namespace='AWS/ApplicationELB', MetricName='TargetResponseTime', Dimensions=[{LoadBalancer: app/<name>/<id>}], Period=60, Statistics=['Average']) returns Datapoints whose Average is strictly > 0.0 and < 5.0.
Actual: no comparison happens — the process is killed at its 600 s budget before any of those gates passes. The concrete DNS name, ARNs, cluster/service/target-group names and any individual latency reading are per-run values and are not part of the requirement; the requirement is that TargetResponseTime datapoints exist and carry a strictly positive, sub-second measured latency.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create two security groups (ALB: tcp/80 from the harness ingress CIDRs; task: tcp/80 from the ALB SG), a task-execution role, and RegisterTaskDefinition (FARGATE, awsvpc, cpu=256, memory=512, httpd image, containerPort 80).
3. CreateCluster, CreateTargetGroup (HTTP/80, TargetType=ip, HealthCheckPath=/, interval 10, healthy threshold 2), CreateLoadBalancer + CreateListener forwarding to it.
4. CreateService with desiredCount 1, loadBalancers=[{targetGroupArn, containerName: app, containerPort: 80}], healthCheckGracePeriodSeconds=60.
5. Poll DescribeServices until runningCount >= 1 and status ACTIVE, then DescribeTargetHealth until all targets are 'healthy'.
6. Issue 30 HTTP GETs to the ALB DNS name; at least 10 must answer 200.
7. Poll GetMetricStatistics(Namespace='AWS/ApplicationELB', MetricName='TargetResponseTime', Dimensions=[{LoadBalancer: app/<name>/<id>}], Period=60, Statistics=['Average']) for datapoints and check the average is > 0.0 and < 5.0. Observed: the check never reaches a verdict — the process is killed at its 600 s budget.
