Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.container-restart-policy-reruns-an-exited-container-inside-its-task ecs.container-exiting-before-restart-attempt-period-is-not-rerun ecs.docker-labels-reach-only-their-own-container-through-task-metadata ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels ecs.docker-label-under-the-agent-prefix-rejected-while-the-agent-label-reaches-the-container ecs.awsvpc-system-control-on-one-container-reaches-its-sibling ecs.init-process-enabled-container-command-is-not-pid-one ecs.stop-task-kills-a-container-that-ignores-sigterm-past-its-stop-timeout ecs.success-dependency-on-failing-init-container-fails-service-rollout ecs.blue-green-rollout-completes-only-after-bake-with-blue-tasks-stopped ecs.early-success-deployment-freezes-task-counts-at-completion ecs.fault-injection-endpoint-refused-in-a-task-that-did-not-enable-it ecs.fault-injection-packet-loss-start-rejected-while-a-latency-fault-runs
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.container-restart-policy-reruns-an-exited-container-inside-its-task|run#19|AssertionError|assert rerun_exit == 0, (
Issue-Key: ecs.container-exiting-before-restart-attempt-period-is-not-rerun|run#18|AssertionError|assert late_outcome[:2] == ("EssentialContainerExited", 0), (
Issue-Key: ecs.docker-labels-reach-only-their-own-container-through-task-metadata|run#26|AssertionError|assert exits.get("labelled") == _OK, (
Issue-Key: ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels|_await_stop#19|Timeout|return got[0]
Issue-Key: ecs.docker-label-under-the-agent-prefix-rejected-while-the-agent-label-reaches-the-container|_refusal#12|AssertionError|raise AssertionError(f"the registration was expected to be refused but returned {answer!r}")
Issue-Key: ecs.awsvpc-system-control-on-one-container-reaches-its-sibling|run#22|AssertionError|assert setter_exit == _SETTER_SEEN, (
Issue-Key: ecs.init-process-enabled-container-command-is-not-pid-one|_until#19|Timeout|return seen
Issue-Key: ecs.stop-task-kills-a-container-that-ignores-sigterm-past-its-stop-timeout|_wait_task#26|Timeout|time.sleep(2)
Issue-Key: ecs.success-dependency-on-failing-init-container-fails-service-rollout|run#24|AssertionError|assert running == 0, f"the failing service reported runningCount {running!r}"
Issue-Key: ecs.blue-green-rollout-completes-only-after-bake-with-blue-tasks-stopped|run#52|AssertionError|assert baked_s >= _BAKE_MINUTES * 60, (
Issue-Key: ecs.early-success-deployment-freezes-task-counts-at-completion|_wait_for#26|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: ecs.fault-injection-endpoint-refused-in-a-task-that-did-not-enable-it|run#19|AssertionError|assert enabled_exit == 0, (
Issue-Key: ecs.fault-injection-packet-loss-start-rejected-while-a-latency-fault-runs|run#15|AssertionError|assert containers == [("faults", 0)], (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs: 10 net-new causes — container runtime options (restart policy, dockerLabels, systemControls, init, stopTimeout) are never applied, and deployment bake/early-success and the fault-injection endpoint never settle

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Ten net-new root causes in the container runtime the emulator serves and in deployment completion. The open issue 20261209T114320Z-ecs-4-net-new-container-runtime-causes-dependson.md covers other runtime causes (dependsOn COMPLETE, S3 environmentFiles) and carries none of these checks.

Cause 1 of 10: a container restart policy never reruns an exited container.
AWS: with `restartPolicy.enabled` on a container, a container that exits after `restartAttemptPeriod` is restarted inside the running task; the task does not stop and DescribeTasks keeps lastStatus RUNNING. A container that exits BEFORE the attempt period elapses is not rerun and the task stops as EssentialContainerExited.
Emulator: the restarted case never happens — the task stops immediately with ('EssentialContainerExited', 'Essential container in task exited') on the first exit, so the rerun's exit code is never observed; the negative case therefore cannot be distinguished from the positive one.
Why: a client relying on restart policies for self-healing sidecars sees its task die on the first non-zero exit.
Fix: the container runtime/task supervisor (restartPolicy handling in the task's container lifecycle).
Traces: ecs.container-restart-policy-reruns-an-exited-container-inside-its-task, ecs.container-exiting-before-restart-attempt-period-is-not-rerun.

Cause 2 of 10: `dockerLabels` never reach the task/container metadata endpoint.
AWS: ECS_CONTAINER_METADATA_URI_V4 serves the container's own `Labels`, containing the user's dockerLabels beside the ECS-managed `com.amazonaws.ecs.*` labels, and a container sees only its OWN labels.
Emulator: the labelled container exits with the "label missing" code (3 instead of 37) and the second check is killed at its 60 s budget — the labels never appear in the metadata body.
Why: applications that read their own labels for configuration or routing get nothing.
Fix: the task metadata endpoint's container document (Labels) and the runtime that applies dockerLabels.
Traces: ecs.docker-labels-reach-only-their-own-container-through-task-metadata, ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels.

Cause 3 of 10: RegisterTaskDefinition accepts a dockerLabel under the reserved agent prefix.
AWS: a dockerLabel key in the `com.amazonaws.ecs.` namespace is reserved; the registration is refused with a 400 naming the label.
Emulator: HTTP 200, revision registered with `dockerLabels: {'com.amazonaws.ecs.cluster': 'tenant-…'}`.
Why: a user label can shadow the ECS-managed metadata labels, which AWS prevents at registration.
Fix: RegisterTaskDefinition containerDefinitions validation (reserved label prefixes).
Traces: ecs.docker-label-under-the-agent-prefix-rejected-while-the-agent-label-reaches-the-container.

Cause 4 of 10: `systemControls` are not applied to the container's own namespace.
AWS: in awsvpc mode the containers of a task share a network namespace, so a `systemControls` setting such as net.ipv4.tcp_keepalive_time applied in one container is readable from its sibling.
Emulator: the sibling reads a different value (prober exit 62 instead of 61) — the sysctl is never applied.
Why: tasks tuning kernel parameters for their workload run with defaults, silently.
Fix: the container runtime's systemControls application for the task's shared namespace.
Traces: ecs.awsvpc-system-control-on-one-container-reaches-its-sibling.

Cause 5 of 10: `initProcessEnabled` has no effect on the container's process tree.
AWS: with linuxParameters.initProcessEnabled the init process is PID 1 and the container command is NOT PID 1.
Emulator: the check is killed at its 60 s budget — the container never produces the observation.
Why: workloads that depend on an init reaping zombies behave differently.
Fix: the container runtime's linuxParameters handling.
Traces: ecs.init-process-enabled-container-command-is-not-pid-one.

Cause 6 of 10: a container that ignores SIGTERM is never SIGKILLed after its stopTimeout.
AWS: StopTask sends SIGTERM, waits the container's `stopTimeout`, then SIGKILLs it; the task reaches STOPPED.
Emulator: the check is killed at its 60 s budget — the stop never completes.
Why: a client's StopTask never returns the task to STOPPED, so drain/teardown logic hangs.
Fix: the StopTask path in the container runtime (SIGTERM, stopTimeout, SIGKILL escalation).
Traces: ecs.stop-task-kills-a-container-that-ignores-sigterm-past-its-stop-timeout.

Cause 7 of 10: a dependsOn SUCCESS condition on a failing init container does not fail the service rollout.
AWS: when the init container exits non-zero, the dependent container never starts, the task stops, and the service's runningCount stays 0 while the deployment fails.
Emulator: "the failing service reported runningCount 1" — the dependent task is counted as running.
Why: a client gating a rollout on init success sees a healthy service built on a failed init.
Fix: the container dependency evaluation in the task supervisor and the service's running-count accounting.
Traces: ecs.success-dependency-on-failing-init-container-fails-service-rollout.

Cause 8 of 10: `bakeTimeInMinutes` is ignored — a blue/green rollout completes before the bake window.
AWS: after the traffic shift the deployment stays IN_PROGRESS for the configured bake time with the blue tasks stopped, and only then reports SUCCESSFUL.
Emulator: "the deployment finished -1s after the green task started, sooner than the 60s bake time".
Why: a client that uses the bake window to catch regressions loses it entirely; deployments report success instantly.
Fix: the deployment state machine's bake-time handling (service deployment lifecycle).
Traces: ecs.blue-green-rollout-completes-only-after-bake-with-blue-tasks-stopped.

Cause 9 of 10: an early-success (DEFERRED) deployment never finishes.
AWS: with the early-success/deferred strategy the deployment reaches a terminal status and freezes the task counts at completion.
Emulator: DescribeServiceDeployments keeps reporting status IN_PROGRESS with statusReason "ECS deployment ecs-svc/… in progress." until the check's budget expires.
Why: a client polling for deployment completion never gets a terminal status.
Fix: the service-deployment state machine (completion/freeze for the deferred strategy).
Traces: ecs.early-success-deployment-freezes-task-counts-at-completion.

Cause 10 of 10: the task fault-injection endpoint is not served as AWS serves it.
AWS: with `enableFaultInjection` the task's fault endpoint reports a fault as not-running before it starts, running while active, and not-running after it stops; a second fault type started while another runs is refused with HTTP 409; a task that did NOT enable fault injection refuses the endpoint entirely.
Emulator: the probers exit with the step/status codes showing the wrong answers (exit 3 for the not-enabled probe; faults step exit 3 for the packet-loss-while-latency-runs walk), so neither the refusal for a non-enabled task nor the 409 conflict is produced.
Why: resilience testing against the emulator reports the opposite of AWS for both the enabled and the not-enabled case.
Fix: the task fault-injection endpoint handler and its per-task enablement/conflict state.
Traces: ecs.fault-injection-endpoint-refused-in-a-task-that-did-not-enable-it, ecs.fault-injection-packet-loss-start-rejected-while-a-latency-fault-runs.

## Evidence
1: "a container exiting 3 after 60s must be rerun in place and the rerun ... exit 0; got 3: ('EssentialContainerExited', 'Essential container in task exited', [('worker', 3, None)])"; "the container exiting 7 after the 60s period must be rerun ...; got (stopCode, exitCode, reason, stoppedReason) ('EssentialContainerExited', 7, None, 'Essential container in task exited')".
2: "the labelled container exited 3, expected 37 (its own label and ECS labels present)"; second check "Check timed out after 60.0s".
3: expected a 400; actual HTTP 200 revision with dockerLabels {'com.amazonaws.ecs.cluster': 'tenant-…'}.
4: "setter exited 62: 61 means it read net.ipv4.tcp_keepalive_time=4321, 62 means it read another value".
5/6: "Check timed out after 60.0s".
7: "the failing service reported runningCount 1".
8: "the deployment finished -1s after the green task started, sooner than the 60s bake time".
9: "timed out waiting for the DEFERRED deployment to finish; last read {... 'status': 'IN_PROGRESS', 'statusReason': 'ECS deployment ecs-svc/0000000000000000002 in progress.' ...}".
10: "the prober exited 3" (fault endpoint in a task that did not enable it) and "expected the fault walk to exit 0; got [('faults', 3)]".

## Steps to Reproduce
1. RunTask a revision whose container has restartPolicy enabled and exits non-zero after the attempt period; read DescribeTasks (cause 1).
2. RunTask a revision with dockerLabels and curl ECS_CONTAINER_METADATA_URI_V4 from the container (cause 2); RegisterTaskDefinition with a dockerLabel key under com.amazonaws.ecs. (cause 3).
3. RunTask an awsvpc revision with systemControls on one container and read the sysctl from its sibling (cause 4); with linuxParameters.initProcessEnabled check PID 1 (cause 5); StopTask a container that traps SIGTERM (cause 6).
4. CreateService on a revision with a dependsOn SUCCESS on a failing init container and read runningCount (cause 7).
5. Roll out a BLUE_GREEN deployment with bakeTimeInMinutes and time its completion (cause 8); roll out the deferred/early-success strategy and poll DescribeServiceDeployments (cause 9).
6. RunTask with and without enableFaultInjection and drive the task fault endpoint (start latency, start packet-loss while it runs, stop) (cause 10).
