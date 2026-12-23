Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.metric-data-query-definition-duplicate-path-rejected cloudwatch.concurrent-creates-on-one-path-losers-rejected cloudwatch.query-definition-update-onto-taken-path-rejected cloudwatch.metric-data-query-definition-update-keeps-id-and-created-at cloudwatch.query-definition-list-summary-matches-get-for-each-query-type cloudwatch.dynamic-label-resolves-six-values-and-a-seventh-is-rejected cloudwatch.dynamic-label-with-two-label-placeholders-rejected cloudwatch.remove-empty-drops-the-unpublished-series-and-slice-skips-the-top-sorted-one cloudwatch.search-quoted-dimension-key-matches-unquoted-key cloudwatch.composite-alarm-included-tag-keys-limit-sns-notification-tags
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.metric-data-query-definition-duplicate-path-rejected|run#9|AssertionError|assert got == conflict, f"a second create on a taken path answered {got!r}, expected {conflict!r}"
Issue-Key: cloudwatch.concurrent-creates-on-one-path-losers-rejected|run#10|AssertionError|assert message.startswith("A query with path '") and message.endswith(
Issue-Key: cloudwatch.query-definition-update-onto-taken-path-rejected|run#10|AssertionError|assert _templated(got, "ConflictException", "A query with path '", "' already exists."), (
Issue-Key: cloudwatch.metric-data-query-definition-update-keeps-id-and-created-at|run#32|AssertionError|assert (code, msg) == ("ResourceNotFoundException", f"No query found with id '{def_id}'."), (
Issue-Key: cloudwatch|GetMetricDataQueryDefinition|ResourceNotFoundException
Issue-Key: cloudwatch.dynamic-label-resolves-six-values-and-a-seventh-is-rejected|_refusal#18|AssertionError|raise AssertionError(f"a label with seven dynamic values was accepted: {resp['MetricDataResults']!r}")
Issue-Key: cloudwatch.dynamic-label-with-two-label-placeholders-rejected|_refusal#15|AssertionError|raise AssertionError(f"a label with two LABEL placeholders was accepted: {resp['MetricDataResults']!r}")
Issue-Key: cloudwatch|GetMetricData|ValidationError
Issue-Key: cloudwatch.search-quoted-dimension-key-matches-unquoted-key|_poll_until#8|Timeout|time.sleep(delay)
Issue-Key: cloudwatch.composite-alarm-included-tag-keys-limit-sns-notification-tags|run#23|AssertionError|assert payload.get("AlarmTagsStatus") == "SUCCESS", (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudwatch: 7 net-new causes in GetMetricData expressions/labels/SEARCH, query-definition refusal messages and composite-alarm notification payloads

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Seven net-new root causes across CloudWatch's data plane (GetMetricData expressions, dynamic labels, SEARCH), the metric-data query-definition store's refusal messages, and the composite-alarm notification payload. The open wire issues 20261217T020457Z-monitoring-cloudwatch-metric-data-query-definitions-are-not-persisted.md and 20261217T020457Z-monitoring-cloudwatch-query-definition-and-metric-stream-refusals-use.md describe the same CLASS for causes 1 and 2 but do not carry these replay keys, and the replay marked none of these checks as owned.

Cause 1 of 7: the duplicate-Path ConflictException message is the emulator's own sentence.
AWS: a PutMetricDataQueryDefinition whose Path is already held by another definition is refused with code ConflictException and message "A query with path '<path>' already exists." — fixed text with the Path copied verbatim from the request. The same message is used whether the collision comes from a second create, from a concurrent race on one path, or from an update that moves a definition onto a held path. Smithy: PutMetricDataQueryDefinition is @idempotent and models ConflictException (HTTP 409); ConflictException.Message @length 1-255.
Emulator: the code is right but the message is always 'The path must be unique in your account and Region.' — it never names the colliding path.
Why: a client that resolves a path collision by reading the offending path out of the message (or matches AWS's text) gets nothing to act on, and concurrent writers cannot tell which path lost.
Fix: PutMetricDataQueryDefinition's conflict path — the ConflictException message template.
Traces: cloudwatch.metric-data-query-definition-duplicate-path-rejected, cloudwatch.concurrent-creates-on-one-path-losers-rejected, cloudwatch.query-definition-update-onto-taken-path-rejected.

Cause 2 of 7: ResourceNotFoundException for a missing query definition carries no Message.
AWS: GetMetricDataQueryDefinition for an Id that does not exist (including one just deleted) answers code ResourceNotFoundException with message "No query found with id '<id>'." — fixed text with the Id copied verbatim from the request. Smithy: GetMetricDataQueryDefinition models ResourceNotFoundException (HTTP 404) whose shape carries ResourceType, ResourceId and Message.
Emulator: the error code is right but Message is the empty string.
Why: SDK clients surface an empty error message, so a missing definition cannot be told apart from any other 404 and message-keyed branches never fire.
Fix: the ResourceNotFoundException construction/serializer for the query-definition read path — populate Message with the modeled template.
Traces: cloudwatch.metric-data-query-definition-update-keeps-id-and-created-at, cloudwatch.query-definition-list-summary-matches-get-for-each-query-type.

Cause 3 of 7: a label with more than six dynamic values is accepted.
AWS: a MetricDataQuery Label holds at most six dynamic-value expressions; a seventh is refused with code ValidationError and message "Error in label '<query id>': Limit of 6 label expressions exceeded." — fixed text with the query Id taken from the request. (Documented at graph-dynamic-labels; recorded behavior for the message.)
Emulator: GetMetricData with Label 'avg=${AVG} first=${FIRST} last=${LAST} min=${MIN} max=${MAX} sum=${SUM} n=${DATAPOINT_COUNT}' is accepted and all seven values are resolved into the returned Label.
Why: a dashboard/label built past the documented cap works against the emulator and then breaks with a 400 against AWS.
Fix: GetMetricData's dynamic-label resolver — count the label expressions and refuse above six.
Traces: cloudwatch.dynamic-label-resolves-six-values-and-a-seventh-is-rejected.

Cause 4 of 7: a label naming ${LABEL} twice is accepted.
AWS: ${LABEL} may appear at most once in a label; two occurrences are refused (ValidationError, the label-expression refusal for that query id) and no series is returned.
Emulator: Label '${LABEL} ${LABEL}' is accepted and returns a series labelled 'Throughput Throughput'.
Why: same as cause 3 — an invalid label silently renders instead of being refused.
Fix: GetMetricData's dynamic-label resolver — reject a repeated ${LABEL} placeholder.
Traces: cloudwatch.dynamic-label-with-two-label-placeholders-rejected.

Cause 5 of 7: SLICE over SORT(REMOVE_EMPTY(METRICS())) is refused as malformed.
AWS: the metric-math expression 'SLICE(SORT(REMOVE_EMPTY(METRICS()), SUM, DESC), 1)' is valid — SLICE takes the array produced by SORT and a single start index, and the result is the sorted array with the top series dropped. METRICS() returns every input series (the unpublished one empty), REMOVE_EMPTY keeps only the series with datapoints.
Emulator: GetMetricData refuses the whole request with code ValidationError and message "Error in expression 'rest': SLICE takes an array of time series and the two indexes to cut it at" — it demands two indexes and so rejects the one-argument form.
Why: a legal array-math expression cannot be evaluated at all; every query that mixes SORT/SLICE fails, and the error wrongly states SLICE's arity.
Fix: GetMetricData's metric-math SLICE implementation — accept the single start-index form.
Traces: cloudwatch.remove-empty-drops-the-unpublished-series-and-slice-skips-the-top-sorted-one.

Cause 6 of 7: a SEARCH designator whose dimension key is double-quoted matches nothing.
AWS: in a SEARCH expression a double-quoted dimension key designates the same key as the unquoted form, with and without a quoted metric schema: Namespace="<ns>" MetricName="<m>" "Environment"="local", {"<ns>","Environment","Service"} MetricName="<m>" "Environment"="local" and Namespace="<ns>" MetricName="<m>" Environment="local" all select exactly the one series whose Environment dimension is 'local', labelled identically, and exclude every decoy.
Emulator: the quoted-key forms never return a series with datapoints — the check polls GetMetricData until its budget runs out and is killed at the 60 s cap while waiting for every SEARCH form to return data.
Why: a dashboard or alarm whose SEARCH quotes its dimension keys (the form AWS's own console emits) silently graphs nothing.
Fix: GetMetricData's SEARCH expression parser — a double-quoted dimension key must resolve to the same key as the unquoted one.
Traces: cloudwatch.search-quoted-dimension-key-matches-unquoted-key.

Cause 7 of 7: the composite-alarm SNS notification omits AlarmTagsStatus.
AWS: when a composite alarm carries ActionConfiguration.AlarmTagsPropagation with Enabled true, the JSON message published to its AlarmActions topic carries AlarmTagsStatus 'SUCCESS' alongside AlarmTags, the list of the alarm's tags restricted to IncludedTagKeys (a listed key the alarm does not carry is not invented, and a tag added later under an unlisted key is left out).
Emulator: the notification arrives with the right AlarmName/AlarmRule/NewStateReason but AlarmTagsStatus absent (None), so the tag-propagation outcome is never reported.
Why: a subscriber that branches on AlarmTagsStatus to know whether the tag snapshot is trustworthy sees no status at all and must treat every notification as untagged.
Fix: the composite-alarm notification serializer — emit AlarmTagsStatus beside AlarmTags when AlarmTagsPropagation is enabled.
Traces: cloudwatch.composite-alarm-included-tag-keys-limit-sns-notification-tags.

## Evidence
Cause 1: expected ('ConflictException', "A query with path '<path>' already exists."); actual ('ConflictException', 'The path must be unique in your account and Region.') (cloudwatch.metric-data-query-definition-duplicate-path-rejected; the same wording is returned to the losing concurrent create and to an update onto a held path).
Cause 2: expected ('ResourceNotFoundException', "No query found with id '<id>'."); actual ('ResourceNotFoundException', '') (cloudwatch.metric-data-query-definition-update-keeps-id-and-created-at; cloudwatch.query-definition-list-summary-matches-get-for-each-query-type reports the message as '').
Cause 3: expected ('ValidationError', "Error in label 'gauge': Limit of 6 label expressions exceeded."); actual HTTP 200 with Label 'avg=7 first=4 last=9 min=1 max=14 sum=28 n=4'.
Cause 4: expected a refusal; actual HTTP 200 with Label 'Throughput Throughput'.
Cause 5: expected StatusCode Complete for ids everything/nonempty/rest; actual (ValidationError) "Error in expression 'rest': SLICE takes an array of time series and the two indexes to cut it at" — the whole GetMetricData call fails.
Cause 6: expected each of the three SEARCH forms (unquoted key, quoted key, quoted schema + quoted key) to return exactly one series with value 42.0 at the published minute; actual the check times out at 60.0 s still polling for every form to return datapoints.
Cause 7: expected payload AlarmTagsStatus == 'SUCCESS' with AlarmTags [('owner','platform'),('region-group','west')]; actual AlarmTagsStatus was None.
Smithy references (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801): PutMetricDataQueryDefinition @idempotent, errors ConflictException[409]/LimitExceededException/ResourceNotFoundException[404]; GetMetricDataQueryDefinition @readonly, error ResourceNotFoundException[404] {ResourceType, ResourceId, Message}; DefinitionPath @length 1-1024, DefinitionId @length 1-64 @pattern ^[a-zA-Z0-9-]{1,64}$.

## Steps to Reproduce
1. Replay cloudwatch.metric-data-query-definition-duplicate-path-rejected: create a definition, then PutMetricDataQueryDefinition again on the same Path and compare the ConflictException message with "A query with path '<path>' already exists.". Same for cloudwatch.concurrent-creates-on-one-path-losers-rejected (five concurrent creates on one path) and cloudwatch.query-definition-update-onto-taken-path-rejected.
2. Replay cloudwatch.metric-data-query-definition-update-keeps-id-and-created-at: delete a definition, then GetMetricDataQueryDefinition for its Id and compare the message with "No query found with id '<id>'.".
3. Replay cloudwatch.dynamic-label-resolves-six-values-and-a-seventh-is-rejected: GetMetricData with a Label holding seven ${...} dynamic values.
4. Replay cloudwatch.dynamic-label-with-two-label-placeholders-rejected: GetMetricData with Label '${LABEL} ${LABEL}'.
5. Replay cloudwatch.remove-empty-drops-the-unpublished-series-and-slice-skips-the-top-sorted-one: GetMetricData with expression 'SLICE(SORT(REMOVE_EMPTY(METRICS()), SUM, DESC), 1)'.
6. Replay cloudwatch.search-quoted-dimension-key-matches-unquoted-key: publish one target series plus two decoys, then GetMetricData with SEARCH terms using a quoted dimension key, with and without a quoted metric schema.
7. Replay cloudwatch.composite-alarm-included-tag-keys-limit-sns-notification-tags: PutCompositeAlarm with ActionConfiguration.AlarmTagsPropagation {Enabled: true, IncludedTagKeys: [owner, region-group, severity]}, SetAlarmState ALARM, and read the SNS->SQS payload.
