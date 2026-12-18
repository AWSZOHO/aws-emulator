Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.listed-rule-type-is-accepted-in-a-stage-condition codepipeline.stage-condition-rule-missing-required-property-rejected codepipeline.stop-completed-execution-rejected
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.listed-rule-type-is-accepted-in-a-stage-condition|run#46|AssertionError|assert (code, message) == expected, (
Issue-Key: codepipeline.stage-condition-rule-missing-required-property-rejected|run#25|AssertionError|assert (code, message) == missing, (
Issue-Key: codepipeline.stop-completed-execution-rejected|_poll_until#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# codepipeline stage-condition handling: condition-rule declaration refusals use the wrong exception and wording, and the StopPipelineExecution terminal-state differential still never settles (3 causes)

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipeline

## Description
Three net-new root causes in the codepipeline emulator, all grounded in failing behavioral checks of this run. Cause 1 and Cause 2 are both on UpdatePipeline's validation of a stage condition's rule declaration; Cause 3 is the execution-lifecycle stall that leaves StopPipelineExecution's terminal-state contract unobservable.

=== Cause 1 of 3: UpdatePipeline refuses an unavailable condition RULE TYPE as InvalidStageDeclarationException with rule-worded text instead of InvalidActionDeclarationException with AWS's ActionType wording ===
AWS: Smithy (com.amazonaws.codepipeline#CodePipeline_20150709) models UpdatePipeline{pipeline: PipelineDeclaration (required)} with client errors InvalidActionDeclarationException (HTTP 400, doc "The action declaration was specified in an invalid format."), InvalidStageDeclarationException (HTTP 400), InvalidBlockerDeclarationException, InvalidStructureException, LimitExceededException, ValidationException. A stage condition carries RuleDeclaration{name, ruleTypeId: RuleTypeId{category, owner, provider, version}, configuration, ...}; the model does not state the messages, so the requirement here is recorded behavior only, from the behavioral check: when a condition rule names a (Category 'Rule', Provider, Owner 'AWS', Version) combination that ListRuleTypes does not publish for the request's region, AWS refuses the update with HTTP 400, error code InvalidActionDeclarationException, and the message whose FIXED text is "ActionType (Category: '", "', Provider: '", "', Owner: '", "', Version: '", "') in action '", "' is not available in region '", "'" — i.e. AWS validates a condition rule through its ACTION-declaration path and words the message as an ActionType in an action. The VARIABLE parts are taken from the request and the caller's region: the rule type's category, provider, owner and version from the submitted ruleTypeId, the RuleDeclaration.name in the "in action '<name>'" slot, and the region as the upper-cased, underscore-joined region token (e.g. a us-west-2 request yields 'US_WEST_2').
Emulator: HTTP 400 with error code InvalidStageDeclarationException and the message "RuleType (Category: '<category>', Provider: '<provider>', Owner: '<owner>', Version: '<version>') in rule '<ruleName>' is not available in region '<REGION_TOKEN>'" — the wrong modeled exception, the leading noun re-worded from "ActionType" to "RuleType", and "in action '<name>'" re-worded to "in rule '<name>'". The category/provider/owner/version/name/region values themselves are correctly echoed from the request.
Why: a client that catches InvalidActionDeclarationException to distinguish a bad action/rule declaration from a bad stage declaration catches nothing and the call surfaces as an unhandled InvalidStageDeclarationException; a client or test matching AWS's "ActionType (...) in action '...' is not available in region '...'" text never matches, and user-facing surfaces show wording that never appears on AWS.
Fix: the UpdatePipeline handler's declaration-validation path for stage conditions — the branch that resolves a RuleDeclaration.ruleTypeId against the rule-type catalog must raise InvalidActionDeclarationException and build AWS's ActionType/action-worded message (it currently raises InvalidStageDeclarationException from the rule-specific branch).
Traces: codepipeline.listed-rule-type-is-accepted-in-a-stage-condition.

=== Cause 2 of 3: UpdatePipeline refuses a condition rule MISSING a required configuration property as InvalidStageDeclarationException with rule-worded text instead of InvalidActionDeclarationException with AWS's action-configuration wording ===
AWS: Smithy as above; RuleDeclaration.configuration is documented as "The action configuration fields for the rule", and ListRuleTypes publishes each rule type's required ruleConfigurationProperties (for the built-in VariableCheck rule: Variable and Value). The message is recorded behavior only, from the behavioral check: an update whose condition rule omits a required configuration property is refused with HTTP 400, error code InvalidActionDeclarationException, and the message whose FIXED text is "Action configuration for action '", "' is missing required configuration '", "'" — again the ACTION wording. The VARIABLE parts are the RuleDeclaration.name from the request in the "action '<name>'" slot and the omitted property's name from the rule type's required configuration properties.
Emulator: HTTP 400 with error code InvalidStageDeclarationException and the message "Rule configuration for rule '<ruleName>' is missing required configuration '<property>'" — the wrong modeled exception and the fixed text re-worded from "Action configuration for action" to "Rule configuration for rule". The name and property values are correctly taken from the request.
Why: same contract break as Cause 1 — the modeled exception a client handles is not the one served, and the required-configuration message does not match AWS's text, so configuration-validation tooling and error displays diverge.
Fix: the UpdatePipeline handler's rule-configuration validation (the required-property check for a stage condition's RuleDeclaration): raise InvalidActionDeclarationException and emit AWS's "Action configuration for action ..." wording.
Traces: codepipeline.stage-condition-rule-missing-required-property-rejected.

Note on already-filed work for Causes 1-2: open issue 20261210T030139Z-codepipeline-client-error-messages-are-reworded-so-three.md covers ListPipelines/RollbackStage/PutActionRevision message wording and open issue 20261216T085655Z-codepipeline-listruletypes-serves-the-wrong-built-in-rule.md covers the ListRuleTypes catalog contents; neither covers UpdatePipeline's condition-rule refusal classification or wording.

=== Cause 3 of 3: the StopPipelineExecution terminal-state differential still reaches no verdict — the execution lifecycle does not settle within the check's budget ===
This is the same failure the FIXED issue 20261205T230804Z-codepipeline-the-stoppipelineexecution-terminal-state-differential-never-reaches.md claimed to close (its Issue-Trace-Ids is exactly this check); the check still exhausts its cap in this run, so that fix did not close it. It fails on a TIMEOUT, not on a refusal.
AWS: Smithy models StopPipelineExecution{pipelineName (required, 1..100, ^[A-Za-z0-9.@\-_]+$), pipelineExecutionId (required, uuid pattern), abandon (boolean, default false), reason (0..200)} with errors ConflictException(409), DuplicatedStopRequestException(400), PipelineExecutionNotStoppableException(400), PipelineNotFoundException(400), ValidationException(400). On AWS: (a) a Custom/Build job that is polled, acknowledged and reported with PutJobSuccessResult drives its stage and the execution to the terminal status Succeeded, readable through GetPipelineExecution; (b) StopPipelineExecution against that Succeeded execution is refused with HTTP 400, code PipelineExecutionNotStoppableException and the message whose fixed text is "The pipeline execution with ID '", "' in '", "' can't be stopped now. Either it does not exist in the pipeline, or the pipeline execution has no action executions in progress." — the two variable parts being the pipelineExecutionId and pipelineName copied from the request — and the execution's status is left unchanged at Succeeded; (c) a stop with abandon=true against a genuinely InProgress execution is accepted (200) and that execution reaches the terminal status Stopped within a bounded time.
Emulator: none of (a)-(c) is ever observed. The check is killed at the harness cap ("Check timed out after 60.0s"), so one of its bounded waits on the emulator's execution lifecycle — polled via GetPipelineExecution / PollForJobs / ListActionExecutions at a 3 s interval — is never satisfied: the source-stage-complete wait before the held Inbound transition is re-enabled, the PollForJobs wait for the Custom/Build job, the wait for the job-success-driven execution to reach Succeeded|Failed, or the wait for the abandon-stopped control execution to reach Stopped. Hypothesis (neither the model nor the replay output says which wait stalls — the harness reports only the cap): the stop-specific tail, i.e. the execution never retires out of InProgress into Succeeded after PutJobSuccessResult, or an accepted abandon-stop parks the execution in Stopping/InProgress and never reaches the terminal Stopped.
Why: a client that stops executions cannot rely on either side of this contract — the refusal of an un-stoppable (already terminal) execution is never observable, and a stop it did issue never becomes visible as Stopped, so job workers and release tooling that wait for a terminal status after a stop hang or conclude the stop was lost. The guarantee that a refused stop does not mutate a terminal status is untestable while the execution never settles.
Fix: the codepipeline execution-lifecycle state machine plus the StopPipelineExecution handler — the transition that retires an execution whose last action reported PutJobSuccessResult into the terminal Succeeded, the transition that carries an abandon=true stop through Stopping to the terminal Stopped, and the handler's stoppability precondition that must refuse a terminal execution as PipelineExecutionNotStoppableException with the wording above while leaving its status untouched.
Traces: codepipeline.stop-completed-execution-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1, service heading `### codepipeline` (213/220 overall; codepipeline 164/167 with these 3 failures).

Cause 1 — [mismatch] codepipeline.listed-rule-type-is-accepted-in-a-stage-condition
The check creates a V2 pipeline whose Hold stage carries onSuccess.conditions[0].rules[0] = {name: 'VersionPresent', ruleTypeId: the listed AWS/Rule/VariableCheck/1 id, configuration: {Variable, Operator, Value}}, reads it back, then calls UpdatePipeline with the rule's provider changed to an unlisted 'VariableCheckAbsent'.
Expected (AWS): ('InvalidActionDeclarationException', "ActionType (Category: 'Rule', Provider: '<unlistedProvider>', Owner: 'AWS', Version: '<version>') in action '<ruleName>' is not available in region '<REGION_TOKEN>'").
Actual (emulator): ('InvalidStageDeclarationException', "RuleType (Category: 'Rule', Provider: 'VariableCheckAbsent', Owner: 'AWS', Version: '1') in rule 'VersionPresent' is not available in region 'US_WEST_2'").
The provider 'VariableCheckAbsent', version '1', rule name 'VersionPresent' and region token 'US_WEST_2' are this run's values filling the template; the requirement is the error code InvalidActionDeclarationException and the fixed text "ActionType (Category: '...', Provider: '...', Owner: '...', Version: '...') in action '...' is not available in region '...'".

Cause 2 — [mismatch] codepipeline.stage-condition-rule-missing-required-property-rejected
The check reads back a pipeline whose stage condition holds a VariableCheck rule named 'HasVersion' with a complete configuration, deletes the required 'Value' key and calls UpdatePipeline.
Expected (AWS): ('InvalidActionDeclarationException', "Action configuration for action '<ruleName>' is missing required configuration '<property>'").
Actual (emulator): ('InvalidStageDeclarationException', "Rule configuration for rule 'HasVersion' is missing required configuration 'Value'").
'HasVersion' and 'Value' are this run's rule name and omitted property; the fixed text and the error code are the requirement.

Cause 3 — [mismatch] codepipeline.stop-completed-execution-rejected
Error: Check timed out after 60.0s — no assertion in the check is ever reached. Expected observations, none of which the emulator produces within the budget: GetPipelineExecution(done_exec_id).status == 'Succeeded' after the Custom/Build job is acknowledged and reported successful; StopPipelineExecution(abandon=true) on it -> HTTP 400 PipelineExecutionNotStoppableException with "The pipeline execution with ID '<id>' in '<pipelineName>' can't be stopped now. Either it does not exist in the pipeline, or the pipeline execution has no action executions in progress."; the status still 'Succeeded' afterwards; and the positive control where an InProgress execution stopped with abandon=true reaches terminal 'Stopped'. The other 164 codepipeline checks pass in the same run, so the emulator is serving — this one lifecycle path does not settle. Previously filed and marked fixed as 20261205T230804Z-codepipeline-the-stoppipelineexecution-terminal-state-differential-never-reaches.md.

## Steps to Reproduce
Cause 1 (codepipeline.listed-rule-type-is-accepted-in-a-stage-condition):
1. ListRuleTypes(ruleOwnerFilter='AWS') and take the built-in Rule/AWS/VariableCheck/1 rule type id.
2. Create a versioned S3 artifact bucket with input/source.zip and a codepipeline service role for it.
3. CreatePipeline (pipelineType V2) with a Source stage (AWS/S3, PollForSourceChanges=false, outputArtifacts=[Fetched], namespace SourceVariables) and a Hold stage holding a Manual approval action plus onSuccess.conditions=[{result: FAIL, rules: [{name: 'VersionPresent', ruleTypeId: <the listed id>, configuration: {Variable, Operator, Value}}]}].
4. GetPipeline, change the rule's ruleTypeId.provider to a provider ListRuleTypes does NOT publish (e.g. <Provider>Absent) and call UpdatePipeline with the modified declaration.
5. Compare the refusal: expect error code InvalidActionDeclarationException and AWS's "ActionType (Category: 'Rule', Provider: '<provider>', Owner: 'AWS', Version: '<version>') in action '<ruleName>' is not available in region '<REGION_TOKEN>'". Observed: InvalidStageDeclarationException with "RuleType (...) in rule '<ruleName>' ...".

Cause 2 (codepipeline.stage-condition-rule-missing-required-property-rejected):
1. Build the same kind of V2 pipeline with a stage condition holding a VariableCheck rule (name 'HasVersion') whose configuration contains every required property.
2. GetPipeline, delete the required 'Value' key from that rule's configuration, and call UpdatePipeline.
3. Compare the refusal: expect InvalidActionDeclarationException with "Action configuration for action '<ruleName>' is missing required configuration '<property>'". Observed: InvalidStageDeclarationException with "Rule configuration for rule '<ruleName>' is missing required configuration '<property>'".

Cause 3 (codepipeline.stop-completed-execution-rejected):
1. Create a versioned S3 artifact bucket with source.zip and an IAM pipeline role that can read it.
2. CreateCustomActionType(category='Build', owner=Custom, provider=<unique>, version='1', inputArtifactDetails={min 1,max 1}, outputArtifactDetails={min 0,max 0}).
3. CreatePipeline with a Source stage (AWS/S3, outputArtifacts=[SourceOutput]) and a Build stage using that custom action (inputArtifacts=[SourceOutput], runOrder 1).
4. DisableStageTransition(stageName='Build', transitionType='Inbound'), StartPipelineExecution to obtain done_exec_id, wait until both it and the CreatePipeline auto-started execution show Source/Succeeded via ListActionExecutions, then EnableStageTransition.
5. PollForJobs(Custom/Build) -> AcknowledgeJob(jobId, nonce) -> PutJobSuccessResult(jobId).
6. Poll GetPipelineExecution(pipelineName, done_exec_id) for status 'Succeeded'. Observed: never settles inside the budget.
7. StopPipelineExecution(pipelineName, done_exec_id, abandon=true, reason='rejected') and expect HTTP 400 PipelineExecutionNotStoppableException with the exact message; re-read and expect status still 'Succeeded'.
8. Positive control: StartPipelineExecution -> poll PollForJobs until the job appears -> StopPipelineExecution(abandon=true) -> poll GetPipelineExecution for terminal 'Stopped'.
Observed: the check is killed at its 60 s cap before step 7's verdict.
