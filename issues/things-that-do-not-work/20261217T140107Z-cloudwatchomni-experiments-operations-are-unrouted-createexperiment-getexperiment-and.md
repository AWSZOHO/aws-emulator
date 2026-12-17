Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-completed-run-refuses-late-results
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-completed-run-refuses-late-results cloudwatchomni-experiment-create-get-list-delete-lifecycle cloudwatchomni-experiment-list-newest-first-paging-and-limits cloudwatchomni-experiment-reported-run-complete-and-baseline cloudwatchomni-experiment-run-verdict-from-inline-rule cloudwatchomni-experiment-stop-reported-run-and-config-change cloudwatchomni-refused-result-batch-reuses-client-token cloudwatchomni-reported-experiment-run-lifecycle cloudwatchomni-reported-experiment-run-results
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|CreateExperiment|2xx->4xx|$.experiment
Issue-Key: cloudwatchomni|CreateExperiment|2xx->4xx|status
Issue-Key: cloudwatchomni|ListExperiments|2xx->4xx|$.items
Issue-Key: cloudwatchomni|ListExperiments|2xx->4xx|status
Issue-Key: cloudwatchomni|CreateExperiment|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|CreateExperiment|4xx->4xx|$.message
Issue-Key: cloudwatchomni|CreateExperiment|4xx->4xx|status
Issue-Key: cloudwatchomni|ListExperiments|2xx->4xx|$.nextToken
Issue-Key: cloudwatchomni|ListExperiments|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|ListExperiments|4xx->4xx|$.message
Issue-Key: cloudwatchomni|ListExperiments|4xx->4xx|status
Issue-Key: cloudwatchomni|GetExperiment|4xx->4xx|$.__type
Issue-Key: cloudwatchomni|GetExperiment|4xx->4xx|$.message
Issue-Key: cloudwatchomni|GetExperiment|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# cloudwatchomni Experiments operations are unrouted: CreateExperiment, GetExperiment and ListExperiments answer UnknownOperationError

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperiment

## Description
Six distinct causes in the cloudwatchomni emulator, all grounded in replayed wire fixture steps. The shared fault is that the whole Experiments operation family is absent from the service's operation dispatch table, so every call is answered as an unknown operation rather than reaching a handler; the per-operation causes below each name the modelled behavior that is therefore missing, including the input validation each operation owes once it is routed. Each must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: the open behavioral issue 20261217T024502Z-cloudwatchomni-createexperiment-is-not-routed-at-all-plus.md and the open cross-service issue 20261217T024502Z-cloudwatchomni-logs-createexperiment-is-unroutable-unknownoperationerror-so-no.md both describe the CreateExperiment routing gap from the BEHAVIORAL corpus. Neither carries a wire replay key, so the replay report does not mark any of these clusters as owned, and none of them covers GetExperiment, ListExperiments or any of the validation causes below. This issue is the wire-corpus record of the same surface plus the four causes those issues do not name.

Cause 1 of 6: CreateExperiment is not dispatched, so a well-formed create never creates anything.
AWS: Smithy: CreateExperiment, input CreateExperimentInput {clientToken (@idempotencyToken, @length 1..64, pattern ^[!-~]+$), name (ExperimentName @length 1..256), description (sensitive), target (required), experimentType (required, enum), experimentConfig (required, union ExperimentConfig with member dataset), tags (@length max 50)}, output CreateExperimentOutput {experiment: ExperimentDetails, required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400; @idempotent. A valid request is answered HTTP 200 with the required `experiment` member populated (experimentId, experimentArn, createdAt, updatedAt, name, experimentType, experimentConfig echoed back, target, runCount, targetRunCount).
Emulator: HTTP 404 with no `experiment` member at all (`$.experiment` missing). The companion cause-2 step shows the body the router returns for this family: `__type` `UnknownOperationError` and message `operation not found: CreateExperiment` — fixed text `operation not found: ` followed by the operation name taken from the request's target header.
Why: a client cannot create an experiment, so nothing downstream of one can run; and `UnknownOperationError`/404 makes an SDK report the API itself as nonexistent instead of returning a modelled, retry-classified error, so retry and error-handling logic takes the wrong branch.
Fix: the CreateExperiment handler and its registration in the generated operation dispatch table for services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.
Traces: cloudwatchomni-completed-run-refuses-late-results#task#4 (plus 9 further steps in the same cluster, including cloudwatchomni-experiment-create-get-list-delete-lifecycle#task#4 and cloudwatchomni-experiment-reported-run-complete-and-baseline#task#4).

Cause 2 of 6: ListExperiments is not dispatched, so the list surface returns nothing.
AWS: Smithy: ListExperiments, input {maxResults (@range 1..100, default 50), nextToken (@length 1..2048), experimentType, targetServiceName, createdAfter, createdBefore}, output ListExperimentsOutput {items: ExperimentSummaryList, required, @length max 100; nextToken}; @readonly, @paginated(inputToken=nextToken, outputToken=nextToken, pageSize=maxResults, items=items). A call returns HTTP 200 with `items` always present (an empty list when the space holds no experiments) and each summary carrying experimentId, experimentArn, createdAt, name, experimentType, experimentConfig, target, runCount and targetRunCount.
Emulator: HTTP 404 and `$.items` missing entirely, with the same `UnknownOperationError` / `operation not found: ListExperiments` body.
Why: `items` is a required output member, so a client that iterates the list page unconditionally gets a missing-required-member deserialization failure rather than an empty page, and no experiment can be discovered by listing.
Fix: the ListExperiments handler and its dispatch-table registration, same crate as cause 1.
Traces: cloudwatchomni-experiment-create-get-list-delete-lifecycle#task#6 (cluster also covers that fixture's task#11 and cloudwatchomni-experiment-list-newest-first-paging-and-limits#task#8).

Cause 3 of 6: CreateExperiment does not validate experimentConfig.dataset.resultsLogGroup, so the modelled ValidationException for a log group outside the service's prefix is never raised.
AWS: Smithy: DatasetExperimentConfig.resultsLogGroup is required, @length 1..512, pattern ^[\.\-_/#A-Za-z0-9]+$, documented as "The name of a Standard-class log group in the caller's account for run results"; CreateExperiment models ValidationException at HTTP 400. The recording shows the refusal as HTTP 400 with `__type` `com.amazon.cloudwatchomnifrontend#ValidationException` and message `RESULTS_LOG_GROUP_INVALID: experimentConfig.dataset.resultsLogGroup must start with /aws/cloudwatch/experiments/, where the execution role writes and creates results log groups` — the whole sentence is fixed text, including the `RESULTS_LOG_GROUP_INVALID: ` error-code prefix and the required `/aws/cloudwatch/experiments/` prefix; nothing in it is taken from the request. Nothing is created by the refused call.
Emulator: HTTP 404 with `__type` `UnknownOperationError` and message `operation not found: CreateExperiment` — neither the status, the error type nor the message matches, because the request never reaches any validation.
Why: a client that submits a results log group outside the service-owned prefix gets a 404 "no such operation" instead of a 400 ValidationException naming the offending member and the required prefix, so it cannot distinguish a bad parameter from a missing API and cannot surface a fixable error to its user.
Fix: CreateExperiment's input validation (the handler's check on experimentConfig.dataset.resultsLogGroup), once the operation is routed per cause 1.
Traces: cloudwatchomni-experiment-create-get-list-delete-lifecycle#task#7.

Cause 4 of 6: a second ListExperiments path — the paging/newest-first read — is equally unrouted, including its nextToken.
AWS: as cause 2; when more experiments exist than `maxResults`, the 200 response carries both the page of `items` (newest first) and a `nextToken` (@length 1..2048) that resumes the listing.
Emulator: HTTP 404 with both `$.items` and `$.nextToken` missing.
Why: pagination cannot be driven at all — a client sees no continuation token and so concludes the listing is complete after a page it never received.
Fix: same handler and registration as cause 2, including the token-bearing paginated path.
Traces: cloudwatchomni-experiment-list-newest-first-paging-and-limits#task#6.

Cause 5 of 6: ListExperiments does not range-check maxResults, so the Coral validation refusal for an over-limit page size never happens.
AWS: Smithy: ListExperimentsInput.maxResults targets Integer with @range min 1 max 100. A value above the maximum is refused HTTP 400 with `__type` `com.amazon.coral.validate#ValidationException` and the standard Coral constraint message `1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100` — the fixed text is the `<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>` template; the variable parts are the error count, the member name `maxResults` taken from the request, and the limit `100` taken from the model's @range.
Emulator: HTTP 404 with `__type` `UnknownOperationError` and message `operation not found: ListExperiments`.
Why: an over-large page size is accepted-or-404'd rather than refused with a message naming the member and its limit, so a client cannot learn the real page-size ceiling from the service.
Fix: ListExperiments' input validation (the @range check on maxResults), once routed per cause 2.
Traces: cloudwatchomni-experiment-list-newest-first-paging-and-limits#task#9.

Cause 6 of 6: GetExperiment is not dispatched and does not validate experimentId, so the two-error Coral refusal for a malformed id never happens.
AWS: Smithy: GetExperiment, input {experimentId required, @length min 30 max 30, pattern ^exp-[0-9A-Z]{26}$}, output {experiment: ExperimentDetails, required}; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400; @readonly. An id that violates both the length and the pattern is refused HTTP 400 with `__type` `com.amazon.coral.validate#ValidationException` and both violations reported in one message: `2 validation errors detected: Value at 'experimentId' failed to satisfy constraint: Member must have length greater than or equal to 30; Value at 'experimentId' failed to satisfy constraint: Member must satisfy regular expression pattern: exp-[0-9A-Z]{26}` — the fixed text is the Coral template and the semicolon join; the variable parts are the violation count, the member name `experimentId` from the request, and the bound `30` and pattern `exp-[0-9A-Z]{26}` from the model.
Emulator: HTTP 404 with `__type` `UnknownOperationError` and message `operation not found: GetExperiment`.
Why: GetExperiment cannot read an experiment back at all, and a malformed id yields a 404 that a client reads as "experiment absent" or "API absent" rather than the 400 that says the id is syntactically wrong — which sends a caller retrying or re-creating instead of fixing the identifier.
Fix: the GetExperiment handler, its dispatch-table registration, and the @length/@pattern validation on experimentId.
Traces: cloudwatchomni-experiment-list-newest-first-paging-and-limits#task#10.

## Evidence
Cause 1: CreateExperiment — status: expected 200, got 404; $.experiment: missing (expected the created ExperimentDetails with experimentId/experimentArn/createdAt/updatedAt/name/experimentType/experimentConfig/target/runCount/targetRunCount, got None). 10 steps in this cluster.
Cause 2: ListExperiments — status: expected 200, got 404; $.items: missing (expected a one-element ExperimentSummaryList, got None). 3 steps.
Cause 3: CreateExperiment — status: expected 400, got 404; $.__type: expected 'com.amazon.cloudwatchomnifrontend#ValidationException', got 'UnknownOperationError'; $.message: expected 'RESULTS_LOG_GROUP_INVALID: experimentConfig.dataset.resultsLogGroup must start with /aws/cloudwatch/experiments/, where the execution role writes and creates results log groups', got 'operation not found: CreateExperiment'.
Cause 4: ListExperiments — status: expected 200, got 404; $.items missing and $.nextToken missing (both expected present).
Cause 5: ListExperiments — status: expected 400, got 404; $.__type: expected 'com.amazon.coral.validate#ValidationException', got 'UnknownOperationError'; $.message: expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got 'operation not found: ListExperiments'.
Cause 6: GetExperiment — status: expected 400, got 404; $.__type: expected 'com.amazon.coral.validate#ValidationException', got 'UnknownOperationError'; $.message: expected "2 validation errors detected: Value at 'experimentId' failed to satisfy constraint: Member must have length greater than or equal to 30; Value at 'experimentId' failed to satisfy constraint: Member must satisfy regular expression pattern: exp-[0-9A-Z]{26}", got 'operation not found: GetExperiment'.

## Steps to Reproduce
1. Replay fixture cloudwatchomni-completed-run-refuses-late-results and stop at step task#4: CreateExperiment with a valid name, experimentType DATASET, target and experimentConfig.dataset{executionRoleArn, resultsLogGroup} is answered 404 UnknownOperationError instead of 200 with the created experiment (cause 1).
2. Replay cloudwatchomni-experiment-create-get-list-delete-lifecycle: task#6 ListExperiments returns 404 with no items (cause 2); task#7 CreateExperiment with experimentConfig.dataset.resultsLogGroup outside /aws/cloudwatch/experiments/ returns 404 UnknownOperationError instead of 400 ValidationException RESULTS_LOG_GROUP_INVALID (cause 3).
3. Replay cloudwatchomni-experiment-list-newest-first-paging-and-limits: task#6 ListExperiments with a page size smaller than the experiment count returns 404 with neither items nor nextToken (cause 4); task#9 ListExperiments with maxResults above 100 returns 404 UnknownOperationError instead of the Coral 400 (cause 5); task#10 GetExperiment with an experimentId shorter than 30 characters and not matching exp-[0-9A-Z]{26} returns 404 UnknownOperationError instead of the two-violation Coral 400 (cause 6).
4. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all six causes.
