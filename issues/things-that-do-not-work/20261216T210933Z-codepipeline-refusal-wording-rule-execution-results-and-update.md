Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.list-pipelines-forged-next-token-rejected codepipeline.list-rule-types-region-filter-over-maximum-rejected codepipeline.stop-and-wait-repeated-on-a-stopping-execution-rejected codepipeline.rollback-stage-while-stage-rollback-in-progress-rejected codepipeline.failed-variable-check-rule-reports-error-details codepipeline.list-rule-executions-reports-failed-variable-check-rule codepipeline.list-rule-executions-report-resolved-variable-and-summary codepipeline.definition-update-cancels-the-active-execution
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.list-pipelines-forged-next-token-rejected|run#12|AssertionError|assert got == _INVALID_TOKEN, f"forged nextToken: {got!r}, expected {_INVALID_TOKEN!r}"
Issue-Key: codepipeline.list-rule-types-region-filter-over-maximum-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codepipeline.stop-and-wait-repeated-on-a-stopping-execution-rejected|run#19|AssertionError|assert got == ("DuplicatedStopRequestException", (
Issue-Key: codepipeline.rollback-stage-while-stage-rollback-in-progress-rejected|run#23|AssertionError|assert got == expected, f"a rollback during a running rollback gave {got!r}, expected {expected!r}"
Issue-Key: codepipeline.failed-variable-check-rule-reports-error-details|run#25|AssertionError|assert result.get("errorDetails") == {"code": "JobFailed"}, (
Issue-Key: codepipeline.list-rule-executions-reports-failed-variable-check-rule|run#17|AssertionError|assert code == "JobFailed", f"the failed rule should carry errorDetails.code JobFailed, got {code!r}"
Issue-Key: codepipeline.list-rule-executions-report-resolved-variable-and-summary|run#26|AssertionError|assert isinstance(passed_summary, str) and passed_summary, (
Issue-Key: codepipeline.definition-update-cancels-the-active-execution|run#23|AssertionError|assert ended == "Cancelled", f"the execution running across the update ended {ended!r}"
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline refusal wording, rule-execution results and update semantics: 7 causes — InvalidNextTokenException and UnableToRollbackStageException are reworded, a repeated stop-and-wait takes the wrong exception, regionFilter length is unenforced, rule results carry the wrong errorDetails.code and no summary, and UpdatePipeline does not cancel the running execution

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopPipelineExecution

## Description
Seven further root causes in CodePipeline, distinct from the job-worker bundle filed alongside this one. The open issue 20261210T030139Z-codepipeline-client-error-messages-are-reworded names three other exceptions and does not cover any of these; 20261216T160603Z covers only the stage-condition declaration refusals and the StopPipelineExecution terminal-state check.

Cause 1 of 7 — ListPipelines' InvalidNextTokenException message is reworded.
AWS: Smithy: ListPipelines models InvalidNextTokenException (client, HTTP 400) for a nextToken it never issued. The message is "The next token '<nextToken>' is not valid." — fixed text "The next token '" ... "' is not valid." with the nextToken value copied verbatim from the request.
Emulator: HTTP 400 InvalidNextTokenException with "The nextToken value '<nextToken>' is not valid. Specify a valid nextToken value, and then try again."
Why: the message is emulator-authored; a client or test matching AWS's sentence does not recognise it.
Fix: the ListPipelines handler's next-token validation message.
Traces: codepipeline.list-pipelines-forged-next-token-rejected

Cause 2 of 7 — ListRuleTypes does not enforce the regionFilter length constraint.
AWS: Smithy: ListRuleTypes.regionFilter targets AWSRegionName with @length(min:4, max:30). A 31-character value is refused HTTP 400 ValidationException "1 validation error detected: Value at 'regionFilter' failed to satisfy constraint: Member must have length less than or equal to 30" (fixed text; the member name 'regionFilter' and the bound 30 come from the model). A value of exactly 30 characters passes the length check and is then refused as an unknown Region with a different ValidationException whose message names the value and says nothing about length.
Emulator: both values return HTTP 200 with the whole rule-type catalog — neither the length constraint nor the Region lookup is applied.
Why: a client sending a malformed Region silently gets an unfiltered catalog instead of a 400, so the filter is indistinguishable from no filter.
Fix: the ListRuleTypes handler's input validation (constraint check on regionFilter, then the Region lookup).
Traces: codepipeline.list-rule-types-region-filter-over-maximum-rejected

Cause 3 of 7 — a repeated stop-and-wait takes PipelineExecutionNotStoppableException instead of DuplicatedStopRequestException.
AWS: Smithy: StopPipelineExecution models both DuplicatedStopRequestException and PipelineExecutionNotStoppableException (both client, HTTP 400). A second StopPipelineExecution(abandon=false) on an execution already Stopping is the duplicated-request case: HTTP 400 DuplicatedStopRequestException with "The execution with ID <pipelineExecutionId> in <pipelineName> is already in a stopping state. If you already chose to stop and wait, you cannot make that request again. You can choose to stop and abandon now, but be aware that this option can lead to failed actions. If you already chose to stop and abandon, you cannot make that request again." — everything after the first sentence is fixed text; the execution id and pipeline name come from the request. The refused call changes nothing (the run stays Stopping, its action InProgress) and a following abandon is still accepted.
Emulator: HTTP 400 PipelineExecutionNotStoppableException "The pipeline execution with ID '<id>' in '<name>' can't be stopped now. Either it does not exist in the pipeline, or the pipeline execution has no action executions in progress." — wrong exception shape and wrong sentence.
Why: a client distinguishing "already stopping" (retryable as abandon) from "not stoppable" (terminal) branches the wrong way.
Fix: the StopPipelineExecution handler's state classification for an execution already in Stopping.
Traces: codepipeline.stop-and-wait-repeated-on-a-stopping-execution-rejected

Cause 4 of 7 — RollbackStage's UnableToRollbackStageException message is reworded.
AWS: Smithy: RollbackStage models UnableToRollbackStageException (client, HTTP 400). Asked to roll back a stage whose rollback is already running, it answers "Pipeline '<pipelineName>' cannot start rollback since stage <stageName> is in progress." — fixed text with the pipeline name quoted and the stage name unquoted, both from the request.
Emulator: HTTP 400 UnableToRollbackStageException "Stage '<stageName>' of pipeline <pipelineName> is currently running, so it cannot be rolled back" — the same code with emulator-authored wording and the quoting inverted.
Why: the message is a requirement; a client matching AWS's sentence fails to recognise the refusal.
Fix: the RollbackStage handler's refusal message.
Traces: codepipeline.rollback-stage-while-stage-rollback-in-progress-rejected

Cause 5 of 7 — a failed VariableCheck rule's errorDetails.code is ConfigurationError instead of JobFailed.
AWS: Smithy: RuleExecutionResult.errorDetails : ErrorDetails {code, message}. A VariableCheck rule whose comparison does not hold fails as a job: errorDetails.code is "JobFailed" and the message/externalExecutionSummary names both the expected value and the resolved value from the rule's configuration.
Emulator: errorDetails.code is 'ConfigurationError' and the message is emulator-authored prose ("the rule checks that <resolved> EQ <expected>, which does not hold").
Why: a client branching on errorDetails.code (JobFailed = the rule ran and said no; ConfigurationError = the declaration is wrong) misdiagnoses a normal rule failure as a misconfiguration.
Fix: the rule runner's failure classification and the executionResult projection shared by GetPipelineState and ListRuleExecutions.
Traces: codepipeline.failed-variable-check-rule-reports-error-details, codepipeline.list-rule-executions-reports-failed-variable-check-rule

Cause 6 of 7 — a passing rule's executionResult carries no externalExecutionSummary.
AWS: Smithy: RuleExecutionResult.externalExecutionSummary. A VariableCheck rule that passes reports a non-empty summary describing the comparison it made (and carries no errorDetails); the summary differs from the failing rule's.
Emulator: the passing rule's executionResult is {} — no externalExecutionSummary at all.
Why: a client reading ListRuleExecutions cannot tell what a passing rule checked; only failures are explicable.
Fix: the rule runner's success path / the RuleExecutionResult projection.
Traces: codepipeline.list-rule-executions-report-resolved-variable-and-summary

Cause 7 of 7 — UpdatePipeline does not cancel the execution running across the update.
AWS: an UpdatePipeline that changes the definition while an execution is in flight cancels that execution: it ends Cancelled, the stages after the point of the update never run, and it keeps reporting pipelineVersion 1 while the next execution runs at version 2. ListPipelineExecutions then shows the first Cancelled and the second Succeeded.
Emulator: recorded behavior only — the in-flight execution keeps running on the new definition and ends 'Succeeded'.
Why: a client relying on CodePipeline's guarantee that a definition change does not half-apply to a running execution gets a run that mixes two versions.
Fix: the UpdatePipeline handler's interaction with the execution engine (cancel in-flight executions, pin an execution to the pipeline version it started on).
Traces: codepipeline.definition-update-cancels-the-active-execution

## Evidence
Cause 1: expected ('InvalidNextTokenException', "The next token 'sim2real-never-issued-token' is not valid."); got ('InvalidNextTokenException', "The nextToken value 'sim2real-never-issued-token' is not valid. Specify a valid nextToken value, and then try again.").
Cause 2: AssertionError: expected a refusal, but the call succeeded: {'ruleTypes': [ ... full catalog ... ]} for both a 31- and a 30-character regionFilter.
Cause 3: expected ('DuplicatedStopRequestException', 'The execution with ID <id> in <pipeline> is already in a stopping state. If you already chose to stop and wait, ...'); got ('PipelineExecutionNotStoppableException', "The pipeline execution with ID '<id>' in '<pipeline>' can't be stopped now. Either it does not exist in the pipeline, or the pipeline execution has no action executions in progress.").
Cause 4: expected ('UnableToRollbackStageException', "Pipeline '<pipeline>' cannot start rollback since stage Review is in progress."); got ('UnableToRollbackStageException', "Stage 'Review' of pipeline <pipeline> is currently running, so it cannot be rolled back").
Cause 5: AssertionError: the failed rule should carry errorDetails.code JobFailed, got 'ConfigurationError'; errorDetails = {'code': 'ConfigurationError', 'message': 'the rule checks that src/app.zip EQ src/other.zip, which does not hold'}.
Cause 6: AssertionError: the passing rule has no summary: {}.
Cause 7: AssertionError: the execution running across the update ended 'Succeeded' (expected 'Cancelled', with pipelineVersion 1 and the post-update stage never run).

## Steps to Reproduce
1. ListPipelines(nextToken='never-issued') — compare the InvalidNextTokenException message with "The next token '<token>' is not valid." (cause 1).
2. ListRuleTypes(regionFilter=<31 chars>) and ListRuleTypes(regionFilter=<30 chars>) — both return 200 instead of ValidationException (cause 2).
3. Start an execution that parks on a manual approval, StopPipelineExecution(abandon=false), then send the same stop-and-wait again (cause 3).
4. Roll a stage back, then call RollbackStage again while that rollback is in progress (cause 4).
5. Declare a stage condition with two VariableCheck rules, one that passes and one that fails, and read GetPipelineState / ListRuleExecutions (causes 5 and 6).
6. Start an execution that holds on a Lambda job, UpdatePipeline with a changed action configuration, release the job, then poll GetPipelineExecution for the first execution (cause 7).
