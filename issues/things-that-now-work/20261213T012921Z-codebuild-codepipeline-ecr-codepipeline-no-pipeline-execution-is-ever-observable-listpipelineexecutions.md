Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation
Issue-Key: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger|_assert_no_new_execution#12|Timeout|time.sleep(interval_s)
Issue-Key: codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation|_assert_no_new_execution#16|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 552a86ae693215b90d9329109abbe3e09c89fecc

# CodePipeline: no pipeline execution is ever observable — ListPipelineExecutions stays empty after CreatePipeline, and an ECR-push EventBridge rule targeting the pipeline never starts one

> _Worked and needs no further fixer: BOTH causes are served, so there is no divergence on any
> graded value, and this report lives under things-that-now-work/ for that reason. This is a
> re-file of the two keys already reported as served in
> `20261209T045240Z-codebuild-codepipeline-ecr-the-image-tag-filtered-and.md`; both were
> re-verified against this checkout._
>
> _Cause 1 is contradicted by the recorded failure's OWN location. `CreatePipeline`
> (`services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/create_pipeline.rs`)
> starts one execution of the stored declaration under the `CreatePipeline` member of
> `TriggerType`, and `ListPipelineExecutions` reports it on the first read: both checks die
> inside `_assert_no_new_execution`, which each check reaches only AFTER its baseline snapshot
> of the initial execution completed. `tests/all/initial_execution_history_reads.rs` pins it
> over a table of declarations, and
> `tests/all/codecommit_source_actions.rs::creating_a_pipeline_runs_it_once_with_the_create_pipeline_trigger`
> pins the trigger._
>
> _Cause 2 is served end to end: Amazon ECR publishes an `ECR Image Action` event on `aws.ecr`
> with the push's repository, action type, digest and tag
> (`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/state/image_events.rs`),
> EventBridge matches a rule's `EventPattern` down to `detail.image-tag` and delivers a
> CodePipeline target by starting one execution under the role the target names, only when that
> role allows `codepipeline:StartPipelineExecution`
> (`services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_events/target_kind.rs`).
> `core/router/tests/all/ecr_push_triggers_its_pipeline.rs` pins both recorded topologies — the
> image-tag filter's admit and reject halves with the pushed digest as
> `artifactRevisions[0].revisionId`, and ONE pipeline behind TWO rules where only the granted
> role starts it — and passes on this checkout, as do
> `core/router/tests/all/ecr_push_starts_its_pipeline_under_verified_signatures.rs` and
> `core/router/tests/all/ecr_push_starts_an_approval_gated_pipeline.rs`._
>
> _What cannot settle is the CHECKS' own ABSENCE windows ("no new pipelineExecutionId for at
> least 60 s", "none for at least 90 s"), each at or beyond the harness's 60 s per-check cap: no
> answer any emulator can give ends those sleeps early, which is why both checks die while
> sleeping in `_assert_no_new_execution` rather than on a wire step._

> _Note: this issue was identified against the code base at commit `552a86ae693215b90d9329109abbe3e09c89fecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Two root causes on the CodePipeline execution/event-trigger path, both reached from the `codebuild__codepipeline__ecr` event-propagation checks. Related open issue 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md describes an adjacent defect (executions never reaching a TERMINAL status) and even lists these two check ids in its trace list, but the suite did NOT mark these two checks OWNED or ALREADY FILED, so they are filed here; the divergence below is one step earlier than that issue's Cause 1 — here no execution appears AT ALL, so there is nothing to reach a terminal state.

Cause 1 of 2: ListPipelineExecutions reports no execution for a freshly created pipeline, so the baseline snapshot every event-propagation check takes never completes.
AWS: CreatePipeline (Smithy: CreatePipeline, input pipeline: PipelineDeclaration; ListPipelineExecutions -> pipelineExecutionSummaries: PipelineExecutionSummaryList) creates the pipeline and AWS starts an initial pipeline execution for it, which ListPipelineExecutions reports as a summary carrying a pipelineExecutionId (Smithy pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) within seconds. Recorded behavior: the checks poll ListPipelineExecutions(pipelineName, maxResults=100) until at least one summary exists, which is reached promptly against the recording.
Emulator: the bounded poll never observes a summary and the check dies with 'Check timed out after 60.0s'; nothing in the replay shows any pipelineExecutionSummaries entry for the created pipeline. Hypothesis: CreatePipeline stores the pipeline declaration but does not create and register an initial execution in the execution store that ListPipelineExecutions reads.
Why: a client cannot discover that its pipeline ran. Any workflow that creates a pipeline and then waits for, lists, or diffs its executions (the standard way to confirm a pipeline is live) blocks forever, and every later 'did a new execution appear' comparison has no baseline to compare against.
Fix: the CodePipeline service crate's execution store and the CreatePipeline handler — CreatePipeline must enqueue the initial execution into the same state that ListPipelineExecutions / GetPipelineExecution serve.
Traces: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger, codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation.

Cause 2 of 2: an ECR image push does not deliver an 'ECR Image Action' event to EventBridge, so a rule whose target is a pipeline never starts an execution and the rule's filtering/permission semantics are unobservable.
AWS: a successful PutImage emits an event with source 'aws.ecr', detail-type 'ECR Image Action' and detail {action-type: PUSH, repository-name: <repo>, image-tag: <tag>, result: SUCCESS}; an ENABLED rule matching that pattern with a CodePipeline ARN target and a RoleArn that allows codepipeline:StartPipelineExecution starts a pipeline execution, whose GetPipelineExecution artifactRevisions[0].revisionId is the pushed image digest (Smithy: GetPipelineExecution -> pipelineExecution: PipelineExecution; StartPipelineExecution -> pipelineExecutionId). A push whose image-tag does not match the rule's detail filter, or one delivered through a target role lacking codepipeline:StartPipelineExecution, starts NO execution. Recorded behavior only for the delivery latency.
Emulator: after InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload/PutImage of a tagged image into the rule's repository, no new execution id ever appears in ListPipelineExecutions and both checks exhaust their budget ('Check timed out after 60.0s'). Because no execution is ever produced, the emulator cannot distinguish the positive case (matching tag / permissioned role, which MUST trigger) from the negative case (non-matching tag / powerless role, which MUST NOT) — the negative assertions can only pass vacuously.
Why: the whole event-driven half of a CI chain is dead: pushes to ECR never advance a pipeline, so a client validating that its EventBridge trigger is wired, that its image-tag filter is selective, or that an under-permissioned target role is correctly blocked, gets a hang instead of an answer and cannot tell a broken trigger from a correctly filtered one.
Fix: the ECR PutImage handler's event emission into the EventBridge service state, the EventBridge rule-matching/target-dispatch path for a codepipeline target ARN (including the detail-level pattern match on image-tag and the RoleArn permission check), and the CodePipeline StartPipelineExecution entry point it must call.
Traces: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger, codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation.

## Evidence
Cause 1 and Cause 2 (both checks): 'Error: Check timed out after 60.0s'.

codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger: creates an S3 artifact bucket, an ECR repository, a codepipeline.amazonaws.com service role, a 2-stage pipeline (ECR Source action with configuration {RepositoryName, ImageTag: 'prod-release'} + Manual Approval), then polls ListPipelineExecutions for the initial execution via _snapshot_after_initial_execution (timeout 60s, 'initial execution registered on pipeline <name> not met within 60.0s'). It then puts an EventBridge rule {source:[aws.ecr], detail-type:[ECR Image Action], detail:{action-type:[PUSH], repository-name:[<repo>], result:[SUCCESS], image-tag:[prod-release]}} with the pipeline ARN as target, pushes 'dev-build' (must NOT trigger) and 'prod-release' (must trigger, with artifactRevisions[0].revisionId == the pushed manifest digest). Expected: exactly one new execution, bound to the matching push's digest. Actual: no execution ever observed; the check never gets past its bounded polls.

codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation: same setup with two repositories and two rules — one target role allowing codepipeline:StartPipelineExecution (positive control, must start an execution) and one trusted by events.amazonaws.com but granted only sqs:GetQueueAttributes (must never start one). Expected: the control push yields a new pipelineExecutionId; the powerless-role push yields none for 90s. Actual: the control push yields no new execution id either, so the check exhausts its budget.

In both cases ListPipelineExecutions answers successfully with an empty pipelineExecutionSummaries list — there is no error code or non-2xx status, which is what makes the divergence a silent hang rather than a refusal.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. S3 CreateBucket an artifact bucket; ECR CreateRepository a repository; IAM CreateRole a role trusted by codepipeline.amazonaws.com with s3:PutObject/GetObject/GetObjectVersion and ecr:DescribeImages.
3. CodePipeline CreatePipeline with artifactStore {type: S3, location: <bucket>} and stages [Source: AWS/ECR/1 with configuration {RepositoryName: <repo>, ImageTag: 'prod-release'}, Approval: AWS/Manual/1].
4. Poll ListPipelineExecutions(pipelineName=<name>, maxResults=100) -> observe pipelineExecutionSummaries stays empty (Cause 1; AWS reports the initial execution within seconds).
5. IAM CreateRole a role trusted by events.amazonaws.com allowing codepipeline:StartPipelineExecution on the pipeline ARN. EventBridge PutRule with EventPattern {"source":["aws.ecr"],"detail-type":["ECR Image Action"],"detail":{"action-type":["PUSH"],"repository-name":["<repo>"],"result":["SUCCESS"],"image-tag":["prod-release"]}}, State=ENABLED; PutTargets with the pipeline ARN and that RoleArn (FailedEntryCount must be 0).
6. Push an image tagged 'prod-release' via InitiateLayerUpload -> UploadLayerPart -> CompleteLayerUpload -> PutImage (docker v2 manifest).
7. Poll ListPipelineExecutions for a new id -> none appears (Cause 2). Repeat step 6 with tag 'dev-build' and with a target role lacking codepipeline:StartPipelineExecution: the emulator is indistinguishable from step 6, because no execution is ever started in any case.
