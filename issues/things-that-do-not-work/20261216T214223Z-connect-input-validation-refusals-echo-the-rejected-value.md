Issue-Source: trace-sweep-divergence
Issue-Trace: data-table-value-batch-and-list-bound-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: data-table-value-batch-and-list-bound-refusals connect-current-metric-data-filter-combination-and-bound-refusals effective-hours-flow-association-user-data-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|BatchDescribeDataTableValue|4xx->4xx|$.message
Issue-Key: connect|BatchDescribeDataTableValue|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|ListDataTableValues|4xx->4xx|$.message
Issue-Key: connect|ListDataTableValues|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|BatchCreateDataTableValue|4xx->4xx|$.message
Issue-Key: connect|BatchCreateDataTableValue|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|BatchUpdateDataTableValue|4xx->4xx|$.message
Issue-Key: connect|BatchUpdateDataTableValue|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|GetCurrentMetricData|4xx->4xx|$.Message
Issue-Key: connect|GetEffectiveHoursOfOperations|4xx->4xx|$.Message
Issue-Key: connect|GetEffectiveHoursOfOperations|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|GetFlowAssociation|4xx->4xx|$.Message
Issue-Key: connect|GetFlowAssociation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|GetCurrentUserData|4xx->4xx|$.Message
Issue-Key: connect|GetCurrentUserData|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# connect: input-validation refusals echo the rejected value and replace Connect's own refusal wording with generic Coral text

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDescribeDataTableValue

## Description
Eight net-new causes, all one family: when Amazon Connect refuses a request on an input constraint, the emulator answers HTTP 400 as AWS does but renders the message with its own text. Two sub-shapes recur. (a) For the Coral-rendered constraint refusals, Connect states the failing member path and the constraint but NOT the rejected value; the emulator interpolates the value into the template. (b) For members where Connect has its own hand-written refusal prose, the emulator substitutes the generic Coral 'N validation error detected: ...' rendering instead. Each cause below is a separate operation/member and must be fixed and re-replayed individually.

The open issue 20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry.md records the same family for SearchQueues and DescribeQueue; it carries only those two replay keys and does NOT cover any operation named here.

Cause 1 of 8: BatchDescribeDataTableValue — rejected AttributeName value echoed into the message.
AWS: Smithy: BatchDescribeDataTableValue.Values targets DataTableValueIdentifierList; DataTableValueIdentifier.AttributeName @length min 1 max 127, @pattern ^[\p{L}\p{Z}\p{N}\-_.:=@'|]+$; modeled errors InvalidParameterException/InvalidRequestException (400). Recorded response: 400, body member `message`, text "1 validation error detected: Value at 'values.1.member.attributeName' failed to satisfy constraint: Member must have length less than or equal to 127". Fixed text of the template: "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>"; the variable parts are the member path, derived from the request's shape position, and the bound, taken from the model (127). The rejected string itself is NOT part of AWS's message for this member.
Emulator: 400 with "1 validation error detected: Value '<the whole 128-character attribute name>' at 'values.1.member.attributeName' failed to satisfy constraint: Member must have length less than or equal to 127" — i.e. an extra "Value '<rejected value>' at" clause.
Why: a client matching or logging the refusal text sees a message whose length and content vary with the rejected input; assertions on Connect's refusal text fail, and oversized attribute names are reflected back into log/metric fields that AWS deliberately keeps value-free.
Fix: the shared Coral-style constraint-message formatter used by this operation's input validation — it must omit the value clause for constrained string members.
Traces: data-table-value-batch-and-list-bound-refusals#task#2 (also #task#3).

Cause 2 of 8: ListDataTableValues — rejected maxResults value echoed into the message.
AWS: Smithy: ListDataTableValues.MaxResults targets MaxResult1000, @range min 1 max 1000, bound as httpQuery 'maxResults'. Recorded response: 400, `message` = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000". Fixed text as in Cause 1; variable parts are the member name and the modeled ceiling (1000).
Emulator: 400 with "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000".
Why: same as Cause 1 for a numeric member — the refusal text is not AWS's.
Fix: the same constraint-message formatter, range branch, in this operation's input validation.
Traces: data-table-value-batch-and-list-bound-refusals#task#4.

Cause 3 of 8: BatchCreateDataTableValue — empty Values list refusal renders an item count.
AWS: Smithy: BatchCreateDataTableValue.Values @required, @length min 1. Recorded response: 400, `message` = "1 validation error detected: Value at 'values' failed to satisfy constraint: Member must have length greater than or equal to 1". Variable parts: member name and the modeled minimum (1).
Emulator: 400 with "1 validation error detected: Value '0 items' at 'values' failed to satisfy constraint: Member must have length greater than or equal to 1" — an emulator-authored "'<n> items'" rendering of the collection.
Why: the message is not AWS's, and "0 items" is a formatting invention that no AWS refusal produces for a collection member.
Fix: the same formatter, collection-length branch, in this operation's input validation.
Traces: data-table-value-batch-and-list-bound-refusals#task#6.

Cause 4 of 8: BatchUpdateDataTableValue — same empty-Values refusal, same invented item-count clause.
AWS: Smithy: BatchUpdateDataTableValue.Values @required, @length min 1; recorded 400 `message` = "1 validation error detected: Value at 'values' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: 400 with "1 validation error detected: Value '0 items' at 'values' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as Cause 3; listed separately because this operation has its own handler and must be re-replayed on its own step.
Fix: this operation's input validation (or the shared formatter, if the two are unified).
Traces: data-table-value-batch-and-list-bound-refusals#task#7.

Cause 5 of 8: GetCurrentMetricData — an unsortable metric name is refused with a generic parameter message.
AWS: Smithy: GetCurrentMetricData.SortCriteria targets CurrentMetricSortCriteriaMaxOne (@length max 1); modeled error InvalidParameterException (400). Recorded response: 400, `Message` = "The metric name SLOTS_ACTIVE is not valid for sorting." Fixed text: "The metric name <MetricName> is not valid for sorting."; the only variable part is the metric name taken from the request's SortCriteria entry.
Emulator: 400 with `Message` = "Invalid parameter: SortCriteria" — a constant that names the member instead of stating the rule, and never names the metric.
Why: a client cannot tell which metric it must drop from SortCriteria; the message carries strictly less information than AWS's and does not match it.
Fix: GetCurrentMetricData's SortCriteria validation — it must check the metric name against the sortable set and word the refusal per metric.
Traces: connect-current-metric-data-filter-combination-and-bound-refusals#task#2.

Cause 6 of 8: GetEffectiveHoursOfOperations — a misformatted FromDate is refused with Coral text instead of Connect's 'Invalid date'.
AWS: Smithy: FromDate/ToDate target HoursOfOperationOverrideYearMonthDayDateFormat, @pattern ^\d{4}-\d{2}-\d{2}$, bound as httpQuery fromDate/toDate, both @required; modeled errors InvalidParameterException/InvalidRequestException (400). Recorded response: 400 with `Message` = "Invalid date" — wholly fixed text, no variable part.
Emulator: 400 with `Message` = "1 validation error detected: Value '2027/03/01' at 'fromDate' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d{4}-\\d{2}-\\d{2}$" (x-amzn-errortype ValidationException).
Why: Connect refuses these date query parameters in its own handler with a short constant; a client matching "Invalid date" sees an unrecognised Coral message and additionally receives the rejected date echoed back.
Fix: GetEffectiveHoursOfOperations' FromDate/ToDate validation — the pattern failure must be mapped to Connect's own 'Invalid date' refusal rather than the generic pattern renderer.
Traces: effective-hours-flow-association-user-data-refusals#task#2.

Cause 7 of 8: GetFlowAssociation — an off-enum ResourceType is refused with a Coral enum dump instead of Connect's prose.
AWS: Smithy: GetFlowAssociation.ResourceType targets FlowAssociationResourceType (values SMS_PHONE_NUMBER, INBOUND_EMAIL, OUTBOUND_EMAIL, ANALYTICS_CONNECTOR, WHATSAPP_MESSAGING_PHONE_NUMBER), @required, bound as an httpLabel. Recorded response: 400 with `Message` = "Invalid parameter value for ResourceType" — fixed text naming the member; no value and no enum list.
Emulator: 400 with `Message` = "1 validation error detected: Value 'PAGER_NUMBER' at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [SMS_PHONE_NUMBER, INBOUND_EMAIL, OUTBOUND_EMAIL, ANALYTICS_CONNECTOR, WHATSAPP_MESSAGING_PHONE_NUMBER]".
Why: the message is not AWS's, and it leaks the full enum set and the rejected label where AWS gives neither.
Fix: GetFlowAssociation's ResourceType (URI label) validation — map the enum failure to Connect's constant refusal.
Traces: effective-hours-flow-association-user-data-refusals#task#5.

Cause 8 of 8: GetCurrentUserData — an over-ceiling MaxResults is refused with Coral text instead of Connect's quota prose.
AWS: Smithy: GetCurrentUserData.MaxResults targets MaxResult100, @range min 1 max 100. Recorded response: 400 with `Message` = "Requesting maxResults is breaching the upper limit: 100". Fixed text: "Requesting maxResults is breaching the upper limit: <max>"; the variable part is the modeled ceiling (100), not the rejected value.
Emulator: 400 with `Message` = "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Why: the metrics operations word their own paging-ceiling refusal; a client that keys on it sees an unrelated message and the rejected value echoed back.
Fix: GetCurrentUserData's MaxResults validation — use Connect's metrics-family upper-limit wording.
Traces: effective-hours-flow-association-user-data-refusals#task#7.

## Evidence
Replay of simparity-wire-aws-v1 (score 47.7%); every cause below is one divergence cluster, verdict=mismatch, status matched (400) and only the message diverged.

1. data-table-value-batch-and-list-bound-refusals#task#2 (BatchDescribeDataTableValue) expected $.message "1 validation error detected: Value at 'values.1.member.attributeName' failed to satisfy constraint: Member must have length less than or equal to 127"; got "1 validation error detected: Value 'nnnn...(128 n's)' at 'values.1.member.attributeName' failed to satisfy constraint: Member must have length less than or equal to 127". Cluster also covers #task#3.
2. data-table-value-batch-and-list-bound-refusals#task#4 (ListDataTableValues) expected "...Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"; got "...Value '1001' at 'maxResults' ...".
3. data-table-value-batch-and-list-bound-refusals#task#6 (BatchCreateDataTableValue) expected "...Value at 'values' failed to satisfy constraint: Member must have length greater than or equal to 1"; got "...Value '0 items' at 'values' ...".
4. data-table-value-batch-and-list-bound-refusals#task#7 (BatchUpdateDataTableValue) expected "...Value at 'values' failed to satisfy constraint: Member must have length greater than or equal to 1"; got "...Value '0 items' at 'values' ...".
5. connect-current-metric-data-filter-combination-and-bound-refusals#task#2 (GetCurrentMetricData) expected $.Message 'The metric name SLOTS_ACTIVE is not valid for sorting.'; got 'Invalid parameter: SortCriteria'.
6. effective-hours-flow-association-user-data-refusals#task#2 (GetEffectiveHoursOfOperations) expected $.Message 'Invalid date'; got "1 validation error detected: Value '2027/03/01' at 'fromDate' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d{4}-\\d{2}-\\d{2}$".
7. effective-hours-flow-association-user-data-refusals#task#5 (GetFlowAssociation) expected $.Message 'Invalid parameter value for ResourceType'; got "1 validation error detected: Value 'PAGER_NUMBER' at 'resourceType' failed to satisfy constraint: Member must satisfy enum value set: [...]".
8. effective-hours-flow-association-user-data-refusals#task#7 (GetCurrentUserData) expected $.Message 'Requesting maxResults is breaching the upper limit: 100'; got "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or issue the requests directly against the connect data listener:
1. POST /data-tables/{InstanceId}/{DataTableId}/values/describe with Values[1].AttributeName 128 characters long -> compare $.message with the recorded text (no "Value '<value>' at" clause).
2. POST /data-tables/{InstanceId}/{DataTableId}/values/list?maxResults=1001 -> compare $.message.
3. POST /data-tables/{InstanceId}/{DataTableId}/values/create with Values=[] -> compare $.message.
4. POST /data-tables/{InstanceId}/{DataTableId}/values/update with Values=[] -> compare $.message.
5. POST /metrics/current/{InstanceId} with SortCriteria naming SLOTS_ACTIVE -> compare $.Message.
6. GET /effective-hours-of-operations/{InstanceId}/{HoursOfOperationId}?fromDate=2027/03/01&toDate=... -> compare $.Message.
7. GET /flow-associations/{InstanceId}/{ResourceId}/PAGER_NUMBER -> compare $.Message.
8. POST /metrics/userdata/{InstanceId} with MaxResults=101 -> compare $.Message.
Re-replay all eight fixture steps listed in trace_ids plus data-table-value-batch-and-list-bound-refusals#task#2 to confirm the fix.
