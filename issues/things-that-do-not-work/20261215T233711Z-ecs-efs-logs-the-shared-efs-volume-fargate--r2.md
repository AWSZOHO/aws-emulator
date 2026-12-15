Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied
Issue-Key: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied|_poll_until#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# ecs__efs__logs: the shared-EFS-volume Fargate differential reaches no verdict — a RunTask task never settles and its awslogs output never arrives

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an EFS-backed Fargate task launched with RunTask produces no observable progress — neither a settled task lifecycle (DescribeTasks lastStatus reaching STOPPED with a container exitCode) nor any awslogs event in the stream its logConfiguration names — so the whole shared-volume scenario never reaches a single assertion and is killed when the check's wall-clock budget (60 s) runs out. Failing check: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.

AWS: Smithy (com.amazonaws.ecs): RunTask returns Tasks whose Task.lastStatus is 'The last known status for the task' and progresses PENDING -> RUNNING -> STOPPED (Task.startedAt is 'the time when the task transitioned from the PENDING state to the RUNNING state', Task.stoppedAt 'from the RUNNING state to the STOPPED state'); Task.stopCode/stoppedReason explain a stop, and Container.exitCode is 'The exit code returned from the container'. A container whose logConfiguration uses the awslogs driver has its stdout delivered as CloudWatch Logs events in <awslogs-group>/<awslogs-stream-prefix>/<container>/<task-id>, readable with GetLogEvents. For the in-guest effects the scenario asserts (a second task reading the first task's bytes from the shared EFS access point, and a readOnly:true mountPoint refusing an append with the kernel's EROFS text 'Read-only file system') the model says nothing: recorded behavior only — the recording shows a real Fargate task executing its container override and the bytes/refusal being observable through the awslogs stream.

Emulator: the check makes it past the control-plane setup (CreateCluster, CreateFileSystem, CreateMountTarget, CreateAccessPoint, RegisterTaskDefinition, CreateLogGroup, IAM roles) and then stalls: the first arm polls DescribeTasks every 10 s for lastStatus == 'STOPPED' (budget 900 s) and then GetLogEvents every 5 s for the 'A-DONE' sentinel (budget 420 s). Neither of those sub-waits can be satisfied, so the check produces no verdict at all and the runner kills it: 'Check timed out after 60.0s'. The replay therefore never gets to evaluate any of the scenario's claims (cross-task visibility of EFS bytes, distinct per-task awsvpc ENIs, the readOnly mount's EROFS refusal, the absence of a trace from the refused write, or EFS SizeInBytes metering).

Why: a client that launches a task and waits on DescribeTasks/GetLogEvents — the normal way to run a one-shot Fargate job and collect its output — waits forever against the emulator instead of observing a terminal task and its logs. Every workload that shares an EFS volume between tasks, or that relies on readOnly mountPoints as a safety boundary, is unverifiable: the emulator never accepts nor refuses the write, it simply never runs the container.

Fix: the ECS task data plane — the RunTask handler and the task-state machine that advances a task through PENDING/RUNNING/STOPPED and fills Task.stopCode, Task.stoppedAt, Container.lastStatus and Container.exitCode, plus the awslogs log-driver path that creates the stream and emits the container's stdout as CloudWatch Logs events, and the EFS volume/access-point mount (including readOnly mountPoints and EFS SizeInBytes metering) it must run under.

Related open issues that look similar but do not carry this check's replay key: 20261104T062603Z-ecs-containers-never-execute-no-in-container-behaviour.md, 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md and 20261111T030649Z-ecs-logs-6-net-new-causes-execution-role.md (container execution / awslogs delivery), and 20261207T224736Z-efs-a-mount-target-has-no-nfsv4-1.md (no NFSv4.1 data plane behind a mount target). None of them covers the EFS-volume-shared-across-tasks / readOnly-mount arm replayed here.

Traces: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied (mismatch, 'Check timed out after 60.0s').

## Evidence
Expected (AWS): RunTask -> DescribeTasks eventually reports lastStatus 'STOPPED' with stopCode not 'TaskFailedToStart' and containers[0].exitCode 0; GetLogEvents on <log-group>/efs/app/<task-id> returns the container's lines, so arm A's 'A-DONE'/'A-SIZE=<len(marker)+1>'/'A-MODE=-rw...' appear, arm B reads back arm A's exact marker bytes from the shared EFS access point, arm C's append through a readOnly:true mountPoint fails with the kernel's 'Read-only file system' (EROFS) while still reading the current content, arm D shows the refused write left no trace, and DescribeFileSystems reports SizeInBytes.Value > 0.

Actual (emulator): no arm completes. The check is killed by the runner with 'Check timed out after 60.0s' while still inside the first arm's poll loops (DescribeTasks for lastStatus=='STOPPED', timeout 900 s, then GetLogEvents for the 'A-DONE' sentinel, timeout 420 s) — i.e. the task never settles and no awslogs event is ever delivered, so not a single assertion of the scenario is reached. Verdict: mismatch; suite line: '#### [mismatch] ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied / Error: Check timed out after 60.0s'.

## Steps to Reproduce
1. CreateCluster; CreateLogGroup; CreateFileSystem (Encrypted, generalPurpose, bursting) and poll DescribeFileSystems to LifeCycleState 'available'.
2. CreateMountTarget in the task subnet and CreateAccessPoint (PosixUser 1000:1000, RootDirectory /data); poll both to 'available'.
3. RegisterTaskDefinition: networkMode awsvpc, requiresCompatibilities [FARGATE], cpu 256 / memory 512, volumes[0].efsVolumeConfiguration = {fileSystemId, transitEncryption ENABLED, authorizationConfig {accessPointId, iam ENABLED}}, one busybox container mounting the volume at /mnt/shared (one revision with readOnly false, one with readOnly true) and logConfiguration awslogs -> the log group with stream prefix 'efs'.
4. RunTask (launchType FARGATE, count 1, awsvpcConfiguration with the mount-target subnet) overriding the command to write a marker to /mnt/shared/payload and echo 'A-DONE'.
5. Poll DescribeTasks for lastStatus 'STOPPED' and GetLogEvents on <log-group>/efs/app/<task-id> for 'A-DONE'.
Observed: step 5 never converges — the task does not settle and no log event arrives, so the check is killed at its wall-clock budget without reaching any assertion.
