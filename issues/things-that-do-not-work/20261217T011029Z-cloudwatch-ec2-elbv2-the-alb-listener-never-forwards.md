Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2.obs-elbv2-1-alb-target-reset-and-malformed-reply-are-elb-502-and-drive-only-the-elb-alarm
Issue-Key: cloudwatch__ec2__elbv2.obs-elbv2-1-alb-target-reset-and-malformed-reply-are-elb-502-and-drive-only-the-elb-alarm|_poll_until#1|AssertionError|raise AssertionError(f"{description} not met within {timeout_s}s. Last result: {last!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudwatch__ec2__elbv2: the ALB listener never forwards to its healthy targets — every request answers 502, so ELB 5xx metrics and alarms cannot be observed

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
Cause 1 of 1: the listener answers 502 instead of forwarding to a healthy target.
  AWS:      recorded behavior only. With registered, healthy targets an ALB listener forwards requests to them and answers with the target's own response; a target that resets the connection or replies with malformed framing is reported as an ELB 502 (HTTPCode_ELB_5XX_Count) and drives only the ELB-side alarm, not the target-side one.
  Emulator: every request through the listener answers HTTP 502 for the whole 180 s wait, so the check never gets past establishing a working forward path and the metric split (ELB 5xx vs Target 5xx) and alarm attribution can never be exercised.
  Why:      the ALB data plane is unusable with healthy targets: a client gets 502 for a correctly configured listener, and every CloudWatch metric and alarm derived from real traffic is wrong.
  Fix:      the ALB listener's forwarding path to registered healthy targets (and the request-metric emission that depends on a real forward).
  Traces:   cloudwatch__ec2__elbv2.obs-elbv2-1-alb-target-reset-and-malformed-reply-are-elb-502-and-drive-only-the-elb-alarm

Four sibling checks in this service fail on the same 502 symptom and are already OWNED by open issue 20261110T192713Z-cloudwatch-ec2-elbv2-an-alb-answers-http-502.md; that issue does not carry THIS check's replay key, so it is filed here and that issue is named for context.

## Evidence
AssertionError: the listener forwarding to the healthy targets not met within 180s. Last result: 502 — every probe during the wait returned HTTP 502 instead of the target's response.

## Steps to Reproduce
Create an ALB with a target group holding a healthy EC2 target, wait for DescribeTargetHealth to report healthy, then send requests through the listener and read the status; then make the target reset the connection / reply with malformed framing and read HTTPCode_ELB_5XX_Count vs HTTPCode_Target_5XX_Count and the two alarms.
