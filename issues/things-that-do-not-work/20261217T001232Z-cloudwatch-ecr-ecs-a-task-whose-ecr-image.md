Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected cloudwatch__ecr__ecs.ecs-task-fails-with-mismatched-ecr-image-uri cloudwatch__ecr__ecs.ecr-ecs-fargate-task-runs cloudwatch__ecr__ecs.ecs-service-stabilizes-and-logs-to-cloudwatch cloudwatch__ecr__ecs.cloudwatch-alarm-on-ecs-service-running-task-count cloudwatch__ecr__ecs.ecs-cluster-container-insights-metrics-visible-in-cloudwatch cloudwatch__ecr__ecs.ecs-metrics-absent-without-container-insights-enabled cloudwatch__ecr__ecs.ecs-service-cpu-utilization-published-to-cloudwatch cloudwatch__ecr__ecs.ecs-service-memory-utilization-published-to-cloudwatch
Issue-Key: cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected|run#36|AssertionError|assert bad_final.get("stopCode") == "TaskFailedToStart", f"unexpected stopCode: {bad_final.get('stopCode')}"
Issue-Key: cloudwatch__ecr__ecs.ecs-task-fails-with-mismatched-ecr-image-uri|run#32|AssertionError|assert bad_final.get("stopCode") == "TaskFailedToStart", f"unexpected stopCode: {bad_final.get('stopCode')}"
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# cloudwatch__ecr__ecs: a task whose ECR image URI cannot resolve stops as EssentialContainerExited instead of failing to start, and Fargate task/alarm convergence never settles (2 net-new causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Two independent causes; both must be closed before this issue is submitted.

Cause 1 of 2: a container whose image URI names a repository/tag that cannot be pulled still runs and exits.
AWS (recorded behavior only): a Fargate task whose containerDefinitions[].image names an ECR repository in another region, or an image URI whose repository/tag the registry does not hold, never starts its container — the task reaches lastStatus STOPPED with stopCode TaskFailedToStart and a stoppedReason naming the pull failure (CannotPullContainerError: ... for the image URI in the request). stopCode EssentialContainerExited is reserved for a container that DID start and whose essential process exited.
Emulator: the task is reported STOPPED with stopCode EssentialContainerExited for both the cross-region URI and the mismatched URI, so a pull that never happened is reported as a container that ran.
Why: every deploy guard keys off stopCode — a client cannot distinguish "your image URI/permissions are wrong" from "your program exited", so an unpullable image is retried as an application bug and an ECS service rollback on a bad image never triggers.
Fix: the ECS task-lifecycle component (resolve containerDefinitions[].image against the registry/region before starting a container; emit stopCode TaskFailedToStart with the CannotPullContainerError stoppedReason when it cannot be pulled).
Traces: cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected, cloudwatch__ecr__ecs.ecs-task-fails-with-mismatched-ecr-image-uri.

Cause 2 of 2: a Fargate task never reaches RUNNING and the ECS RunningTaskCount alarm never forms.
AWS: RunTask on a Fargate cluster with a routable awsvpc configuration brings the task to lastStatus RUNNING; DescribeServices reports runningCount equal to desiredCount; the ECS/ContainerInsights RunningTaskCount metric then drives a CloudWatch alarm from INSUFFICIENT_DATA to OK/ALARM.
Emulator: neither signal settles — the RunTask check and the alarm check are killed at their caps (60 s and 600 s) with no verdict, having never observed a RUNNING task or an alarm state transition.
Why: nothing downstream of a running task can be exercised: no service reaches steady state, no task-count metric is published and no alarm on it ever fires, so autoscaling and health gating are untestable.
Fix: the ECS task state machine (progress a started task to RUNNING and publish its ECS/ContainerInsights task-count metric to CloudWatch) and the CloudWatch alarm evaluator over that metric.
Note: open issue 20261216T164816Z-cloudwatch-ecr-ecs-2-net-new-causes-a.md describes the same two signals; it did not carry these checks' replay keys, so they are recorded here.
Traces: cloudwatch__ecr__ecs.ecr-ecs-fargate-task-runs, cloudwatch__ecr__ecs.cloudwatch-alarm-on-ecs-service-running-task-count.

## Evidence
Cause 1: assert on the stopped task -> 'AssertionError: unexpected stopCode: EssentialContainerExited' for a task definition whose image is an ECR URI in another region, and again for a task definition whose image URI does not match any pushed repository/tag (expected stopCode TaskFailedToStart with a CannotPullContainerError stoppedReason).
Cause 2: cloudwatch__ecr__ecs.ecr-ecs-fargate-task-runs — 'Error: the check timed out: its process outlived its 60s budget and was killed' while polling DescribeTasks for lastStatus in (RUNNING, STOPPED); cloudwatch__ecr__ecs.cloudwatch-alarm-on-ecs-service-running-task-count — 'Error: the check timed out: its process outlived its 600s budget and was killed' while polling DescribeServices runningCount and the alarm's state.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Cause 1: CreateRepository and push an image; RegisterTaskDefinition (FARGATE/awsvpc) with containerDefinitions[].image set to the same repository's URI rewritten to another region (and separately to a repository/tag that was never pushed); RunTask, then DescribeTasks until STOPPED -> stopCode EssentialContainerExited.
3. Cause 2: RunTask a FARGATE task on a routable awsvpc configuration and poll DescribeTasks -> lastStatus never becomes RUNNING; CreateService with desiredCount 1 and an alarm on ECS/ContainerInsights RunningTaskCount -> runningCount never reaches 1 and the alarm never leaves INSUFFICIENT_DATA.
