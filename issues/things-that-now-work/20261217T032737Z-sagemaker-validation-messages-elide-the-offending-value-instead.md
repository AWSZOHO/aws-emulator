Issue-Source: trace-sweep-divergence
Issue-Trace: context-describe-name-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: context-describe-name-length-edge pipeline-delete-name-and-token-length-edges sagemaker-create-model-package-group-length-edges sagemaker-describe-trial-component-name-or-arn-length-edge sagemaker-hub-name-and-description-length-edges sagemaker-list-artifacts-filter-length-edges sagemaker-describe-feature-group-length-edges sagemaker-describe-pipeline-name-and-alias-length-edge transform-job-list-filter-and-token-length-edge
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeContext|4xx->4xx|$.message
Issue-Key: sagemaker|DeletePipeline|4xx->4xx|$.message
Issue-Key: sagemaker|CreateModelPackageGroup|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeTrialComponent|4xx->4xx|$.message
Issue-Key: sagemaker|CreateHub|4xx->4xx|$.message
Issue-Key: sagemaker|ListArtifacts|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeFeatureGroup|4xx->4xx|$.message
Issue-Key: sagemaker|DescribePipeline|4xx->4xx|$.message
Issue-Key: sagemaker|ListTransformJobs|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a

# SageMaker validation messages elide the offending value instead of echoing it in full

> _Note: this issue was identified against the code base at commit `e5052b3ec8230b5fd4eda6ed9ea38a201c87c22a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContext

## Description
9 net-new causes, one shared fault. SageMaker renders constraint violations as `N validation error(s) detected: Value '<the request's value>' at '<memberName>' failed to satisfy constraint: <clause>` and ALWAYS echoes the rejected value in full, however long it is. The emulator's renderer instead cuts the value at ~250 characters and appends a byte-count marker of the form `... [<N> bytes]`. The fixed text of the message ('N validation error(s) detected: ', "Value '", "' at '", "' failed to satisfy constraint: ", 'Member must have length less than or equal to <max>', 'Member must satisfy regular expression pattern: <pattern>') is correct, the member name is correct, the HTTP status (400) and the error code (ValidationException) are correct; the ONLY divergence is that the value - which is a variable part taken verbatim from the request - is elided. Because the request values in these cases are by construction just past the modeled @length bound, the elision is visible on every over-length refusal. Fix for all nine: the shared validation-message renderer that formats the `Value '...' at '...'` clause must interpolate the request value verbatim with no length cap and no byte-count suffix; the per-operation handlers below only feed it.

Cause 1 of 9: DescribeContext.
AWS: Smithy: DescribeContext.ContextName targets ContextNameOrArn with @length min 1 max 256 and @pattern ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:context\/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,119})$. A 257-character name breaks both, so AWS answers 400 ValidationException with TWO clauses: "2 validation errors detected: Value '<contextName>' at 'contextName' failed to satisfy constraint: Member must have length less than or equal to 256; Value '<contextName>' at 'contextName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:context\/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,119})", with <contextName> being the full request value in both clauses.
Emulator: the same two clauses, but each value is cut after ~250 characters and closed with `... [257 bytes]`.
Why: a client that parses the message to recover which value it sent (or that diffs the message against AWS's) sees a truncated, byte-annotated string that never appears in a real response.
Fix: the shared constraint-message renderer feeding DescribeContext's input validation.
Traces: context-describe-name-length-edge#task#1.

Cause 2 of 9: DeletePipeline.
AWS: Smithy: DeletePipeline.PipelineName targets PipelineName @length min 1 max 256. A 257-character name gives 400 ValidationException "1 validation error detected: Value '<pipelineName>' at 'pipelineName' failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: identical except the value ends `...735dd66b2... [257 bytes]`.
Why: as above.
Fix: the shared constraint-message renderer feeding DeletePipeline's input validation.
Traces: pipeline-delete-name-and-token-length-edges#task#1.

Cause 3 of 9: CreateModelPackageGroup.
AWS: Smithy: CreateModelPackageGroup.ModelPackageGroupDescription targets EntityDescription @length min 0 max 1024. A 1025-character description gives 400 ValidationException "1 validation error detected: Value '<modelPackageGroupDescription>' at 'modelPackageGroupDescription' failed to satisfy constraint: Member must have length less than or equal to 1024".
Emulator: the value is cut after ~250 characters and closed with `... [1025 bytes]`.
Why: as above.
Fix: the shared constraint-message renderer feeding CreateModelPackageGroup's input validation.
Traces: sagemaker-create-model-package-group-length-edges#task#2.

Cause 4 of 9: DescribeTrialComponent.
AWS: Smithy: DescribeTrialComponent.TrialComponentName targets ExperimentEntityNameOrArn @length min 1 max 256. A 257-character ARN-form value gives 400 ValidationException "1 validation error detected: Value '<trialComponentName>' at 'trialComponentName' failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: the value is cut and closed with `... [257 bytes]`.
Why: as above.
Fix: the shared constraint-message renderer feeding DescribeTrialComponent's input validation.
Traces: sagemaker-describe-trial-component-name-or-arn-length-edge#task#1.

Cause 5 of 9: CreateHub.
AWS: Smithy: CreateHub.HubDescription targets HubDescription @length min 0 max 1023. A 1024-character description gives 400 ValidationException "1 validation error detected: Value '<hubDescription>' at 'hubDescription' failed to satisfy constraint: Member must have length less than or equal to 1023".
Emulator: the value is cut and closed with `... [1024 bytes]`.
Why: as above.
Fix: the shared constraint-message renderer feeding CreateHub's input validation.
Traces: sagemaker-hub-name-and-description-length-edges#task#4.

Cause 6 of 9: ListArtifacts.
AWS: Smithy: ListArtifacts.ArtifactType targets String256 @length min 0 max 256. A 257-character filter value gives 400 ValidationException "1 validation error detected: Value '<artifactType>' at 'artifactType' failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: the value is cut and closed with `... [257 bytes]`.
Why: as above.
Fix: the shared constraint-message renderer feeding ListArtifacts' input validation.
Traces: sagemaker-list-artifacts-filter-length-edges#task#3 (same cluster: #task#5).

Cause 7 of 9: DescribeFeatureGroup, over-length input.
AWS: Smithy: DescribeFeatureGroup.FeatureGroupName targets FeatureGroupNameOrArn @length min 1 max 256, NextToken @length min 0 max 8192. The recording is a 400 ValidationException whose message echoes the full over-long value in the same `Value '...' at '...' failed to satisfy constraint: ...` form.
Emulator: 400 with the same error code but a diverging $.message; the replay report clips its detail before the emulator's text because the recorded value alone exceeds the detail budget. Hypothesis: the same value elision as causes 1-6, since $.message is the only diverging key and the status and error code match.
Why: as above.
Fix: the shared constraint-message renderer feeding DescribeFeatureGroup's input validation.
Traces: sagemaker-describe-feature-group-length-edges#task#2 (same cluster: #task#3).

Cause 8 of 9: DescribePipeline, over-length ARN-form name.
AWS: Smithy: DescribePipeline.PipelineName targets PipelineNameOrArn @length min 1 max 2048. The recording is a 400 ValidationException echoing the full `arn:aws:sagemaker::000000000000:pipeline/aaaa...` value in the `Value '...' at '...'` clause.
Emulator: 400, $.message diverges; the report's detail is clipped before the emulator's text for the same reason as cause 7. Hypothesis: the same value elision.
Why: as above.
Fix: the shared constraint-message renderer feeding DescribePipeline's input validation.
Traces: sagemaker-describe-pipeline-name-and-alias-length-edge#task#1.

Cause 9 of 9: ListTransformJobs, over-length NextToken/filter.
AWS: Smithy: ListTransformJobs.NextToken @length min 0 max 8192, NameContains @length min 0 max 63 @pattern ^[a-zA-Z0-9\-]+$. The recording is a 400 ValidationException echoing the full 'AAAA...' value.
Emulator: 400, $.message diverges; detail clipped as above. Hypothesis: the same value elision.
Why: as above.
Fix: the shared constraint-message renderer feeding ListTransformJobs' input validation.
Traces: transform-job-list-filter-and-token-length-edge#task#3 (same cluster: #task#4).

## Evidence
Cause 1 (context-describe-name-length-edge#task#1, DescribeContext, 400 -> 400, key $.message):
  expected: "2 validation errors detected: Value 'sim2real-probe-context-name-at-the-longest-allowed-size-...abcdefghijklmnopq' at 'contextName' failed to satisfy constraint: Member must have length less than or equal to 256; Value '<same full value>' at 'contextName' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:context\/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,119})"
  actual:   same text but each value reads "...abcdefghijklmnop... [257 bytes]"
Cause 2 (pipeline-delete-name-and-token-length-edges#task#1, DeletePipeline): expected value ends '...735dd66b20'; actual ends '...735dd66b2... [257 bytes]'.
Cause 3 (sagemaker-create-model-package-group-length-edges#task#2, CreateModelPackageGroup): expected echoes all 1025 chars of 'Model group length edge ...'; actual ends 'Model group leng... [1025 bytes]'.
Cause 4 (sagemaker-describe-trial-component-name-or-arn-length-edge#task#1, DescribeTrialComponent): expected ends '...a40e57a341cdd'; actual ends '...a40e57a341cd... [257 bytes]'.
Cause 5 (sagemaker-hub-name-and-description-length-edges#task#4, CreateHub): expected echoes all 1024 'Edge' repetitions; actual ends 'EdgeEdge... [1024 bytes]'.
Cause 6 (sagemaker-list-artifacts-filter-length-edges#task#3, ListArtifacts): expected ends '...ttt'; actual ends '...tt... [257 bytes]'.
Causes 7-9 (sagemaker-describe-feature-group-length-edges#task#2 DescribeFeatureGroup; sagemaker-describe-pipeline-name-and-alias-length-edge#task#1 DescribePipeline; transform-job-list-filter-and-token-length-edge#task#3 ListTransformJobs): verdict mismatch, status 400 -> 400, sole diverging key $.message; the recorded AWS message echoes the full over-long value.

## Steps to Reproduce
1. Replay fixture context-describe-name-length-edge step task#1: call DescribeContext with a ContextName of 257 characters. Compare the response's $.message to the recorded one - the emulator cuts each echoed value and appends '... [257 bytes]'.
2. Repeat for the other eight bundled bindings: pipeline-delete-name-and-token-length-edges#task#1 (DeletePipeline, 257-char PipelineName), sagemaker-create-model-package-group-length-edges#task#2 (CreateModelPackageGroup, 1025-char description), sagemaker-describe-trial-component-name-or-arn-length-edge#task#1, sagemaker-hub-name-and-description-length-edges#task#4 (1024-char HubDescription), sagemaker-list-artifacts-filter-length-edges#task#3, sagemaker-describe-feature-group-length-edges#task#2, sagemaker-describe-pipeline-name-and-alias-length-edge#task#1, transform-job-list-filter-and-token-length-edge#task#3.
3. In every case the status is 400 and the error code matches; only $.message differs, by the elision of the echoed request value.
