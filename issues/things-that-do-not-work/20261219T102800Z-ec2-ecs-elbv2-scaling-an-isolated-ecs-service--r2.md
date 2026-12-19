Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ec2__ecs__elbv2: scaling an isolated ECS service up never settles — the task-stop-before-target-registration flow reaches no verdict

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: the ECS-on-EC2 service scale-up flow behind an elbv2 target group never reaches a terminal state.
AWS: recorded behavior only. Scaling an ECS service that sits in an isolated subnet up by one makes the new task start and then stop before it ever registers in the service's target group, and both the task's stopped state and the target group's (empty) registration list become readable promptly — the whole sequence completes well inside the check's budget.
Emulator: the check's process outlives its 60 s budget and is killed with no verdict at all ("the check timed out: its process outlived its 60s budget and was killed"), so some step — the task reaching a stopped state, or the target group's registration list reflecting it — never completes.
Why: a client scaling a service and waiting on task or target-health state waits forever; it cannot distinguish "the task never registered" (the AWS outcome under test) from "the service never responded", and nothing downstream of UpdateService in this flow is usable.
Fix: the UpdateService handler's task-placement/termination state machine and the elbv2 target-group registration state it drives — whichever never reaches its terminal value.
Traces: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers

## Evidence
Expected: the scaled-up task reaches a stopped state and the target group lists no registered target for it, all within the check's budget.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no assertion was ever reached, so no task or target state was ever observed.

## Steps to Reproduce
1. Create a VPC with an isolated (no egress) subnet, an ECS cluster on EC2 container instances, and an elbv2 target group with a service registered against it.
2. UpdateService to raise the service's desired count by one.
3. Poll ListTasks/DescribeTasks for the new task's state and DescribeTargetHealth for the target group's registrations.
4. Observe that the sequence never reaches a terminal state and the check is killed at 60 s.
