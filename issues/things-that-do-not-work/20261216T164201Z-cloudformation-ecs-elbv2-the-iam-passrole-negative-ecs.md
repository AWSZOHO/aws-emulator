Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecs__elbv2.cli-ecs-service-missing-iam-pass-role-permission-negative cloudformation__ecs__elbv2.elbv2-deregisters-targets-on-ecs-task-stop-positive cloudformation__ecs__elbv2.elbv2-listener-rule-path-based-routing-to-multiple-ecs-services-positive cloudformation__ecs__elbv2.elbv2-security-group-mismatch-blocks-health-checks-negative
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: de4ea70896ebb545f703251bcb214c8f5c376fe3

# cloudformation__ecs__elbv2: the iam:PassRole negative ECS-service workflow never settles — the check is killed at its 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `de4ea70896ebb545f703251bcb214c8f5c376fe3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Cause 1 of 1: the load-balanced ECS create-service workflow used by the iam:PassRole negative check never reaches a settled state, so the whole check is killed at its budget and the refusal it exists to grade is never observed.
AWS: recorded behavior only for the timing (no model states a latency). The behavior the check grades is: a caller lacking iam:PassRole on the task execution role gets AccessDeniedException from RegisterTaskDefinition, so no task definition and no target are ever created, while a caller who can pass the role completes the identical load-balanced create-service workflow (CreateCluster, ALB + target group via elbv2, RegisterTaskDefinition, CreateService) as the positive control. Against AWS every one of those calls settles well inside the check's 60 s budget.
Emulator: the check's process outlived its 60 s budget and was killed — no assertion was reached, so neither the AccessDeniedException refusal nor the positive control was graded. Hypothesis: one of the resources in this workflow (the ALB/target group reaching a usable state, or the ECS service reaching a steady/ACTIVE state) never settles, so the check's polling loop spins until the budget expires; a call that simply hangs on the front door would produce the same symptom.
Why: a client driving this ordinary workflow (ALB + ECS service) blocks indefinitely instead of getting an answer, and every authorization behavior layered on it — the PassRole refusal, the effect-absent read that proves no task definition was created — is unreachable. A caller cannot distinguish "still provisioning" from "never will".
Fix: whichever step of this workflow does not settle in the ecs/elbv2 crates — the state transition that leaves the created resource short of its terminal/steady state (or the handler that does not answer at all) must complete so the workflow terminates.
Traces: cloudformation__ecs__elbv2.cli-ecs-service-missing-iam-pass-role-permission-negative.

Relation to open issues: the sibling check cloudformation__ecs__elbv2.cli-elbv2-create-target-group-wrong-vpc-negative is owned by 20261104T045949Z-cloudformation-ecs-elbv2-cloudformation-provisioned-ecs-elbv2-resources.md, and 20261205T014052Z-cloudformation-ecs-elbv2-2-net-new-causes-an--r2.md owns another elbv2 check; neither carries this check's replay key, so this timeout is filed separately.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator; the check is not marked ALREADY FILED or OWNED.

[mismatch] cloudformation__ecs__elbv2.cli-ecs-service-missing-iam-pass-role-permission-negative: "Error: the check timed out: its process outlived its 60s budget and was killed" — no assertion line, so the failure is in the workflow setup/polling, not in a graded value. The check's own docstring states the behavior it grades: "A caller lacking `iam:PassRole` on the task execution role gets AccessDeniedException from RegisterTaskDefinition, so no task definition or target is ever created; a caller who can pass the role completes the identical load-balanced create-service workflow (positive control)." Its setup creates two security groups, an ECS execution role, a cluster, and an ALB in the harness VPC before any grading begins.

## Steps to Reproduce
Run the workflow the check performs and watch where it stops settling: GetCallerIdentity; create an ALB security group and a task security group in the harness VPC; create an ECS task-execution role; CreateCluster; create an ALB across two subnets plus a target group; RegisterTaskDefinition with that execution role; CreateService behind the target group; then repeat RegisterTaskDefinition as a principal without iam:PassRole on the execution role and expect AccessDeniedException with no task definition created. Against the emulator the sequence does not terminate within 60 s; identify which call or poll never reaches a terminal/steady state.
