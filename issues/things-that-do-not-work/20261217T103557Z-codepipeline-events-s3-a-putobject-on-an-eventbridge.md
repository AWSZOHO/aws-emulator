Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event
Issue-Key: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version|_warm_up#27|AssertionError|raise AssertionError("no write to the event-enabled source bucket started an execution")
Issue-Key: codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event|_warm_up#5|AssertionError|raise AssertionError("no write to the event-enabled source bucket started an execution")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: c1330dbdefb2461ca3ea78227e4f2ec870ce2734

# codepipeline__events__s3: a PutObject on an EventBridge-enabled source bucket never starts a pipeline execution — no CloudWatchEvent-triggered execution is ever recorded

> _Note: this issue was identified against the code base at commit `c1330dbdefb2461ca3ea78227e4f2ec870ce2734`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: the S3 "Object Created" -> EventBridge rule -> CodePipeline target path never starts a pipeline execution, so no execution with trigger.triggerType "CloudWatchEvent" ever appears.

AWS: a bucket with NotificationConfiguration.EventBridgeConfiguration = {} publishes S3 "Object Created" events (source "aws.s3") to the account's default event bus. An EventBridge rule matching {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[<bucket>]},"object":{"key":[<key>]}}} whose target Arn is a pipeline ARN and whose RoleArn grants codepipeline:StartPipelineExecution on that pipeline causes EventBridge to call StartPipelineExecution for every matching write. Smithy (codepipeline): ExecutionTrigger.triggerType is an enum whose values include "CloudWatchEvent", and ExecutionTrigger.triggerDetail (@length 0..1024) carries "detail related to the event that started a pipeline execution" — for a rule-started execution that detail names the rule that started it. ListPipelineExecutions then reports a pipelineExecutionSummary whose trigger.triggerType == "CloudWatchEvent", whose sourceRevisions/revisionId is the object version just written, and whose pipelineExecutionId differs from the CreatePipeline-triggered execution; GetPipelineExecution reports artifactRevisions for the source output artifact at that same version. Timing is recorded behavior only: S3 begins publishing a bucket's events roughly five minutes after EventBridge notifications are enabled, with no state to poll, which is why the check rewrites the key up to ten times.

Emulator: PutRule and PutTargets both succeed (PutTargets returns FailedEntryCount 0, so the pipeline target and its role are accepted), and the CreatePipeline-triggered execution IS recorded for the first object version — but after up to ten PutObject writes of the same key, each followed by ~50 s of ListPipelineExecutions polling, not one execution with trigger.triggerType == "CloudWatchEvent" and a non-empty sourceRevisions ever appears. Both checks in this service abort in the same warm-up helper with "no write to the event-enabled source bucket started an execution", so neither the version-pinning assertion nor the triggerDetail/artifactRevisions assertions beyond it are ever reached.

Why: event-driven S3 sources are the AWS-recommended replacement for PollForSourceChanges (the check declares PollForSourceChanges "false", exactly as the CodePipeline S3-source-events guide prescribes). On the emulator such a pipeline only ever runs the one execution CreatePipeline makes: every subsequent artifact upload is silently ignored. A client sees uploads land in the bucket and the pipeline sit idle forever, with no error anywhere to explain it, and any CI/CD flow or test that waits for a build after an upload hangs rather than failing.

Fix: the EventBridge rule-target dispatch path for a target whose Arn is a CodePipeline pipeline (the events target invoker and its role resolution) together with codepipeline's recording of an externally-started execution — the started execution must be stored with trigger.triggerType "CloudWatchEvent", trigger.triggerDetail naming the rule, and the source revision resolved to the object version that triggered it. Also verify S3 actually publishes "Object Created" to the default bus for a bucket with EventBridgeConfiguration enabled, since that is upstream of the same path. An open issue, 20261216T210933Z-codebuild-codepipeline-ecr-an-ecr-image-push-still--r2.md, reports the same shape for an ECR push starting a pipeline through its EventBridge rule; it does not carry these checks' replay keys, so this is filed separately and names it.

Traces: see trace_ids.

## Evidence
Checks (both verdict: mismatch), both failing at the same helper:
- codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version
    File "check_...s3_put_object_event_starts_the_pipeline_on_the_written_version.py", line 231, in run -> _warm_up(ctx, s3, cp, pipeline, source)
    line 152, in _warm_up -> AssertionError: no write to the event-enabled source bucket started an execution
- codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event
    File "check_...updated_pipeline_from_stripped_get_output_runs_on_the_next_s3_event.py", line 214, in _estate -> _warm_up(...)
    line 152, in _warm_up -> AssertionError: no write to the event-enabled source bucket started an execution

Expected (AWS): within the warm-up budget, ListPipelineExecutions(pipelineName=<pipeline>) contains at least one summary with trigger.triggerType == "CloudWatchEvent" and a non-empty sourceRevisions[0].revisionId; for the subsequent write, a NEW such summary whose revisionId equals the VersionId returned by that PutObject, whose pipelineExecutionId differs from the CreatePipeline execution's, and whose trigger.triggerDetail contains the rule name; GetPipelineExecution(...).pipelineExecution.artifactRevisions == {("Bundle", <that version>)}.

Actual (emulator): ListPipelineExecutions reports only the CreatePipeline-triggered execution. Ten PutObject writes, each polled for ~50 s (total up to the 900 s check budget), produce no CloudWatchEvent-triggered execution at all. PutRule succeeded and PutTargets returned FailedEntryCount == 0, so the refusal is not at configuration time — the event simply never results in StartPipelineExecution.

## Steps to Reproduce
1. CreateBucket <source> (versioning Enabled) and CreateBucket <artifacts> (versioning Enabled).
2. PutBucketNotificationConfiguration Bucket=<source> NotificationConfiguration={"EventBridgeConfiguration": {}}.
3. PutObject Bucket=<source> Key=release/bundle.zip -> note VersionId v1.
4. Create an IAM role trusted by codepipeline.amazonaws.com with s3 read/write on both buckets, and an IAM role trusted by events.amazonaws.com with codepipeline:StartPipelineExecution on arn:aws:codepipeline:<region>:<account>:<pipeline>.
5. CreatePipeline: pipelineType V2, executionMode PARALLEL, artifactStore S3 <artifacts>, Source stage with an AWS/S3 Source action configured S3Bucket=<source>, S3ObjectKey=release/bundle.zip, PollForSourceChanges="false", outputArtifacts [Bundle]; plus a Manual Approval stage.
6. Confirm the CreatePipeline-triggered execution exists on version v1 (it does).
7. PutRule Name=<rule> EventPattern={"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":["<source>"]},"object":{"key":["release/bundle.zip"]}}} State=ENABLED; PutTargets Rule=<rule> Targets=[{Id: pipeline, Arn: <pipeline ARN>, RoleArn: <events role>}] -> FailedEntryCount 0.
8. PutObject Bucket=<source> Key=release/bundle.zip again; poll ListPipelineExecutions(pipelineName=<pipeline>).
9. Observe: no summary ever has trigger.triggerType == "CloudWatchEvent"; repeating step 8 ten times changes nothing.
