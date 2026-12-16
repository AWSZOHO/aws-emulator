Issue-Source: trace-sweep-divergence
Issue-Trace: effective-hours-flow-association-user-data-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: effective-hours-flow-association-user-data-refusals connect-current-metric-data-filter-combination-and-bound-refusals get-current-metric-data-filter-combination-refusals get-metric-data-unsupported-filter-and-queue-bound-refusals connect-test-case-executions-filter-bounds-and-arn-instance evaluate-data-table-values-attribute-name-bounds test-case-execution-identifier-length-bounds connect-start-contact-media-processing-unresolved-type-by-identifier-form
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|GetEffectiveHoursOfOperations|4xx->5xx|$.message
Issue-Key: connect|GetEffectiveHoursOfOperations|4xx->5xx|$headers.content-type
Issue-Key: connect|GetEffectiveHoursOfOperations|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: connect|GetEffectiveHoursOfOperations|4xx->5xx|status
Issue-Key: connect|GetCurrentMetricData|4xx->4xx|status
Issue-Key: connect|GetMetricData|4xx->4xx|status
Issue-Key: connect|ListTestCaseExecutions|4xx->4xx|$.message
Issue-Key: connect|ListTestCaseExecutions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|ListTestCaseExecutions|4xx->4xx|status
Issue-Key: connect|EvaluateDataTableValues|4xx->4xx|status
Issue-Key: connect|StartTestCaseExecution|4xx->4xx|status
Issue-Key: connect|StartContactMediaProcessing|4xx->4xx|$.Message
Issue-Related: 20261216T214223Z-connect-input-validation-refusals-echo-the-rejected-value.md
Issue-Related: 20261216T214223Z-connect-malformed-and-over-bound-request-bodies-get.md
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# connect: operations answer the wrong HTTP status — a duplicate service registration 500s, and validation/lookup precedence is inverted

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEffectiveHoursOfOperations

## Description
Seven net-new causes in which the emulator answers a Connect refusal with the wrong HTTP status (or no service answer at all), so a client's status-based branching takes the wrong path. One cause is a dispatch defect; five are precedence defects between input validation, instance/ownership resolution and resource lookup; one gets the status right but names the wrong resource type. Each is a separate cause and must be fixed and re-replayed on its own step.

Cause 1 of 7: a duplicate connect registration makes the request unservable — HTTP 500 instead of a modeled 400.
AWS: Smithy: GetEffectiveHoursOfOperations.ToDate is @required and bound as httpQuery 'toDate'. Recorded response: 400, content-type application/json, `message` = "Missing required request parameters: [toDate]". Fixed text: "Missing required request parameters: [<member list>]"; the variable part is the list of absent required query parameters, derived from the request and the model.
Emulator: HTTP 500, content-type application/x-amz-json-1.1, x-amzn-errortype AmbiguousService, `message` = "2 emulated services all claim requests for 'connect': connect, connect; the request is rejected rather than served by an arbitrary one". The emulator has registered the connect service twice and therefore refuses to route this request at all.
Why: a 500 from the emulator's own router is not an AWS response: SDKs treat it as retryable server failure, the modeled 400 refusal never reaches the client, and the content-type is the RPC-JSON one rather than the REST-JSON one this service uses. Any request landing on the ambiguous route is unservable, so the blast radius is wider than this one step.
Fix: the service-registration/dispatch table — connect must be registered exactly once; separately, GetEffectiveHoursOfOperations must raise the missing-required-query-parameter refusal.
Traces: effective-hours-flow-association-user-data-refusals#task#3.

Cause 2 of 7: GetCurrentMetricData — instance-ownership resolution runs before filter validation, turning a 400 into a 404.
AWS: Smithy: GetCurrentMetricData.Filters targets Filters (Queues and RoutingProfiles are distinct members); modeled errors include InvalidParameterException (400) and ResourceNotFoundException (404). Recorded response: 400 with `Message` = "You cannot filter by both Queue and Routing Profile." — wholly fixed text. AWS refuses the mutually exclusive filter combination before it concerns itself with the instance.
Emulator: HTTP 404 ResourceNotFoundException with `Message` = "AWS account: <accountId> doesn't own instance <InstanceId>" — it resolves instance ownership first and never reaches the filter check.
Why: the client sees "instance not found" for a request whose only fault is an illegal filter combination; status-based retry/branching and the operator-facing diagnosis are both wrong.
Fix: GetCurrentMetricData's handler ordering — validate the Filters combination before resolving the instance.
Traces: connect-current-metric-data-filter-combination-and-bound-refusals#task#1 (cluster of 6: also #task#5, #task#6, #task#7, get-current-metric-data-filter-combination-refusals#task#1 and #task#3).

Cause 3 of 7: GetMetricData — an unsupported channel filter is answered 404 instead of the 400 refusal.
AWS: Smithy: Filters.Channels @length max 4; modeled InvalidParameterException (400). Recorded response: 400 with `Message` = "This channel EMAIL is not supported yet". Fixed text: "This channel <Channel> is not supported yet"; the variable part is the channel value from the request.
Emulator: HTTP 404 ResourceNotFoundException, `Message` = "AWS account: <accountId> doesn't own instance <InstanceId>".
Why: as Cause 2 — ownership resolution pre-empts the channel check, so the client cannot learn that the channel, not the instance, is the problem.
Fix: GetMetricData's handler ordering plus its channel-support check.
Traces: get-metric-data-unsupported-filter-and-queue-bound-refusals#task#3 (cluster also covers #task#5).

Cause 4 of 7: ListTestCaseExecutions — an over-length testCaseId query parameter is answered 404 instead of 400.
AWS: Smithy: ListTestCaseExecutions.TestCaseId is httpQuery 'testCaseId' with @length max 500; the recorded refusal is the Coral length refusal at 256. Recorded response: 400, `message` = "1 validation error detected: Value at 'testCaseId' failed to satisfy constraint: Member must have length less than or equal to 256" (template fixed; member name and bound are the variable parts).
Emulator: HTTP 404 ResourceNotFoundException, `message` = "The specified resource was not found."
Why: input validation of the query parameter must precede resource lookup; as filed the client gets 404 for a malformed request and cannot distinguish "no such execution" from "bad parameter".
Fix: ListTestCaseExecutions' input validation, run before the instance/test-case lookup.
Traces: connect-test-case-executions-filter-bounds-and-arn-instance#task#1.

Cause 5 of 7: EvaluateDataTableValues — the inverse precedence error, 400 instead of the recorded 404.
AWS: Smithy: EvaluateDataTableValues.DataTableId is an httpLabel with @length min 1 max 256; modeled ResourceNotFoundException (404). Recorded response: 404 with `message` = "Instance not found." — wholly fixed text: AWS resolves the instance first and never reports the label-length fault.
Emulator: HTTP 400 with "1 validation error detected: Value '<the 257-character dataTableId, truncated>' at 'dataTableId' failed to satisfy constraint: Member must have length less than or equal to 256" and x-amzn-errortype "ValidationException:http://internal.amazon.com/coral/com.amazon.coral.validate/".
Why: the precedence is inverted in the other direction on this operation, so a client probing an unknown instance is told its path label is too long; status-based handling again diverges.
Fix: EvaluateDataTableValues' handler ordering — resolve the instance before validating the DataTableId label.
Traces: evaluate-data-table-values-attribute-name-bounds#task#4.

Cause 6 of 7: StartTestCaseExecution — 400 instead of the recorded 404 for an over-length instanceId.
AWS: Smithy: StartTestCaseExecution.InstanceId is an httpLabel with @length min 1 max 100; modeled ResourceNotFoundException (404). Recorded response: 404 with `message` = "The specified resource was not found." (the ResourceNotFoundException documentation text; wholly fixed).
Emulator: HTTP 400 with "1 validation error detected: Value '<the 101-character instanceId>' at 'instanceId' failed to satisfy constraint: Member must have length less than or equal to 100", x-amzn-errortype ValidationException.
Why: as Cause 5 — this operation reports an identifier-length refusal where AWS reports not-found, and additionally echoes the rejected identifier.
Fix: StartTestCaseExecution's handler ordering — resolve the instance before applying the InstanceId label length check.
Traces: test-case-execution-identifier-length-bounds#task#2.

Cause 7 of 7: StartContactMediaProcessing — the not-found message names the wrong resource type token.
AWS: Smithy: StartContactMediaProcessing.ContactId targets ContactId (@length min 1 max 256); modeled ResourceNotFoundException (404, Message only). Recorded response: 404 with `Message` = "Resource not found of Type: ContactId". Fixed text: "Resource not found of Type: <Type>"; the variable part is the type token, and Connect names it after the request member that could not be resolved (ContactId).
Emulator: 404 with `Message` = "Resource not found of Type: CONTACT" — an internal entity-kind constant instead of the member-named token.
Why: the status is right but the message is not AWS's; a client or test keying on the type token inside the message reads a value Connect never emits.
Fix: the not-found refusal construction in StartContactMediaProcessing's handler — the type token must be the unresolved request member's name.
Traces: connect-start-contact-media-processing-unresolved-type-by-identifier-form#task#2 (cluster also covers #task#6).

## Evidence
Replay of simparity-wire-aws-v1; each cause is one divergence cluster, verdict=mismatch.

1. effective-hours-flow-association-user-data-refusals#task#3 (GetEffectiveHoursOfOperations): expected 400 / $.message 'Missing required request parameters: [toDate]' / content-type application/json; got 500, x-amzn-errortype 'AmbiguousService', content-type 'application/x-amz-json-1.1', message "2 emulated services all claim requests for 'connect': connect, connect; the request is rejected rather than served by an arbitrary one".
2. connect-current-metric-data-filter-combination-and-bound-refusals#task#1 (GetCurrentMetricData): expected 400 / $.Message 'You cannot filter by both Queue and Routing Profile.'; got 404 ResourceNotFoundException / "AWS account: 000000000000 doesn't own instance a57495f5-ebbd-4777-835f-9e43938be234" (the account/instance values are per-run; the defect is the 404 and the ownership wording). Cluster of 6.
3. get-metric-data-unsupported-filter-and-queue-bound-refusals#task#3 (GetMetricData): expected 400 / 'This channel EMAIL is not supported yet'; got 404 ResourceNotFoundException / "AWS account: ... doesn't own instance ...". Cluster of 2.
4. connect-test-case-executions-filter-bounds-and-arn-instance#task#1 (ListTestCaseExecutions): expected 400 / "1 validation error detected: Value at 'testCaseId' failed to satisfy constraint: Member must have length less than or equal to 256"; got 404 ResourceNotFoundException / 'The specified resource was not found.'.
5. evaluate-data-table-values-attribute-name-bounds#task#4 (EvaluateDataTableValues): expected 404 / 'Instance not found.'; got 400 / "1 validation error detected: Value 'tttt…[257 bytes]' at 'dataTableId' failed to satisfy constraint: Member must have length less than or equal to 256".
6. test-case-execution-identifier-length-bounds#task#2 (StartTestCaseExecution): expected 404 / 'The specified resource was not found.'; got 400 / "1 validation error detected: Value 'iiii…' at 'instanceId' failed to satisfy constraint: Member must have length less than or equal to 100".
7. connect-start-contact-media-processing-unresolved-type-by-identifier-form#task#2 (StartContactMediaProcessing): expected 404 / 'Resource not found of Type: ContactId'; got 404 / 'Resource not found of Type: CONTACT'. Cluster of 2.

## Steps to Reproduce
Boot the emulator from this checkout and replay the corpus (replay_wire_corpus), or drive the connect data listener directly:
1. GET /effective-hours-of-operations/{InstanceId}/{HoursOfOperationId}?fromDate=YYYY-MM-DD (omit toDate) -> expect 400 'Missing required request parameters: [toDate]'; observe HTTP 500 AmbiguousService. Also check the registration table: 'connect' is bound twice.
2. POST /metrics/current/{InstanceId} (unknown instance) with both Filters.Queues and Filters.RoutingProfiles set -> expect 400 'You cannot filter by both Queue and Routing Profile.'; observe 404.
3. POST /metrics/historical/{InstanceId} with Filters.Channels=[EMAIL] -> expect 400 'This channel EMAIL is not supported yet'; observe 404.
4. GET /test-case-executions/{InstanceId}?testCaseId=<257+ chars> -> expect 400 validation refusal; observe 404.
5. POST /data-tables/{InstanceId}/<257-char dataTableId>/values/evaluate for an unseeded instance -> expect 404 'Instance not found.'; observe 400.
6. PUT /test-cases/<101-char instanceId>/{TestCaseId}/start-execution -> expect 404 'The specified resource was not found.'; observe 400.
7. POST /contact/start-contact-media-processing with an unknown ContactId -> expect 404 'Resource not found of Type: ContactId'; observe 'Resource not found of Type: CONTACT'.
Re-replay effective-hours-flow-association-user-data-refusals#task#3 and every step in trace_ids to confirm.
