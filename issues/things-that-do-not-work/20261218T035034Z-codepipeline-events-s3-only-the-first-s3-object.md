Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event
Issue-Key: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version|run#32|AssertionError|assert fresh, (
Issue-Key: codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event|_new_run_on#27|AssertionError|assert fresh, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3
Issue-Commit: d94e039672f19a352a48e25a57544b0da35c2364

# codepipeline__events__s3: only the FIRST S3 'Object Created' event ever starts a pipeline execution — every later write of the same key starts none

> _Note: this issue was identified against the code base at commit `d94e039672f19a352a48e25a57544b0da35c2364`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: an event-driven S3 source starts a pipeline execution once and then stops — after one CloudWatchEvent-triggered execution exists, no further PutObject on the EventBridge-enabled source bucket produces another execution that is both trigger.triggerType == "CloudWatchEvent" and carries sourceRevisions. Failing checks: codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version, codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event.

AWS: a bucket whose NotificationConfiguration carries EventBridgeConfiguration = {} publishes an "Object Created" event (source "aws.s3") to the account's default bus for EVERY write of a key, not only the first; a versioned bucket mints a new VersionId per write. A rule matching {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[<bucket>]},"object":{"key":[<key>]}}} whose target Arn is a pipeline ARN and whose RoleArn grants codepipeline:StartPipelineExecution causes EventBridge to call StartPipelineExecution once per matching event. Smithy (codepipeline): ExecutionMode is an enum {QUEUED, SUPERSEDED, PARALLEL} and these pipelines declare PARALLEL, so an execution already in flight (here one held at a Manual Approval action) neither supersedes nor blocks a new one; PipelineExecutionSummary.trigger (ExecutionTrigger) carries triggerType "CloudWatchEvent" and triggerDetail (@length 0..1024) "detail related to the event that started a pipeline execution", naming the rule; PipelineExecutionSummary.sourceRevisions (SourceRevisionList of SourceRevision{actionName required, revisionId @length 1..1500}) is "a list of the source artifact revisions that initiated a pipeline execution", i.e. the object VersionId just written; GetPipelineExecution then reports artifactRevisions for the source output artifact at that same version, and the execution's pipelineVersion is the pipeline version current at the trigger. The five-minute warm-up before S3 begins publishing a bucket's events is recorded behavior only, which is why each check rewrites the key until one write starts an execution before making its real assertion.

Emulator: both checks now get PAST that warm-up — i.e. one CloudWatchEvent-triggered execution with a non-empty sourceRevisions does appear — and then fail on the very next write. After snapshotting the known execution ids and writing the key again (a write that returns a NEW VersionId, asserted distinct from the first), ListPipelineExecutions reports NO new execution with trigger.triggerType == "CloudWatchEvent" and a non-empty sourceRevisions within the 300 s poll: the diagnostic list, built over exactly those new event-started executions, is empty ([]) in both checks, so the emulator produced none of them rather than producing one pinned to the wrong revision. PutRule and PutTargets succeeded (FailedEntryCount 0), and in the second check UpdatePipeline to version 2 succeeded, so nothing is refused at configuration time — the second and later events simply result in no execution.

Why: a client that wires the AWS-recommended event-driven S3 source (PollForSourceChanges "false") sees its pipeline run exactly once and then ignore every subsequent artifact upload, with no error anywhere to explain it. Any CI/CD flow, test, or deployment that uploads a bundle and waits for the resulting execution hangs instead of failing, and a pipeline edited with UpdatePipeline never demonstrates that the next event runs the new version.

Fix: the repeat-delivery path, in whichever of its two layers drops the later events — (a) the S3 notification publisher, which must emit an "Object Created" event to the default bus for every write of a key on an EventBridge-enabled bucket, not just the first; and (b) the EventBridge rule-target invoker for a CodePipeline target together with codepipeline's recording of an externally started execution (crate::state::rule_start / StartPipelineExecution's handler and the admission accounting it calls), which must mint a further execution per invocation under executionMode PARALLEL, carrying triggerType "CloudWatchEvent", triggerDetail naming the rule, and sourceRevisions resolved to the version that triggered it. Hypothesis (stated by neither the model nor the recording): either the object-created publication is de-duplicated per (bucket, key) so an overwrite publishes nothing, or the start is refused/queued because the warm-up execution is still InProgress at the Manual Approval gate, which PARALLEL mode forbids — the first new event-started execution missing entirely, rather than carrying a stale revision, is what points at these. Related: 20261217T103557Z-codepipeline-events-s3-a-putobject-on-an-eventbridge.md (marked fixed) carries these same two check ids and covered the case where NO CloudWatchEvent-triggered execution ever appeared; its fix got the first one working, and the checks now advance past that warm-up assertion and fail at the next write, so the residual behavior is filed here. The open issue 20261216T210933Z-codebuild-codepipeline-ecr-an-ecr-image-push-still--r2.md reports the same shape for an ECR push starting a pipeline through its rule; it does not carry these checks' replay keys, so this is filed separately and names it.

Traces: see trace_ids.

## Evidence
Check codepipeline__events__s3.s3-put-object-event-starts-the-pipeline-on-the-written-version (verdict: mismatch)
  File "check_codepipeline__events__s3_s3_put_object_event_starts_the_pipeline_on_the_written_version.py", line 239, in run
    assert fresh, ...
  AssertionError: no new event-started execution sourced the written version; new ones carried []

Check codepipeline__events__s3.updated-pipeline-from-stripped-get-output-runs-on-the-next-s3-event (verdict: mismatch)
  File "check_...updated_pipeline_from_stripped_get_output_runs_on_the_next_s3_event.py", line 269, in run -> _new_run_on(ctx, cp, pipeline, known, version)
  File "...", line 222, in _new_run_on
    AssertionError: no new event-started execution sourced the expected version; new ones matched it: []

Expected (AWS): after the key is written again, ListPipelineExecutions(pipelineName=<pipeline>) gains a summary whose pipelineExecutionId is not among the previously known ids, whose trigger.triggerType == "CloudWatchEvent", whose trigger.triggerDetail names the rule, and whose sourceRevisions[0].revisionId equals the VersionId that PutObject returned; GetPipelineExecution(...).pipelineExecution.artifactRevisions == {("Bundle", <that version>)} and, in the second check, pipelineExecution.pipelineVersion == 2, with ListActionExecutions for that execution showing the Gate stage action ["ReleaseReview"].

Actual (emulator): the set of NEW executions with triggerType "CloudWatchEvent" and a non-empty sourceRevisions is EMPTY in both checks (the printed per-execution revision comparison list is []), through the full 300 s poll. The warm-up write before it DID yield such an execution, so the first event starts a pipeline and every later one starts nothing. PutTargets returned FailedEntryCount == 0 and UpdatePipeline returned version 2, so no refusal is observable on the configuration path; the empty-body put returns a VersionId distinct from the first (asserted), so the write itself landed as a new version.

## Steps to Reproduce
1. CreateBucket <source> and CreateBucket <artifacts>, both with versioning Enabled.
2. PutBucketNotificationConfiguration Bucket=<source> NotificationConfiguration={"EventBridgeConfiguration": {}}.
3. PutObject Bucket=<source> Key=release/bundle.zip -> VersionId v1.
4. Create an IAM role trusted by codepipeline.amazonaws.com with s3 read/write on both buckets, and an IAM role trusted by events.amazonaws.com with codepipeline:StartPipelineExecution on arn:aws:codepipeline:<region>:<account>:<pipeline>.
5. CreatePipeline: pipelineType V2, executionMode PARALLEL, artifactStore S3 <artifacts>, Source stage with an AWS/S3 Source action (S3Bucket=<source>, S3ObjectKey=release/bundle.zip, PollForSourceChanges="false", outputArtifacts [Bundle]) and a second stage with a Manual Approval action.
6. PutRule Name=<rule> State=ENABLED EventPattern={"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":["<source>"]},"object":{"key":["release/bundle.zip"]}}}; PutTargets Rule=<rule> Targets=[{Id: pipeline, Arn: <pipeline ARN>, RoleArn: <events role>}] -> FailedEntryCount 0.
7. Warm up: PutObject the same key and poll ListPipelineExecutions(pipelineName=<pipeline>) until one summary has trigger.triggerType == "CloudWatchEvent" and a non-empty sourceRevisions. This now succeeds.
8. Snapshot the current pipelineExecutionIds, then PutObject Bucket=<source> Key=release/bundle.zip again -> VersionId v2 (distinct from v1).
9. Poll ListPipelineExecutions for up to 300 s for a summary not in the snapshot with trigger.triggerType == "CloudWatchEvent" and sourceRevisions[0].revisionId == v2.
10. Observe: no such summary ever appears — no new CloudWatchEvent-triggered execution at all. (Variant: between steps 7 and 8, GetPipeline, edit the approval action and UpdatePipeline to version 2; the next write likewise starts nothing, so pipelineVersion 2 is never exercised.)
