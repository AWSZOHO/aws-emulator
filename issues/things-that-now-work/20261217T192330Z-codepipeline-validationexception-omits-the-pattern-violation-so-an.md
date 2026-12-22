Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-delete-pipeline-name-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-delete-pipeline-name-length-bounds codepipeline-get-action-type-version-length-bound list-pipeline-executions-succeeded-in-stage-name-length codepipeline-retry-stage-execution-retry-mode-enum
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|DeletePipeline|4xx->4xx|$.message
Issue-Key: codepipeline|GetActionType|4xx->4xx|$.message
Issue-Key: codepipeline|ListPipelineExecutions|4xx->4xx|$.message
Issue-Key: codepipeline|RetryStageExecution|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 3fc16546bb1dfd03785222d4b13124fe8172652b

# codepipeline ValidationException omits the pattern violation so an empty string member reports one error instead of two

> _Note: this issue was identified against the code base at commit `3fc16546bb1dfd03785222d4b13124fe8172652b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePipeline

## Description
CodePipeline aggregates every constraint a member violates into one ValidationException and counts them in the leading sentence ("N validation errors detected: ...", the individual failures joined by "; "). An empty string violates BOTH the member's @pattern (the pattern requires one or more characters) and its @length minimum, so AWS reports two errors, pattern first. The emulator evaluates only the length bound, so it reports one error and a count of 1 wherever an empty string is sent, across every member whose target carries both constraints. A fourth cause is the same renderer wording a null-member failure differently from AWS. 4 causes.

Cause 1 of 4 - DeletePipeline, empty name.
AWS: Smithy: DeletePipeline.name targets PipelineName @length(min 1, max 100) @pattern "^[A-Za-z0-9.@\\-_]+$". An empty name is refused HTTP 400 ValidationException with "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1" - the fixed text is the "<N> validation error(s) detected: " prefix, the per-failure "Value at '<member>' failed to satisfy constraint: " frame and the two constraint clauses; the variable parts are the member path ('name'), the pattern as the model states it (rendered WITHOUT the ^$ anchors) and the bound (1) from the model. Pattern precedes length in the aggregate.
Emulator: HTTP 400 ValidationException with "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1" - the pattern failure is not evaluated, so both the count and the list are short.
Why: a client that parses the aggregate to show the user every rejected constraint, or a test asserting AWS's count, sees one constraint where AWS reports two, and never learns the member is pattern-constrained.
Fix: the shared input-constraint validator - it must evaluate @pattern as well as @length on string members and emit all failures in AWS's order with a matching count.
Traces: codepipeline-delete-pipeline-name-length-bounds#task#1.

Cause 2 of 4 - GetActionType, empty version.
AWS: Smithy: GetActionType.version targets Version @length(min 1, max 9) @pattern "^[0-9A-Za-z_-]+$". An empty version gives "2 validation errors detected: Value at 'version' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9A-Za-z_-]+; Value at 'version' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: "1 validation error detected: Value at 'version' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as cause 1.
Fix: same validator, reached from GetActionType's input validation.
Traces: codepipeline-get-action-type-version-length-bound#task#3.

Cause 3 of 4 - ListPipelineExecutions, empty nested filter.succeededInStage.stageName.
AWS: Smithy: SucceededInStageFilter.stageName targets StageName @length(min 1, max 100) @pattern "^[A-Za-z0-9.@\\-_]+$". Empty gives "2 validation errors detected: Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'filter.succeededInStage.stageName' failed to satisfy constraint: Member must have length greater than or equal to 1" - confirming the same aggregation applies to nested member paths.
Emulator: the one-error length-only form.
Why: as cause 1.
Fix: same validator, applied through nested input structures.
Traces: list-pipeline-executions-succeeded-in-stage-name-length#task#11.

Cause 4 of 4 - RetryStageExecution, null retryMode is worded differently.
AWS: Smithy: RetryStageExecution.retryMode is required and targets StageRetryMode. An explicit null is refused HTTP 400 ValidationException with "1 validation error detected: Value at 'retryMode' failed to satisfy constraint: Member must not be null" - the per-failure frame is "Value at '<member>'", with no value interpolated for the null case.
Emulator: "1 validation error detected: Value null at 'retryMode' failed to satisfy constraint: Member must not be null" - an extra "null " inserted into the fixed frame.
Why: the message is a requirement, and a client matching AWS's required-member sentence (or asserting the frame shared with the other validation failures) does not match.
Fix: the same validation-message renderer - the required/not-null failure must use the same "Value at '<member>'" frame as every other failure.
Traces: codepipeline-retry-stage-execution-retry-mode-enum#task#3.

No open issue covers these: 20261210T030139Z-codepipeline-client-error-messages-are-reworded-so-three covers three not-found messages, and 20261216T210933Z-codepipeline-refusal-wording-rule-execution-results-and-update covers other refusals; neither touches the aggregate ValidationException renderer.

## Evidence
Cause 1 - codepipeline-delete-pipeline-name-length-bounds#task#1, DeletePipeline, status 400 vs 400: $.message expected "2 validation errors detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1", got "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1".
Cause 2 - codepipeline-get-action-type-version-length-bound#task#3, GetActionType, 400 vs 400: expected "2 validation errors detected: Value at 'version' ... regular expression pattern: [0-9A-Za-z_-]+; Value at 'version' ... length greater than or equal to 1", got the one-error length-only message.
Cause 3 - list-pipeline-executions-succeeded-in-stage-name-length#task#11, ListPipelineExecutions, 400 vs 400: expected "2 validation errors detected: Value at 'filter.succeededInStage.stageName' ... regular expression pattern: [A-Za-z0-9.@\\-_]+; Value at 'filter.succeededInStage.stageName' ... length greater than or equal to 1", got the one-error length-only message.
Cause 4 - codepipeline-retry-stage-execution-retry-mode-enum#task#3, RetryStageExecution, 400 vs 400: expected "1 validation error detected: Value at 'retryMode' failed to satisfy constraint: Member must not be null", got "1 validation error detected: Value null at 'retryMode' failed to satisfy constraint: Member must not be null".
Status (400) and error code (ValidationException) are correct in all four; only the error count, the set of constraint clauses and the per-failure frame diverge. The member names, patterns and bounds quoted above come from the model, not from one recording.

## Steps to Reproduce
1. DeletePipeline with name="" (fixture codepipeline-delete-pipeline-name-length-bounds, step task#1); compare the leading count and the constraint clauses in $.message.
2. GetActionType with version="" and the other members valid (fixture codepipeline-get-action-type-version-length-bound, step task#3).
3. ListPipelineExecutions with filter.succeededInStage.stageName="" (fixture list-pipeline-executions-succeeded-in-stage-name-length, step task#11).
4. RetryStageExecution with retryMode explicitly null (fixture codepipeline-retry-stage-execution-retry-mode-enum, step task#3); compare the per-failure frame.
