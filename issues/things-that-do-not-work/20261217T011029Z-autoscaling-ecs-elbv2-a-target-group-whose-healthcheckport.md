Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# autoscaling__ecs__elbv2: a target group whose HealthCheckPort is not the container's port never settles — the check exhausts its budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the health state of a port-mismatched target group never resolves.
  AWS:      recorded behavior only. A target group whose HealthCheckPort names a port the container never listens on never reports a healthy target (DescribeTargetHealth settles on unhealthy), while an identical task behind a traffic-port health check does report healthy. Both verdicts are reached within the recorded run's budget.
  Emulator: the check's process outlives its 60 s budget and is killed — neither the negative nor the positive control reaches a settled health verdict.
  Why:      a caller cannot distinguish a port-mismatch misconfiguration from a slow start at all: the health state never resolves, so no deployment gate built on DescribeTargetHealth can ever fire.
  Fix:      the target-group health evaluator for ECS/Auto Scaling registered targets — it must converge to a terminal health state (including the unhealthy verdict for a port nothing listens on).
  Traces:   autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed. Expected: the port-mismatched group settles with no healthy target while the traffic-port group settles healthy, both within the recorded budget.

## Steps to Reproduce
Create two identical ECS tasks behind two target groups — one with HealthCheckPort set to a port the container does not listen on, one using 'traffic-port' — register them, and poll DescribeTargetHealth on both for a settled state.
