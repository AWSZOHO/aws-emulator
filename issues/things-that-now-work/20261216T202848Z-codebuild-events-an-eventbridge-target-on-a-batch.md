Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__events.eventbridge-target-on-batch-project-starts-a-plain-build-and-no-batch
Issue-Key: codebuild__events.eventbridge-target-on-batch-project-starts-a-plain-build-and-no-batch|run#28|AssertionError|raise AssertionError(f"the event started no build of the project within {cap:.0f}s")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# codebuild__events: an EventBridge target on a batch-enabled CodeBuild project starts no build at all

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: an event delivered to a CodeBuild project target does not start a build.

AWS: recorded behavior only. A rule whose target is a CodeBuild project ARN invokes StartBuild (never StartBuildBatch, even when the project has a batch configuration) when a matching event is put, so ListBuildsForProject shows a new build for that project within seconds of the event, and BatchGetBuildBatches shows no batch.

Emulator: no build appears for the project at all — 'the event started no build of the project within 5s' — so neither the positive (a plain build started) nor the negative (no batch started) half of the contract can be observed.

Why: a client that wires CI onto an event (a schedule, a repository change, a custom bus event) gets no build; the target silently drops the event.

Fix: the EventBridge target dispatcher's CodeBuild target type — a target whose Arn is a codebuild project must invoke StartBuild on delivery.

Traces: the failing check below.

## Evidence
Expected: within seconds of PutEvents a new build for the project exists (ListBuildsForProject) and no build batch exists.
Actual: AssertionError: the event started no build of the project within 5s.

## Steps to Reproduce
1. CreateProject with a buildBatchConfig.
2. PutRule with a pattern matching a custom source and PutTargets with the project ARN plus an events-assumable role.
3. PutEvents a matching event and poll ListBuildsForProject — no build is ever started.
