Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation
Issue-Key: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger|_assert_no_new_execution#12|Timeout|time.sleep(interval_s)
Issue-Key: codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation|_assert_no_new_execution#16|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codebuild__codepipeline__ecr: an ECR image push still starts no pipeline through its EventBridge rule, so both the image-tag-filter and the missing-target-permission differentials reach no verdict

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Cause 1 of 1 — an ECR image push publishes nothing that reaches the EventBridge rule targeting the pipeline, so no pipeline execution is ever started by a push.
AWS: pushing an image to an ECR repository emits an "ECR Image Action" event on the default event bus (detail action-type PUSH, result SUCCESS, with repository-name and image-tag in detail). A rule matching that event with a target of the pipeline calls StartPipelineExecution, so ListPipelineExecutions gains an execution whose trigger is the rule. Both scenarios built on that are differentials: a rule whose event pattern pins one image-tag starts the pipeline only for a push of that tag and not for another, and a rule whose target has no codepipeline:StartPipelineExecution permission starts no execution while the permitted twin does.
Emulator: recorded behavior only — both checks are killed at their 60 s budget having observed no execution at all, so neither the positive control (the matching, permitted push) nor the negative half is reached. Because the positive control never fires, the two differentials are unobservable rather than merely wrong.
Why: EventBridge-driven CI is the normal way an image push triggers a pipeline; with no event delivered, no event-pattern filter and no target-permission check can ever be exercised, and a client waiting for the triggered execution waits forever.
Fix: the ECR push path's event publication to the default event bus (and/or the EventBridge rule's delivery to a codepipeline target). The earlier issue 20261209T045240Z-codebuild-codepipeline-ecr-the-image-tag-filtered-and (marked fixed) claimed exactly these two checks; they still reach no verdict, so whatever was changed did not restore the push-to-pipeline trigger.
Traces: codebuild__codepipeline__ecr.ecr-image-tag-filter-in-eventbridge-rule-controls-pipeline-trigger, codebuild__codepipeline__ecr.missing-eventbridge-target-permission-blocks-pipeline-invocation

## Evidence
Both checks: Error: Check timed out after 60.0s — no assertion was reached, so not one pipeline execution attributable to an ECR push was observed. AWS yields an execution per matching, permitted push (and none for a non-matching tag or an unpermitted target).

## Steps to Reproduce
1. Create an ECR repository, a CodePipeline pipeline, and an EventBridge rule whose event pattern matches source aws.ecr / detail-type 'ECR Image Action' for that repository (in one case pinned to a single image-tag) with the pipeline as target.
2. Push an image whose tag matches the pattern.
3. Poll ListPipelineExecutions for the pipeline — no execution ever appears (expected one started by the rule); repeat with a non-matching tag and with a target lacking codepipeline:StartPipelineExecution to see the differential.
