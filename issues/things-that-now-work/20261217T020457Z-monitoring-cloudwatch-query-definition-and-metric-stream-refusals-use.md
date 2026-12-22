Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-list-query-definitions-next-token-pattern
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-list-query-definitions-next-token-pattern cloudwatch-metric-data-query-definition-input-bounds cloudwatch-query-definition-id-and-path-pattern cloudwatch-query-definition-id-length-edge query-definition-delete-id-64-characters-accepted-65-refused metric-stream-statistics-metric-name-255-accepted-256-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|ListMetricDataQueryDefinitions|4xx->2xx|$.__type
Issue-Key: monitoring|ListMetricDataQueryDefinitions|4xx->2xx|$.message
Issue-Key: monitoring|ListMetricDataQueryDefinitions|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: monitoring|ListMetricDataQueryDefinitions|4xx->2xx|status
Issue-Key: monitoring|PutMetricDataQueryDefinition|4xx->4xx|$.message
Issue-Key: monitoring|GetMetricDataQueryDefinition|4xx->4xx|$.message
Issue-Key: monitoring|DeleteMetricDataQueryDefinition|4xx->4xx|$.message
Issue-Key: monitoring|PutMetricStream|4xx->4xx|$.__type
Issue-Key: monitoring|PutMetricStream|4xx->4xx|$headers.x-amzn-query-error
Issue-Related: 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 2fb01b606c76263b33da6d5fd5b2de87415c71e7

# CloudWatch query definition and metric stream refusals use wrong message

> _Note: this issue was identified against the code base at commit `2fb01b606c76263b33da6d5fd5b2de87415c71e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMetricDataQueryDefinitions

## Description
Input validation on the monitoring (CloudWatch) query-definition and metric-stream operations either does not run at all or refuses with a message and error type that are not AWS's. 5 causes, all in the input-validation/error-serialization layer of these operations. The existing open issue 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md covers the same CLASS for GetMetricStream/DescribeAlarmsForMetric but does not carry these replay keys, and the replay marked none of these clusters as owned.

Cause 1 of 5 — ListMetricDataQueryDefinitions accepts a malformed NextToken.
AWS: Smithy ListMetricDataQueryDefinitions.NextToken targets MetricDataQueryDefinitionNextToken, @length 1-256, @pattern ^[A-Za-z0-9_-]+$. A token that does not satisfy it is refused with HTTP 400, $.__type 'com.amazon.coral.validate#ValidationException', header x-amzn-query-error 'ValidationError;Sender' and $.message 'nextToken is not a valid pagination token.' (entirely fixed text — no request value is interpolated).
Emulator: HTTP 200 with a normal listing body and no __type, no message and no x-amzn-query-error header.
Why: a client that corrupts or truncates a pagination token silently gets page one again instead of an error, so paging loops can never detect a bad token and may repeat results forever.
Fix: ListMetricDataQueryDefinitions' input validation — enforce the NextToken pattern/length before serving the page.
Traces: cloudwatch-list-query-definitions-next-token-pattern#task#7.

Cause 2 of 5 — PutMetricDataQueryDefinition's over-long Path message is reworded.
AWS: refuses a Path whose UTF-8 encoding exceeds the limit with $.message 'path exceeds max encoded size of 1015 UTF-8 bytes.' — fixed text, with the byte limit (1015) the only numeric part. (Smithy DefinitionPath is @length 1-1024 with @pattern ^[\p{L}\p{M}\p{N}\p{P}\p{S}\p{Zs}]+$; the 1015-byte encoded ceiling is recorded behavior only.)
Emulator: same 400 but $.message 'Path can be at most 1015 bytes when encoded as UTF-8.'
Why: clients and tests that match on AWS's message text do not recognise the refusal.
Fix: PutMetricDataQueryDefinition's Path validation message.
Traces: cloudwatch-metric-data-query-definition-input-bounds#task#2.

Cause 3 of 5 — GetMetricDataQueryDefinition's Id-pattern message is a generic coral template.
AWS: an Id that violates the pattern is refused with $.message 'Id must match ^[a-zA-Z0-9-]{1,64}$' — fixed text naming the member and the modeled pattern, with no echo of the offending value.
Emulator: $.message "1 validation error detected: Value '<id>' at 'id' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-]{1,64}".
Why: the refusal is recognisable to neither a string match nor a parser expecting AWS's short form; it also leaks the request value where AWS does not.
Fix: GetMetricDataQueryDefinition's Id validation message (Smithy DefinitionId @length 1-64, @pattern ^[a-zA-Z0-9-]{1,64}$).
Traces: cloudwatch-metric-data-query-definition-input-bounds#task#6.

Cause 4 of 5 — DeleteMetricDataQueryDefinition reports the same Id violation differently again.
AWS: $.message 'Id must match ^[a-zA-Z0-9-]{1,64}$' — one message for the member, regardless of how many constraints the value breaks.
Emulator: $.message "2 validation errors detected: Value '<id>' at 'id' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-]{1,64}; Value '<id>' at 'id' failed to satisfy constraint: Member must have length less than or equal to 64" — it enumerates both the pattern and the length violation.
Why: same as cause 3, and the duplicated per-constraint enumeration is not a shape AWS ever emits for this member.
Fix: DeleteMetricDataQueryDefinition's Id validation message (collapse to the single modeled message).
Traces: query-definition-delete-id-64-characters-accepted-65-refused#task#2.

Cause 5 of 5 — PutMetricStream classifies an empty nested MetricName as a missing parameter.
AWS: an empty string in StatisticsConfigurations[].IncludeMetrics[].MetricName breaks a @length minimum, so it is a ValidationException: HTTP 400, $.__type 'com.amazon.coral.validate#ValidationException', header x-amzn-query-error 'ValidationError;Sender', $.message "1 validation error detected: Value '' at 'statisticsConfigurations.1.member.includeMetrics.1.member.metricName' failed to satisfy constraint: Member must have length greater than or equal to 1" — fixed text with the lowerCamel member path and index taken from the request.
Emulator: HTTP 400 but $.__type 'com.amazon.coral.service#MissingRequiredParameterException', header x-amzn-query-error 'MissingParameter;Sender', $.message 'The parameter StatisticsConfigurations.member.1.IncludeMetrics.member.1.MetricName is required.'
Why: present-but-empty is reported as absent, so a client distinguishing MissingRequiredParameterException from ValidationException takes the wrong branch, and the error code on the wire is wrong.
Fix: PutMetricStream's input validation — a present empty string must hit the length constraint, not the required-member check, and the message must use the lowerCamel member path.
Traces: metric-stream-statistics-metric-name-255-accepted-256-refused#task#11.

## Evidence
Cause 1: expected status 400 with $.__type 'com.amazon.coral.validate#ValidationException', $.message 'nextToken is not a valid pagination token.', x-amzn-query-error 'ValidationError;Sender'; actual status 200 with all three absent (cloudwatch-list-query-definitions-next-token-pattern#task#7).
Cause 2: expected $.message 'path exceeds max encoded size of 1015 UTF-8 bytes.'; actual 'Path can be at most 1015 bytes when encoded as UTF-8.' (cloudwatch-metric-data-query-definition-input-bounds#task#2, cluster of 3 steps).
Cause 3: expected $.message 'Id must match ^[a-zA-Z0-9-]{1,64}$'; actual "1 validation error detected: Value 'not_a_valid.id' at 'id' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-]{1,64}" (input-bounds#task#6).
Cause 4: expected $.message 'Id must match ^[a-zA-Z0-9-]{1,64}$'; actual a two-error enumeration naming both the pattern and the <=64 length constraint (query-definition-delete-id-64-characters-accepted-65-refused#task#2, cluster of 2 steps).
Cause 5: expected __type 'com.amazon.coral.validate#ValidationException' / x-amzn-query-error 'ValidationError;Sender' / the "1 validation error detected: Value '' at 'statisticsConfigurations.1.member.includeMetrics.1.member.metricName' ..." message; actual 'com.amazon.coral.service#MissingRequiredParameterException' / 'MissingParameter;Sender' / 'The parameter StatisticsConfigurations.member.1.IncludeMetrics.member.1.MetricName is required.' (metric-stream-statistics-metric-name-255-accepted-256-refused#task#11).
Smithy references: ListMetricDataQueryDefinitions.NextToken -> MetricDataQueryDefinitionNextToken @length 1-256 @pattern ^[A-Za-z0-9_-]+$; DefinitionPath @length 1-1024; DefinitionId @length 1-64 @pattern ^[a-zA-Z0-9-]{1,64}$; PutMetricStream errors include InvalidParameterValueException and MissingRequiredParameterException (awsQueryError MissingParameter).

## Steps to Reproduce
1. Replay cloudwatch-list-query-definitions-next-token-pattern step task#7: call ListMetricDataQueryDefinitions with a NextToken that violates ^[A-Za-z0-9_-]+$ — the emulator answers 200 instead of 400 ValidationException 'nextToken is not a valid pagination token.'.
2. Replay cloudwatch-metric-data-query-definition-input-bounds step task#2: PutMetricDataQueryDefinition with a Path longer than 1015 UTF-8 bytes and compare $.message.
3. Same fixture step task#6: GetMetricDataQueryDefinition with Id 'not_a_valid.id' and compare $.message.
4. Replay query-definition-delete-id-64-characters-accepted-65-refused step task#2: DeleteMetricDataQueryDefinition with a 65-character Id and compare $.message.
5. Replay metric-stream-statistics-metric-name-255-accepted-256-refused step task#11: PutMetricStream with StatisticsConfigurations[0].IncludeMetrics[0].MetricName = '' and compare $.__type, $.message and the x-amzn-query-error header.
