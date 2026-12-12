Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-run-task-started-by-accepts-long-and-mixed-charset-values
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeTasks|2xx->2xx|$.tasks[*].containers[*].imageDigest
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 2d1ae36b696b3e2e9672cb8a0b78e4e57da321ab

# ECS DescribeTasks reports a constant container imageDigest unrelated to the image the task definition names

> _Note: this issue was identified against the code base at commit `2d1ae36b696b3e2e9672cb8a0b78e4e57da321ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
ONE net-new ECS cause found by the wire replay of this checkout. It is the only divergence cluster in the corpus that is neither blocked by an unimplemented-operation stub (stub_path empty) nor owned by an open issue's replay key (owned_by empty); all 40 other clusters are already owned by open issues.

Cause 1 of 1: DescribeTasks serves a container imageDigest that is a fixed stand-in rather than the manifest digest of the image the container definition references.
AWS: Smithy com.amazonaws.ecs#Container.imageDigest, documented as 'The container image manifest digest.' The model adds no constraint, pattern or enum, so beyond that sentence this is recorded behavior only: the digest is the sha256 manifest digest of the image the container actually ran, i.e. a deterministic function of that container definition's `image` reference, reported identically on every read of the same task. The corpus asserts this member LITERALLY, unlike the genuinely per-run members in the very same response bodies (task/container ARNs, timestamps), which it records as '<shaped-not-asserted>' — so the harness treats the digest as a derived, reproducible value, not a per-run one. Both sides answer HTTP 200 here; no error code or error message is involved in this cause.
Emulator: answers 200 with a sha256 digest that is the SAME value on every read and for every container, and bears no relation to the container definition's image reference. In this replay the two reads of the one task (task#7 and task#9, one cluster) both returned the identical digest while the recording's digest for that image is a different value — a constant stand-in, not a digest derived from the image.
Why: imageDigest is the member a client pins or compares to decide WHICH image build a running task is on — image-drift detection, rollback gating, deployment provenance, and admission checks that compare a running task's digest against the digest pushed to ECR. Because the emulator's value does not derive from the image reference, every such comparison answers wrongly: two tasks running genuinely different images report the same digest, so drift is never detected and a rollback cannot be verified; and a client that compares the task's digest against the digest it pushed never gets a match.
Fix: imageDigest derivation in the ecs crate — the task/container record written when a task is launched (RunTask/StartTask) and the DescribeTasks serializer that renders Container.imageDigest. Derive the digest deterministically from the container definition's `image` reference so distinct images get distinct digests and repeated reads of one task are stable, instead of emitting a fixed constant.
Traces: ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 (and #task#9, same cluster).

Related: the RESOLVED issue 20261210T160819Z-ecs-mints-daemon-deployment-arns-and-container-image.md described this same defect as its Cause 3, but it is closed and the emulator still serves the identical constant digest observed then, so this cluster is unowned and is re-filed net-new. The open issue 20261210T053416Z-ecs-daemon-deployment-and-task-definition-reads-omit.md reports other ECS read-path omissions but does not carry this cluster's replay key, so it does not cover this step.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 167 fixtures replayed, 1826/1920 steps passed, score 95.1%, 41 divergence clusters. 40 clusters carry a non-empty owned_by (an open issue already holds their replay key); none carries a stub_path. This is the single cluster with owned_by empty.

Cause 1 — ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7, ecs DescribeTasks, expected status 200 / actual status 200 (status and error envelope agree; only the body diverges):
  $.tasks[0].containers[0].imageDigest: value_mismatch — expected the sha256 manifest digest of the image the container definition names (recorded as sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4), got sha256:70de3af0e1849182b820aa52a10e3351b049aad7e61d97d2cf27fee3a59c382f.
  divergence_key: service=ecs|DescribeTasks|status=200->200|keys=$.tasks[0].containers[0].imageDigest
  affected (2 steps, one cluster): ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7, ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#9 — the emulator returns the SAME digest on both reads, which is what identifies it as a constant rather than a per-read artifact.

The literal digest strings are the recording's and the emulator's values for one image; neither hex string is itself the requirement. The requirement is that the digest be the sha256 manifest digest of the container definition's image reference — distinct per image, identical across repeated reads of one task. The emulator's value satisfies the second property and violates the first.

No HTTP status, error code or error message diverged in this cluster.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (whole corpus, no arguments).
2. Replay fixture ecs-run-task-started-by-accepts-long-and-mixed-charset-values up to step task#7: the flow registers a task definition and calls ecs RunTask, then ecs DescribeTasks(cluster=<cluster>, tasks=[<taskArn>]).
3. Read $.tasks[0].containers[0].imageDigest from the task#7 response. The emulator returns a sha256 digest that is not the manifest digest of the image the container definition references.
4. Continue to step task#9, which re-reads the same task with ecs DescribeTasks: the identical digest comes back, confirming it is a fixed constant rather than a value derived from the container's image reference.
5. To see that the value does not vary with the image, run two tasks whose container definitions name different images and compare their imageDigest values — the emulator reports the same digest for both.
6. Re-replay ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 and #task#9 to confirm the fix.
