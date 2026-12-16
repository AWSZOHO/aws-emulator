Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event
Issue-Key: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version|_await_creation_run#19|AssertionError|assert found, f"no CreatePipeline execution sourced the first version: {_executions(cp, name)!r}"
Issue-Key: codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event|_await_creation_run#5|AssertionError|assert found, f"no CreatePipeline execution sourced the first version: {_executions(cp, name)!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# codepipeline__events__s3: the CreatePipeline execution reports no sourceRevisions, so the S3 source version it ran on is unknowable

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipeline

## Description
Cause 1 of 1: the pipeline execution CodePipeline starts on CreatePipeline carries an empty sourceRevisions list.

AWS: recorded behavior only. CreatePipeline starts one execution with trigger.triggerType 'CreatePipeline'; ListPipelineExecutions reports that execution with a sourceRevisions entry for the S3 source action naming the object version it read (actionName, revisionId = the S3 version id, revisionSummary/revisionUrl), so a caller can tell which object version the run sourced.

Emulator: the execution is listed with 'sourceRevisions': [] (status InProgress, trigger CreatePipeline), so no run can be attributed to the written object version — 'no CreatePipeline execution sourced the first version'. Both the create-time run and the later run of an updated pipeline fail on the same empty list.

Why: a client that correlates an execution with the artifact version it built — the documented way to answer 'which commit/object is in this run' — gets nothing, and cannot distinguish the creation run from a run triggered by a later S3 event.

Fix: the pipeline-execution record and its source-action resolution (populate sourceRevisions from the S3 source action's resolved object version) in the codepipeline crate's execution start path.

Traces: the two failing checks below.

## Evidence
Expected: a CreatePipeline-triggered execution whose sourceRevisions name the first written S3 object version.
Actual: AssertionError: no CreatePipeline execution sourced the first version: [{'pipelineExecutionId': ..., 'status': 'InProgress', 'sourceRevisions': [], 'trigger': {'triggerType': 'CreatePipeline', ...}, ...}] (same empty list in both checks).

## Steps to Reproduce
1. Create a versioned S3 bucket and put an object (note its VersionId).
2. CreatePipeline with an S3 source action on that bucket/key and a trivial downstream stage.
3. ListPipelineExecutions and inspect sourceRevisions of the CreatePipeline-triggered execution — it is empty.
