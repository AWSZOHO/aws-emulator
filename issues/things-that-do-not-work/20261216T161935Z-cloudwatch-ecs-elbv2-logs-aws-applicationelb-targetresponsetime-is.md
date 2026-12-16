Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# cloudwatch__ecs__elbv2__logs: AWS/ApplicationELB TargetResponseTime is never published for real traffic to ECS targets, so the latency check reaches no verdict

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
Cause 1 of 1 — the ALB/ECS latency scenario never produces a measurable TargetResponseTime: the chain (ECS service RUNNING -> targets healthy -> HTTP requests served at the ALB's published DNSName -> AWS/ApplicationELB datapoints) never completes, and the check is killed after exhausting its 600 s budget without reaching any assertion. Failing check: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch.

AWS: recorded behavior only for the metric values (CloudWatch's Smithy model carries no per-metric semantics); AWS documents AWS/ApplicationELB TargetResponseTime at 60-second granularity, dimensioned by LoadBalancer = app/<name>/<id> (https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-cloudwatch-metrics.html). On AWS the recording completes: DescribeServices reports the service's runningCount reaching desiredCount, DescribeTargetHealth reports the registered ip targets healthy, HTTP GETs against the load balancer's DNSName return 200 from the httpd container, and GetMetricStatistics("AWS/ApplicationELB","TargetResponseTime", Average) returns datapoints whose Average is strictly positive and well under a second. The requirement is that the metric is derived from real served requests, not a constant.

Emulator: the check is killed at the 600 s budget before any of its assertions evaluate, so the first observable in the chain is never reached. Sibling findings already filed against this heading record the component steps independently — the ECS tasks never become healthy ALB targets and the published DNSName is not an address the emulator serves (see Related below) — which is why no request is served and no datapoint can be derived.

Why: a client that sizes capacity, alarms or autoscaling on TargetResponseTime gets no data at all (and cannot distinguish "no traffic" from "nothing measured"); every latency-driven control loop built on the ALB metric namespace is unverifiable against the emulator.

Fix: the ELBv2 data plane (the listener/target-group forwarder that must answer on the DNSName CreateLoadBalancer publishes) and the AWS/ApplicationELB metric publisher that derives TargetResponseTime from served requests, together with the ECS service placement that must bring awsvpc tasks to RUNNING and register them as healthy ip targets.

Related already-open issues on the same heading, none of which the replay report records as carrying this check's replay key: 20261110T220525Z-cloudwatch-ecs-elbv2-logs-an-alb-answers-502-47cb37.md, 20261105T143800Z-cloudwatch-ecs-elbv2-logs-3-net-new-causes.md and 20261116T034914Z-cloudwatch-ecs-elbv2-logs-an-alb-registered-ecs.md.

Traces: cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch.

## Evidence
[mismatch] cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch
Error: the check timed out: its process outlived its 600s budget and was killed

The scenario in order: _wait_service_running(timeout_s=600) -> _wait_targets_healthy(timeout_s=300) -> 30 HTTP GETs against the ALB DNSName (at least 10 must succeed) -> _poll_metric_datapoints("AWS/ApplicationELB","TargetResponseTime", dims=[{LoadBalancer: app/<name>/<id>}], timeout_s=600, stat="Average") -> assert points and 0.0 < avg < 5.0.

Expected (AWS): the service reaches runningCount == desiredCount, the ip targets report healthy, the GETs return 200, and GetMetricStatistics returns TargetResponseTime datapoints with a strictly positive Average below one second.
Actual (emulator): the process is killed at its budget with none of those assertions evaluated — no served response and no TargetResponseTime datapoint is ever observed.

Hosts, ports, generated load-balancer ids and clock values in the recording are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a VPC/subnets + security groups, an ECS execution role, and RegisterTaskDefinition for httpd:latest on port 80 (FARGATE/awsvpc).
3. CreateTargetGroup (target-type ip), CreateLoadBalancer (application) and CreateListener forwarding to it.
4. CreateService wired to that target group with desiredCount >= 1; poll DescribeServices until runningCount == desiredCount and DescribeTargetHealth until the targets are healthy.
5. Issue ~30 HTTP GETs against the load balancer's published DNSName, then call GetMetricStatistics(Namespace="AWS/ApplicationELB", MetricName="TargetResponseTime", Dimensions=[{Name:"LoadBalancer",Value:"app/<name>/<id>"}], Statistics=["Average"]).
   -> AWS: 200s are served and Average datapoints are returned, strictly positive and under a second.
   -> Emulator: the service/target/HTTP chain never completes and no TargetResponseTime datapoint is returned.
6. Re-replay cloudwatch__ecs__elbv2__logs.alb-target-response-time-metric-in-cloudwatch.
