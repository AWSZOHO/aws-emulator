Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory
Issue-Key: batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory|_wait_for#24|AssertionError|raise AssertionError(f"{what} did not happen within {limit:.0f}s; last read {value!r}")
Issue-Key: batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory|_wait_for#25|AssertionError|raise AssertionError(f"{what} did not happen within {limit:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch__ecs: a Batch-managed compute environment registers no ECS container instance, so no instance-level memory accounting is ever observable

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
Cause 1 of 1: the ECS cluster Batch runs for a managed EC2 compute environment never gains a connected container instance.
AWS: when a managed EC2 compute environment scales out, the instance it launches registers with the ECS cluster Batch created for the environment: ListContainerInstances/DescribeContainerInstances report one ACTIVE, connected container instance whose registeredResources reflect the instance's memory minus the ECS agent's reserved MiB (the `ECS_RESERVED_MEMORY` setting), and remainingResources drop while a placed job's task holds that memory.
Emulator: no container instance ever appears — the checks poll the cluster's container-instance list and keep reading an empty list until their budget expires, so neither the reserved-memory subtraction nor the memory-based placement hold-off can be observed.
Why: every client that reasons about Batch capacity through ECS (reading registered/remaining resources, waiting for an instance to connect before submitting, sizing jobs against instance memory) sees an empty cluster behind a VALID compute environment.
Fix: the compute-environment scale-out path that launches the instance and registers it as an ECS container instance (its state and the ECS cluster projection).
Traces: the two checks below, which both fail on the same read.

## Evidence
Both checks fail identically: AssertionError: one connected container instance did not happen within 15s; last read [] — batch__ecs.batch-ecs-reserved-memory-setting-removes-its-mib-from-registered-memory (expects registeredResources MEMORY = instance memory − reserved MiB) and batch__ecs.batch-job-not-placed-while-running-job-holds-instance-memory (expects an idle connected instance first, then a second job held while the first job's task holds the memory).

## Steps to Reproduce
Replay the two checks in trace_ids: create a managed EC2 Batch compute environment (one with ECS_RESERVED_MEMORY set through its launch template user data), attach a job queue, and poll ecs.list_container_instances/describe_container_instances on the cluster Batch created for the environment.
