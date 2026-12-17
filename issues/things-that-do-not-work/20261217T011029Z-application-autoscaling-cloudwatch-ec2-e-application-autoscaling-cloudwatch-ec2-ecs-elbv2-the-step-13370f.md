Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-suspended-scale-in-holds-while-scale-out-still-fires
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# application-autoscaling__cloudwatch__ec2__ecs__elbv2: the step-scaling cooldown check never completes — the run outlives its 600s budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1: step-scaling cooldown suppression is never observable.
  AWS:      recorded behavior only. A step-scaling policy on an ecs:service:DesiredCount scalable target adds capacity on the first alarm breach and then adds NOTHING while the policy's cooldown is in force, even though the alarm stays in ALARM; after the cooldown ends a further breach scales again. The recorded run reaches both verdicts inside its budget.
  Emulator: the check's process outlives its 600 s budget and is killed — neither the first scaling action nor the cooldown suppression is ever observed.
  Why:      cooldown is the mechanism that stops an alarm that stays breached from scaling a service away; with no observable behaviour a caller cannot verify it, and a scaling policy may act on every evaluation.
  Fix:      the Application Auto Scaling step-scaling execution path (DescribeScalingActivities / scaling action emission) and its cooldown accounting against the CloudWatch alarm state.
  Traces:   application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends

## Evidence
Error: the check timed out: its process outlived its 600s budget and was killed. Expected: the first breach of the sim2real/behav/application-autoscaling 'ContinuingAlarmDriver' alarm scales ecs:service:DesiredCount once, and a continuing ALARM adds no further capacity until the policy's cooldown expires.

## Steps to Reproduce
Register an ecs:service:DesiredCount scalable target, PutScalingPolicy with a StepScaling policy and a cooldown, attach a CloudWatch alarm on a custom metric, push the metric into ALARM and keep it there, then read DescribeScalingActivities and the service's desiredCount during and after the cooldown.
