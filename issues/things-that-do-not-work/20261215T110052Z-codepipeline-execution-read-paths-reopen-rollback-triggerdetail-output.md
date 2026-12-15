Issue-Source: trace-sweep-divergence
Issue-Trace: put-action-revision-starts-run-on-new-object-version
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: put-action-revision-starts-run-on-new-object-version manual-stage-rollback-to-earlier-run stop-execution-abandons-pending-approval
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputArtifacts[*].s3location.key
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.trigger.triggerDetail
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 7928efb4618bdaefcee99384b220746c2c6cb1ef

# codepipeline execution read paths REOPEN: rollback triggerDetail, output-artifact S3 key and a stopped run's action-execution record still diverge

> _Note: this issue was identified against the code base at commit `7928efb4618bdaefcee99384b220746c2c6cb1ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionExecutions

## Description
Three execution read paths answer HTTP 200 with payloads that are not the payloads the recording carries: the output-artifact S3 key a succeeded source action reports is not in the form the recording accepts, the trigger detail a rollback-started execution reports is the emulator's own synthetic principal, and the action-execution record of a stopped run's succeeded S3 source action does not match the recorded record. This bundle has 3 causes, all in the execution read/record path.

This is a REOPEN: these three fixture steps are causes 3, 4 and 5 of the RESOLVED issue 20261210T030139Z-codepipeline-read-paths-omit-modeled-members-and-serve.md. A resolved issue covers nothing, and the replay still reports all three — in two of them the emulator's value CHANGED since that filing and still fails, which is recorded below so the next fix is not another guess at the same member.

--- Cause 1 of 3: ListActionExecutions reports an output-artifact s3location.key that is not the recorded artifact-key form (ListActionExecutions, fixture put-action-revision-starts-run-on-new-object-version, step task#11) ---

AWS: Smithy (services/service-com-amazonaws-codepipeline-codepipeline-20150709/smithy-model/com-amazonaws-codepipeline-codepipeline-20150709.json): ListActionExecutions output actionExecutionDetails: ActionExecutionDetailList; ActionExecutionDetail.output: ActionExecutionOutput with outputArtifacts: ArtifactDetailList; ArtifactDetail.s3location: S3Location {bucket @length 3..63, key @length 1..100, documented 'The artifact name'}. The key's composition is not modelled: recorded behavior only — the fixture asserts the SHAPE of this member (the recorded value is a per-run name, so it is shape-asserted rather than compared literally), and the emulator's value fails that shape assertion.

Emulator: for the Bundle output artifact of the run PutActionRevision started it reports key 'sim2real-probe-cpl-c81c5bee/Bundle/3ZxwWnH' — the three-segment composition '<pipeline name>/<artifact name>/<7 characters of [A-Za-z0-9]>' that services/.../src/state/driver.rs builds in artifact_key() (lines 1559-1601). The same member failed the same shape assertion before the resolved issue's fix with the then-current suffix form '<pipelineName>/Bundle/5873ea9c66b' (11 hex characters), so changing the suffix's length and alphabet did not satisfy the assertion: what diverges is the KEY'S FORM, not its random part. Hypothesis: the recorded artifact-store key for a produced artifact is not this '<pipeline>/<artifact>/<suffix>' composition (or carries a further element, e.g. an extension or an execution-scoped segment); the fixer must read the recorded value's shape class out of the fixture rather than re-guessing the suffix.

Why: a client reads this member to locate the object a source or build action produced in the artifact bucket (to fetch it, to diff it, or to assert the pipeline wrote where AWS writes). A key of a different form points at an object AWS would not have written, so the fetch 404s and any check on the key form fails, while the call itself answers a clean 200.

Fix: the artifact-key composition in the execution state the action-execution record projects (state/driver.rs artifact_key) — not the ListActionExecutions serializer, which copies the stored ArtifactRef through.

Traces: put-action-revision-starts-run-on-new-object-version#task#11 ($.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key, expected shape-asserted, got 'sim2real-probe-cpl-c81c5bee/Bundle/3ZxwWnH', HTTP 200 expected and actual).

--- Cause 2 of 3: GetPipelineExecution reports the emulator's synthetic principal as a rollback execution's trigger detail (GetPipelineExecution, fixture manual-stage-rollback-to-earlier-run, step task#18) ---

AWS: Smithy: GetPipelineExecution output pipelineExecution -> PipelineExecution.trigger -> ExecutionTrigger {triggerType: TriggerType enum, triggerDetail: TriggerDetail @length 0..1024, documented as 'Detail related to the event that started a pipeline execution, such as the webhook ARN of the webhook that triggered the pipeline execution or the user ARN for a user-initiated start-pipeline-execution CLI command'}. WHICH detail a ManualRollback-triggered execution carries is not modelled: recorded behavior only — the member is shape-asserted in the fixture, and the emulator's value fails that assertion.

Emulator: for the execution RollbackStage started it reports trigger.triggerDetail 'arn:aws:iam::000000000000:user/emulator' — the emulator's own synthetic caller identity, read from the request by crate::state::caller_identity_arn and stored at services/.../src/ops/rollback_stage.rs lines 335-344. That principal-ARN form is what the resolved issue's fix introduced, and it still fails the shape assertion, so the divergence is in the KIND of detail recorded, not in the account digits or the user name (a shape class that accepted a principal ARN would accept this one whatever account it names). Hypothesis: AWS records the ROLLBACK event's own detail for a ManualRollback — the target pipeline execution the stage is rolled back to — rather than the principal that asked for it; the fixer must read the recorded value's shape class out of the fixture before changing the member again.

Why: a client reads trigger/triggerDetail to attribute a run and to tell a rollback-initiated run from a user-initiated one. A detail of the wrong kind makes that attribution wrong for every rollback, and because the value is the same opaque literal for every execution the emulator starts from a call, nothing downstream can distinguish them.

Fix: the trigger the rollback execution is RECORDED with (ops/rollback_stage.rs, the ExecutionTrigger it builds), not the GetPipelineExecution serializer.

Traces: manual-stage-rollback-to-earlier-run#task#18 ($.pipelineExecution.trigger.triggerDetail, expected shape-asserted, got 'arn:aws:iam::000000000000:user/emulator', HTTP 200 expected and actual).

--- Cause 3 of 3: the action-execution record of a stopped run's succeeded S3 source action does not match the recorded record (ListActionExecutions, fixture stop-execution-abandons-pending-approval, step task#11) ---

AWS: Smithy: ActionExecutionDetail {pipelineExecutionId, actionExecutionId, pipelineVersion, stageName, actionName, startTime, lastUpdateTime, updatedBy, status, input: ActionExecutionInput, output: ActionExecutionOutput}. Content is recorded behavior only. For the Fetch/Bundle S3 source action of the execution that was later stopped at its approval, the recording carries status 'Succeeded', input {actionTypeId Source/AWS/S3 v1, configuration {S3Bucket, S3ObjectKey, PollForSourceChanges 'false'}, resolvedConfiguration with the same three entries, inputArtifacts [], region 'us-west-2'} and NO input.roleArn, plus output {executionResult {externalExecutionId <the S3 object version id>, externalExecutionSummary 'Amazon S3 version id: <that version id>'}, outputArtifacts [{name 'Bundle', s3location {bucket <artifact bucket>, key <shape-asserted>}}], outputVariables {BucketName, ETag, ObjectKey, VersionId}}. The fixed text in that summary is 'Amazon S3 version id: '; its variable part is the version id the read resolved.

Emulator: the element the replay compares at that position carries the same ids, stage, action name and 'Succeeded' status but does not match the recorded record; in the portion the replay reports before truncating, the emulator's input additionally carries roleArn 'arn:aws:iam::000000000000:role/sim2real-p…' (the pipeline's service role, added for every non-Approval action by state/action_executions.rs lines 106-120) where the recorded input has no such member, and the replay reports the whole $.actionExecutionDetails[1] element as divergent, so the remaining members (output.executionResult, output.outputVariables, the artifact detail) must be diffed element-by-element too rather than assumed equal.

Why: this is the record a client reads to learn what the source action resolved to — the object version it picked up and the variables it exported to later actions — for a run that was stopped. A record that differs from AWS's (extra members, or output facts not reported as recorded) breaks source-change-driven logic and any history reader written against the real contract, while the call answers 200.

Fix: the action-execution record the S3 source action writes and the projection ListActionExecutions serves from it (state/action_executions.rs — which actions report input.roleArn at all, and what the output carries for a succeeded source action).

Traces: stop-execution-abandons-pending-approval#task#11 ($.actionExecutionDetails[1], expected the recorded Fetch/Bundle entry, reported as not matching, HTTP 200 expected and actual).

Already-filed issues that do NOT cover these: 20261210T030139Z-codepipeline-read-paths-omit-modeled-members-and-serve.md and 20261117T010537Z-codepipeline-read-projections-action-entity-urls-on-an.md are RESOLVED; the open 20261208T050654Z-codepipeline-a-pipeline-with-two-manual-approval-actions.md concerns an approval sequence that never completes (ListActionExecutions reports nothing), not the content of a record that IS reported; the open 20261213T124731Z-codepipeline-getpipelinestate-serves-action-entityurl-pointing-at-the.md concerns GetPipelineState's entityUrl.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-64ee2cb64b5d4ac380e184f0c58fef42-1797330615551): 67 fixtures, 486 steps, 470 passed, 16 mismatched, score 96.7%, 10 divergence clusters, all service=codepipeline. Five clusters are owned by open issues; the three below are net-new to the open set.

Cause 1 — fixture put-action-revision-starts-run-on-new-object-version, step task#11, operation ListActionExecutions, verdict mismatch, expected status 200 / actual status 200:
  $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key: value_mismatch (expected '<shaped-not-asserted>', got 'sim2real-probe-cpl-c81c5bee/Bundle/3ZxwWnH'). The recorded value is shape-asserted, so the pipeline name, the suffix characters and the artifact name in the actual value are this run's values; what fails is the key's FORM. The same member failed the same assertion with the previous form '<pipelineName>/Bundle/5873ea9c66b' before the resolved issue 20261210T030139Z was closed.

Cause 2 — fixture manual-stage-rollback-to-earlier-run, step task#18, operation GetPipelineExecution, verdict mismatch, expected status 200 / actual status 200:
  $.pipelineExecution.trigger.triggerDetail: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:iam::000000000000:user/emulator'). Account 000000000000 and the user name 'emulator' are this environment's synthetic identity; the shape assertion rejects the value's kind, which an ARN-accepting shape class would not do for any account.

Cause 3 — fixture stop-execution-abandons-pending-approval, step task#11, operation ListActionExecutions, verdict mismatch, expected status 200 / actual status 200:
  $.actionExecutionDetails[1]: element mismatch against the recorded Fetch/Bundle entry {actionName 'Bundle', stageName 'Fetch', status 'Succeeded', pipelineVersion 1, input {actionTypeId Source/AWS/S3 v1, configuration {PollForSourceChanges 'false', S3Bucket <bucket>, S3ObjectKey 'input/bundle.zip'}, resolvedConfiguration (same three), inputArtifacts [], region 'us-west-2'}, output {executionResult {externalExecutionId <S3 version id>, externalExecutionSummary 'Amazon S3 version id: <S3 version id>'}, outputArtifacts [{name 'Bundle', s3location {bucket <bucket>, key <shaped-not-asserted>}}], outputVariables {BucketName, ETag, ObjectKey, VersionId}}}. The actual element reported by the replay begins {pipelineExecutionId <same>, actionExecutionId <uuid>, pipelineVersion 1, stageName 'Fetch', actionName 'Bundle', startTime 1797331954.951, lastUpdateTime 1797331954.975, status 'Succeeded', input {actionTypeId Source/AWS/S3 v1, configuration {…}, resolvedConfiguration {…}, roleArn 'arn:aws:iam::000000000000:role/sim2real-p…' — the replay's rendering of the actual element is truncated at that point, so the record must be diffed in full after the fix. The visible delta is the extra input.roleArn, which the recorded input does not carry.

Smithy evidence (same model path): ListActionExecutions output actionExecutionDetails: ActionExecutionDetailList, @paginated(items: actionExecutionDetails, pageSize: maxResults), errors InvalidNextTokenException(400)/PipelineExecutionNotFoundException(400)/PipelineNotFoundException(400)/ValidationException(400); ActionExecutionDetail and ActionExecutionOutput members as listed above; S3Location {bucket @length 3..63, key @length 1..100}; GetPipelineExecution output pipelineExecution: PipelineExecution; ExecutionTrigger {triggerType: TriggerType, triggerDetail: TriggerDetail @length 0..1024}. None of the three diverging values is modelled, so all three are judged against the recording.

Source evidence: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/state/driver.rs lines 1559-1601 (ARTIFACT_KEY_UNIQUE_ALPHABET, ARTIFACT_KEY_UNIQUE_LENGTH = 7 and artifact_key() = '<pipeline name>/<artifact name>/<unique id>'); src/ops/rollback_stage.rs lines 325-344 (the rollback execution's ExecutionTrigger: triggerType ManualRollback, triggerDetail = the caller identity ARN); src/state/action_executions.rs lines 106-152 (input.roleArn populated for every action whose category is not Approval) and 226-277 (the output projection).

Buckets, pipeline names, execution ids, role ARNs, version ids, suffixes and timestamps above are this recording's/this run's values, not requirements.

## Steps to Reproduce
1. git_clone() and boot the emulator built from this checkout.
2. replay_wire_corpus(). All three steps answer HTTP 200, so diff the JSON bodies, not the status.
3. Cause 1: replay put-action-revision-starts-run-on-new-object-version to task#11 (ListActionExecutions on the pipeline) and read $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key — it comes back as '<pipeline name>/Bundle/<7 chars>', which the fixture's shape assertion for that member rejects (as it rejected the earlier '<pipeline name>/Bundle/<11 hex>' form).
4. Cause 2: replay manual-stage-rollback-to-earlier-run to task#18 (GetPipelineExecution on the execution RollbackStage started) and read $.pipelineExecution.trigger.triggerDetail — it is the caller's principal ARN, which the fixture's shape assertion rejects.
5. Cause 3: replay stop-execution-abandons-pending-approval to task#11 and compare $.actionExecutionDetails[1] (the succeeded Fetch/Bundle S3 source action) member by member with the recorded entry: the emulator's input carries roleArn where the recording carries none, and the element as a whole does not match.
6. Re-replay all three steps after the fix.
