Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation
Issue-Key: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger|_assert_no_new_execution#12|Timeout|time.sleep(interval_s)
Issue-Key: codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation|_assert_no_new_execution#16|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 7b231beae2b2e9c98f493f19d8a4a070e475f6c2

# codebuild__codepipeline__ecr: an ECR-source pipeline records no pipeline execution at all, so both the EventBridge image-tag filter and the missing-target-permission checks exhaust their 60 s wait

> _Note: this issue was identified against the code base at commit `7b231beae2b2e9c98f493f19d8a4a070e475f6c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
Cause 1 of 1: a CodePipeline pipeline with an ECR source action never registers a pipeline execution, so every bounded wait for one — the initial execution CreatePipeline starts, and the execution an ECR push is meant to trigger through an EventBridge rule — runs to its deadline and the check is killed at 60.0 s.

AWS: CreatePipeline (Smithy: CreatePipeline, input pipeline: PipelineDeclaration, output pipeline) accepts the two-stage ECR-source + Manual-approval declaration and the pipeline starts automatically; that first execution is immediately observable as a PipelineExecutionSummary in ListPipelineExecutions (Smithy: ListPipelineExecutions, output pipelineExecutionSummaries: PipelineExecutionSummaryList, each carrying a pipelineExecutionId matching ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$). Thereafter an ECR PutImage that matches an enabled EventBridge rule (source aws.ecr, detail-type "ECR Image Action", detail action-type PUSH / result SUCCESS / repository-name / image-tag) whose target is the pipeline ARN with a role granting codepipeline:StartPipelineExecution causes a NEW execution id to appear in that list, and GetPipelineExecution reports it with artifactRevisions whose revisionId is the pushed image digest (Smithy: GetPipelineExecution, output pipelineExecution: PipelineExecution). A push whose image-tag does not match the rule's filter, or whose rule target role lacks codepipeline:StartPipelineExecution, must add NO new execution id.

Emulator: ListPipelineExecutions for the freshly created pipeline keeps answering an empty pipelineExecutionSummaries list. The bounded poll waiting for the first execution to register (60 s, interval 3 s) never sees one, so the check never reaches its real assertions and the runner reports 'Check timed out after 60.0s'. Both checks in this cluster die on that same wait: the positive half (a matching-tag push must start an execution tied to that push's digest; a correctly permissioned rule must start one) can never be reached, and the negative half (a mismatched tag / a powerless target role must start none) is vacuous because no execution ever exists to be excluded.

Why: a client cannot observe its pipeline at all — neither the execution CreatePipeline starts nor any execution an ECR push triggers appears in ListPipelineExecutions, so there is nothing to poll, nothing to pass to GetPipelineExecution, and no way to tell a correctly filtered or correctly denied trigger from a trigger path that is simply dead. Both event-driven CI outcomes collapse to the same unobservable state.

Fix: the pipeline-execution record behind CreatePipeline / StartPipelineExecution in the CodePipeline service crate — the execution the pipeline starts on creation must be minted and exposed by ListPipelineExecutions/GetPipelineExecution — together with the ECR -> EventBridge -> StartPipelineExecution delivery path that mints an execution for a matching push (and the target-role authorization check that must suppress one for an unauthorized target).

Related: the open issue 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md describes an adjacent cause (executions not reaching a TERMINAL state) and its recorded replay keys for these two check ids are '_poll_until#8|Timeout', but the suite no longer matches them to it — they now fail as a bare 60.0 s check timeout and were reported un-owned, so they are filed here. What is observable now is stronger than that issue states: no execution is recorded at all, not merely one that fails to terminate.

Traces: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger, codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation.

## Evidence
Both checks: 'Error: Check timed out after 60.0s' with no further frame.

Expected (AWS): after CreatePipeline on a 2-stage pipeline (Source = AWS/ECR provider with RepositoryName + ImageTag, Approval = AWS/Manual), ListPipelineExecutions(pipelineName=<name>, maxResults=100) returns at least one pipelineExecutionSummary within seconds; after a matching PutImage, a further, distinct pipelineExecutionId appears and GetPipelineExecution(pipelineName, pipelineExecutionId) reports artifactRevisions[0].revisionId == the pushed imageDigest.

Actual (emulator): pipelineExecutionSummaries stays empty for the whole 60 s poll ('initial execution registered on pipeline <name>' is never met), so the check is killed before it can push any image or assert on any filter. The earlier recorded replay keys for these same two check ids in 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md name frame '_poll_until#8|Timeout|time.sleep(interval_s)', i.e. exactly this initial-execution poll.

No error code or non-2xx is involved: every API call succeeds, the responses are simply empty of executions. Pipeline names, repository names, role ARNs, image digests and execution ids in any single run are generated per run and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a versioned S3 artifact bucket, an ECR repository, and an IAM role trusted by codepipeline.amazonaws.com with s3:PutObject/GetObject/GetObjectVersion on the bucket and ecr:DescribeImages.
3. CreatePipeline with artifactStore {type: S3, location: <bucket>} and stages [Source: actionTypeId {Source, AWS, ECR, 1} with configuration {RepositoryName: <repo>, ImageTag: "prod-release"}, outputArtifacts [SourceArtifact]; Approval: actionTypeId {Approval, AWS, Manual, 1}].
4. Poll ListPipelineExecutions(pipelineName=<name>, maxResults=100). Observed: pipelineExecutionSummaries is empty indefinitely; expected: the auto-started initial execution within seconds.
5. Create an IAM role trusted by events.amazonaws.com granting codepipeline:StartPipelineExecution on the pipeline ARN; PutRule with pattern {source: [aws.ecr], detail-type: ["ECR Image Action"], detail: {action-type: [PUSH], repository-name: [<repo>], result: [SUCCESS], image-tag: ["prod-release"]}} State=ENABLED, then PutTargets with the pipeline ARN and that RoleArn.
6. Push an image via InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload/PutImage with imageTag "prod-release". Observed: still no execution in ListPipelineExecutions; expected: a new pipelineExecutionId whose GetPipelineExecution artifactRevisions[0].revisionId equals the pushed digest.
7. Repeat step 6 with imageTag "dev-build" and with a target role lacking codepipeline:StartPipelineExecution — these must add no new execution; today that is indistinguishable from step 6 because no execution is ever recorded.
