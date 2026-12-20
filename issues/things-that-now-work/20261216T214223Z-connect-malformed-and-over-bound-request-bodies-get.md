Issue-Source: trace-sweep-divergence
Issue-Trace: connect-current-metric-data-filter-combination-and-bound-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-current-metric-data-filter-combination-and-bound-refusals get-current-metric-data-filter-combination-refusals get-metric-data-unsupported-filter-and-queue-bound-refusals evaluate-data-table-values-attribute-name-bounds stop-media-processing-empty-mistyped-and-malformed-ids test-case-execution-identifier-length-bounds contact-attributes-unknown-contact-and-body-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|GetCurrentMetricData|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|GetMetricData|4xx->4xx|$.Message
Issue-Key: connect|GetMetricData|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|EvaluateDataTableValues|4xx->4xx|$.message
Issue-Key: connect|EvaluateDataTableValues|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|StopContactMediaProcessing|4xx->4xx|$.message
Issue-Key: connect|StopContactMediaProcessing|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|StartTestCaseExecution|4xx->4xx|$.message
Issue-Key: connect|StartTestCaseExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|UpdateContactAttributes|4xx->4xx|$.message
Issue-Key: connect|UpdateContactAttributes|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261216T214223Z-connect-input-validation-refusals-echo-the-rejected-value.md
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# connect: malformed and over-bound request bodies get the wrong refusal class and message

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCurrentMetricData

## Description
Six net-new causes, all one family: the emulator's request-body deserialization/validation layer picks the WRONG refusal for a bad body. It answers the blanket "Invalid request body" (under an x-amzn-errortype of BadRequestException, a shape the Connect model does not define at all) where AWS states the specific constraint, and conversely emits a specific Coral or deserializer diagnostic where AWS answers the blanket "Invalid request body". The HTTP status (400) is right in all six; the error type and message are not. Each cause is a separate operation and must be fixed and re-replayed on its own step.

Cause 1 of 6: GetCurrentMetricData — more than 100 Queues in Filters is refused as an unparseable body.
AWS: Smithy: GetCurrentMetricData.Filters targets Filters; Filters.Queues @length min 1 max 100 ("you should specify at least one queue, and can specify up to 100 queues per request"); modeled client errors InvalidParameterException/InvalidRequestException (400). Recorded response: 400, `Message` = "Requesting resource Queue number is more than maximum: 100". Fixed text: "Requesting resource <ResourceKind> number is more than maximum: <max>"; the variable parts are the filter kind named by the request (Queue) and the modeled maximum (100).
Emulator: 400 with `Message` = "Invalid request body" and x-amzn-errortype BadRequestException.
Why: the body IS well formed — only one filter list is over its bound. A client is told its request could not be parsed instead of which filter to trim, and receives an error type that is not in the Connect API, so SDK error-shape matching (InvalidParameterException) does not fire.
Fix: GetCurrentMetricData's Filters validation — bound-check Queues/RoutingProfiles after a successful parse and raise Connect's over-maximum refusal rather than letting the body validator reject the whole document.
Traces: connect-current-metric-data-filter-combination-and-bound-refusals#task#3 (cluster also covers #task#9, #task#10 and get-current-metric-data-filter-combination-refusals#task#2).

Cause 2 of 6: GetMetricData — the same over-maximum Queues filter, same wrong refusal.
AWS: Smithy: GetMetricData.Filters targets the same Filters shape (Queues @length max 100); recorded 400 with `Message` = "Requesting resource Queue number is more than maximum: 100".
Emulator: 400 with `Message` = "Invalid request body", x-amzn-errortype BadRequestException.
Why: as Cause 1, on the historical-metrics operation.
Fix: GetMetricData's Filters validation (shared with Cause 1 if the two are unified).
Traces: get-metric-data-unsupported-filter-and-queue-bound-refusals#task#2.

Cause 3 of 6: EvaluateDataTableValues — an out-of-bounds attribute name is refused as an unparseable body.
AWS: Smithy: EvaluateDataTableValues.Values targets DataTableValueEvaluationSetList; the attribute-name element carries @length min 1 max 127 and @pattern [\p{L}\p{Z}\p{N}\-_.:=@'|]+ (cf. DataTableValueIdentifier.AttributeName). Recorded response: 400, `message` = "1 validation error detected: Value at 'values.1.member.attributeNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 127, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}\\-_.:=@'|]+]" — the composite rendering AWS uses when a member carries several constraints. Fixed text is the template; variable parts are the member path and the constraint list, both derived from the model.
Emulator: 400 with `message` = "Invalid request body", x-amzn-errortype BadRequestException.
Why: the client is told the body is unreadable instead of which element violates which constraint, and gets an unmodeled error type.
Fix: EvaluateDataTableValues' Values validation — validate the parsed member and emit the composite constraint message.
Traces: evaluate-data-table-values-attribute-name-bounds#task#2 (cluster also covers #task#3).

Cause 4 of 6: StopContactMediaProcessing — a mistyped JSON member leaks the deserializer's own text.
AWS: Smithy: StopContactMediaProcessing.ContactId targets ContactId (@length min 1 max 256, a string). Recorded response: 400 with `message` = "Invalid request body" — wholly fixed text, no variable part: AWS does not disclose which member had the wrong JSON type.
Emulator: 400 with `message` = "expected string, got number" and x-amzn-errortype "ValidationException:http://internal.amazon.com/coral/com.amazon.coral.validate/".
Why: "expected string, got number" is emulator-internal deserializer prose; a client asserting AWS's "Invalid request body" never matches, and the message discloses parser internals AWS keeps opaque.
Fix: the JSON body deserializer's error mapping for this operation — a type mismatch while deserializing the body must surface as Connect's constant "Invalid request body" refusal.
Traces: stop-media-processing-empty-mistyped-and-malformed-ids#task#2.

Cause 5 of 6: StartTestCaseExecution — the same deserializer text for a mistyped body member.
AWS: Smithy: StartTestCaseExecution input members TestCaseId/ClientToken are strings (@length max 500). Recorded response: 400 with `message` = "Invalid request body".
Emulator: 400 with `message` = "expected string, got number", x-amzn-errortype ValidationException.
Why: as Cause 4, on a second operation; listed separately because it has its own handler and its own replay step.
Fix: the same body-deserializer error mapping, applied on this operation's path.
Traces: test-case-execution-identifier-length-bounds#task#3.

Cause 6 of 6: UpdateContactAttributes — a null required member is refused with Coral text where AWS answers the blanket refusal.
AWS: Smithy: UpdateContactAttributes.Attributes @required (map). Recorded response: 400 with `message` = "Invalid request body" — fixed text, no member name disclosed.
Emulator: 400 with `message` = "1 validation error detected: Value null at 'attributes' failed to satisfy constraint: Member must not be null", x-amzn-errortype ValidationException.
Why: the inverse of Causes 1-3 and the proof that the choice rule is wrong in both directions: this operation's missing-member refusal is the blanket one on AWS, and the emulator renders a Coral message instead. Clients keying on "Invalid request body" do not match.
Fix: UpdateContactAttributes' input validation — a null/absent Attributes must raise Connect's constant "Invalid request body" refusal rather than the required-member renderer.
Traces: contact-attributes-unknown-contact-and-body-refusals#task#4.

## Evidence
Replay of simparity-wire-aws-v1; all six are verdict=mismatch with status 400 expected and 400 received — only error type and message diverge.

1. connect-current-metric-data-filter-combination-and-bound-refusals#task#3 (GetCurrentMetricData): expected $.Message 'Requesting resource Queue number is more than maximum: 100'; got 'Invalid request body', x-amzn-errortype 'BadRequestException'. Cluster of 4 (also #task#9, #task#10, get-current-metric-data-filter-combination-refusals#task#2).
2. get-metric-data-unsupported-filter-and-queue-bound-refusals#task#2 (GetMetricData): expected $.Message 'Requesting resource Queue number is more than maximum: 100'; got 'Invalid request body', 'BadRequestException'.
3. evaluate-data-table-values-attribute-name-bounds#task#2 (EvaluateDataTableValues): expected $.message "1 validation error detected: Value at 'values.1.member.attributeNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 127, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}\\-_.:=@'|]+]"; got 'Invalid request body', 'BadRequestException'. Cluster of 2 (also #task#3).
4. stop-media-processing-empty-mistyped-and-malformed-ids#task#2 (StopContactMediaProcessing): expected $.message 'Invalid request body'; got 'expected string, got number', x-amzn-errortype 'ValidationException:http://internal.amazon.com/coral/com.amazon.coral.validate/'.
5. test-case-execution-identifier-length-bounds#task#3 (StartTestCaseExecution): expected $.message 'Invalid request body'; got 'expected string, got number', 'ValidationException'.
6. contact-attributes-unknown-contact-and-body-refusals#task#4 (UpdateContactAttributes): expected $.message 'Invalid request body'; got "1 validation error detected: Value null at 'attributes' failed to satisfy constraint: Member must not be null", 'ValidationException'.

Note: BadRequestException is not a shape in the Connect Smithy model (its 400 client errors are InvalidParameterException and InvalidRequestException).

## Steps to Reproduce
Boot the emulator from this checkout and replay the corpus (replay_wire_corpus), or drive the connect data listener directly:
1. POST /metrics/current/{InstanceId} with Filters.Queues holding 101 queue ids -> expect 400 $.Message 'Requesting resource Queue number is more than maximum: 100'; observe 'Invalid request body'.
2. POST /metrics/historical/{InstanceId} with Filters.Queues holding 101 queue ids -> same expectation.
3. POST /data-tables/{InstanceId}/{DataTableId}/values/evaluate with Values[1].AttributeNames holding an out-of-bounds name -> expect the composite constraint message.
4. POST /contact/stop-contact-media-processing with ContactId as a JSON number -> expect 400 $.message 'Invalid request body'.
5. PUT /test-cases/{InstanceId}/{TestCaseId}/start-execution with a body member as a JSON number -> expect 400 $.message 'Invalid request body'.
6. POST /contact/attributes with "Attributes": null -> expect 400 $.message 'Invalid request body'.
Re-replay connect-current-metric-data-filter-combination-and-bound-refusals#task#3 and every step in trace_ids to confirm.
