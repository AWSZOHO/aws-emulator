Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.associate-kms-key-overlong-resource-identifier-rejected logs.create-delivery-field-delimiter-past-5-characters-rejected logs.delivery-of-application-logs-to-an-xray-destination-rejected logs.create-lookup-table-with-both-body-and-query-id-rejected logs.insights-stddev-second-argument-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.associate-kms-key-overlong-resource-identifier-rejected|run#9|AssertionError|assert got == expected, f"a {length}-character resourceIdentifier was refused with {got!r}"
Issue-Key: logs.create-delivery-field-delimiter-past-5-characters-rejected|run#20|AssertionError|assert at_bound == ("ValidationException", _NOT_OFFERED), (
Issue-Key: logs.delivery-of-application-logs-to-an-xray-destination-rejected|run#22|AssertionError|assert got == ("ValidationException",
Issue-Key: logs.create-lookup-table-with-both-body-and-query-id-rejected|run#14|AssertionError|assert both == ("InvalidParameterException", _ONE_SOURCE), f"CSV plus a query id was answered {both!r}"
Issue-Key: logs.insights-stddev-second-argument-rejected|run#29|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: ab832ac635e0fcd55220343420bef2c2759994be

# logs: 5 net-new causes — four refusal messages are emulator-authored paraphrases of AWS's wording (AssociateKmsKey, CreateDelivery x2, CreateLookupTable) and the Insights "Too Many Arguments" span ends at the function call instead of the whole stats expression

> _Note: this issue was identified against the code base at commit `ab832ac635e0fcd55220343420bef2c2759994be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateKmsKey, CreateDelivery, CreateLookupTable, StartQuery

## Description
Five net-new root causes in CloudWatch Logs refusals. Cause count: 5 — all five must be closed. Each refuses the right call with the right error code and status; what diverges is the message AWS words for that error class.

Cause 1 of 5: AssociateKmsKey's unparsable-resourceIdentifier refusal uses a generic sentence instead of AWS's, which echoes the rejected value.
Failing check: logs.associate-kms-key-overlong-resource-identifier-rejected.
AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328): AssociateKmsKey input resourceIdentifier @length(1,2048) @pattern ^[\w+=/:,.@\-\*]*$. recorded behavior only for the refusal: a log-group ARN padded with trailing characters is refused HTTP 400 with error code ValidationException and the message "Failed to parse <resourceIdentifier> to ARN" — fixed text "Failed to parse " + the rejected resourceIdentifier verbatim from the request + " to ARN". The recording shows this for BOTH a 2048-character value (at the modelled bound) and a 2049-character one (past it): the padded value is judged unparsable, not over-length, so no "1 validation error detected: ..." message appears. The refusal is effect-free — DescribeLogGroups still shows no kmsKeyId — and the group's own un-padded ARN then associates the key.
Emulator: answers the 2048-character value correctly (that leg passes), but for the 2049-character value answers ValidationException "Could not parse value as a valid ARN." — an emulator-authored sentence that neither matches AWS's wording nor echoes the rejected value.
Why: a client that matches on the message to extract which identifier was rejected (the message is the only place the value appears, since AWS does not add a field name here) gets nothing, and message-equality assertions in deployment tooling treat the refusal as an unknown failure class. The inconsistency between the 2048 and 2049 paths also means the handler has two different rejection branches where AWS has one.
Fix: the resourceIdentifier parsing/validation in the AssociateKmsKey handler of the CloudWatch Logs crate — raise one ValidationException with "Failed to parse <value> to ARN" for any unparsable resourceIdentifier regardless of length, instead of falling into a separate over-length branch.

Cause 2 of 5: CreateDelivery's refusal of a 5-character fieldDelimiter paraphrases AWS's message.
Failing check: logs.create-delivery-field-delimiter-past-5-characters-rejected.
AWS: Smithy: CreateDelivery input fieldDelimiter @length(0,5); errors include ValidationException (client, HTTP 400). A 6-character delimiter is refused ValidationException "1 validation error detected: Value at 'fieldDelimiter' failed to satisfy constraint: Member must have length less than or equal to 5" — the emulator already matches this exactly. A delimiter that is within the length bound but not one the destination type offers (here 5 semicolons to an S3 destination with outputFormat plain) is refused ValidationException "Provided field delimiter is invalid for delivery destination's type" — entirely fixed text, with no value from the request interpolated. recorded behavior only.
Emulator: ValidationException "Provided field delimiter is not offered".
Why: the two sentences describe different diagnoses — AWS tells the caller the delimiter is wrong FOR THIS DESTINATION TYPE (change the destination or the delimiter), the emulator's says the delimiter is not offered at all. Tooling keyed on AWS's message does not recognise the refusal, and an operator is not told the destination type is what makes it invalid.
Fix: the fieldDelimiter validation in the CreateDelivery handler of the CloudWatch Logs crate.

Cause 3 of 5: CreateDelivery's refusal of an unsupported source/destination-type pairing uses the delimiter-style "is not offered" wording instead of AWS's sentence.
Failing check: logs.delivery-of-application-logs-to-an-xray-destination-rejected.
AWS: Smithy: CreateDelivery takes deliverySourceName and deliveryDestinationArn, both @required, and declares ValidationException. Pairing an APPLICATION_LOGS delivery source with a delivery destination whose deliveryDestinationType is XRAY is refused HTTP 400 ValidationException "Invalid destination type provided for this resource and log type." — all fixed text, with neither the log type nor the destination type interpolated. The refusal is effect-free (no delivery is listed for the source), and the same source paired with a CWL destination then creates a delivery. recorded behavior only.
Emulator: ValidationException "Delivery of APPLICATION_LOGS to a XRAY delivery destination is not offered" — an emulator-composed sentence that interpolates the log type and destination type where AWS interpolates nothing.
Why: clients match this message to distinguish an unsupported pairing from a missing resource or a quota refusal; an unrecognised sentence is surfaced as an unclassified error. (It also publishes a grammatically different diagnosis — "not offered" vs "invalid for this resource and log type".)
Fix: the source/destination compatibility check in the CreateDelivery handler of the CloudWatch Logs crate.

Cause 4 of 5: CreateLookupTable's mutually-exclusive-source refusal is reworded.
Failing check: logs.create-lookup-table-with-both-body-and-query-id-rejected.
AWS: Smithy: CreateLookupTable input tableBody @length(1,10485760) and queryId @length(1,256), neither required individually; errors include InvalidParameterException (client, HTTP 400). Supplying both is refused HTTP 400 InvalidParameterException "Exactly one of tableBody or queryId must be provided, but not both" — all fixed text (the member names are part of the fixed sentence, not values from the request). recorded behavior only.
Emulator: InvalidParameterException "You must specify either tableBody or queryId, but not both." — same error code and status, different sentence (and a trailing period AWS does not emit).
Why: a caller that asserts on the message to confirm it hit the mutual-exclusion rule rather than some other parameter problem does not match it; the wording is the only thing distinguishing this refusal from the other InvalidParameterException cases of the same operation.
Fix: the tableBody/queryId mutual-exclusion validation in the CreateLookupTable handler of the CloudWatch Logs crate.

Cause 5 of 5: the Insights "Too Many Arguments" character span ends at the closing parenthesis of the function call instead of at the end of the whole stats expression.
Failing check: logs.insights-stddev-second-argument-rejected.
AWS: StartQuery refuses `stats stddev(bytes, 2) as spread` with MalformedQueryException and the message "Too Many Arguments ([<start>,<end>]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <id>; Proxy: null)". <start> and <end> are 0-based character offsets into the query the service evaluates — the user's query prefixed by the SOURCE clause the service prepends — where <start> is the offset of the offending function name and <end> is the offset of the LAST character of the whole stats expression, i.e. including its `as <alias>` part. In the recorded run that span is [91,116]. Only the Request ID is a per-run value (the check reuses the one the emulator returned). recorded behavior only.
Emulator: reports [91,106] — the same start, but an end at the function call's closing ')' rather than the end of the aliased expression, so the span is 10 characters short (the length of " as spread").
Why: editors and query consoles highlight the offending text using this span; a span that stops at the parenthesis underlines the wrong extent and misleads the author about what the parser rejected. The one accepted query is still listed and the refused one is not, so only the span is wrong.
Fix: the span computation in the Insights query parser's argument-arity error path (CloudWatch Logs crate) — take the end offset from the end of the full stats expression including its alias clause, not from the function-call node.

Related but NOT covering these causes: the fixed issue 20261127T155721Z-logs-10-net-new-causes-where-a-documented.md made CreateDelivery, CreateLookupTable and AssociateKmsKey ENFORCE their documented constraints — all five refusals above now happen with the right error code and status, which is why these are message/offset divergences and not missing validation. The fixed issue 20261108T145640Z-logs-9-net-new-causes-cloudwatch-logs-insights.md covers other Insights branches but not the argument-arity span.

Traces: the five behavioral checks named above, one per cause.

## Evidence
Cause 1 — logs.associate-kms-key-overlong-resource-identifier-rejected (mismatch):
  AssertionError: a 2049-character resourceIdentifier was refused with ('ValidationException', 'Could not parse value as a valid ARN.')
  Expected (AWS): ('ValidationException', 'Failed to parse <the 2049-character padded log-group ARN> to ARN'). The 2048-character leg already matched.

Cause 2 — logs.create-delivery-field-delimiter-past-5-characters-rejected (mismatch):
  AssertionError: a 5-character delimiter was answered ('ValidationException', 'Provided field delimiter is not offered')
  Expected (AWS): ('ValidationException', "Provided field delimiter is invalid for delivery destination's type"). The 6-character leg already matched AWS's "1 validation error detected: Value at 'fieldDelimiter' failed to satisfy constraint: Member must have length less than or equal to 5".

Cause 3 — logs.delivery-of-application-logs-to-an-xray-destination-rejected (mismatch):
  AssertionError: APPLICATION_LOGS to an X-Ray destination answered ('ValidationException', 'Delivery of APPLICATION_LOGS to a XRAY delivery destination is not offered')
  Expected (AWS): ('ValidationException', 'Invalid destination type provided for this resource and log type.')

Cause 4 — logs.create-lookup-table-with-both-body-and-query-id-rejected (mismatch):
  AssertionError: CSV plus a query id was answered ('InvalidParameterException', 'You must specify either tableBody or queryId, but not both.')
  Expected (AWS): ('InvalidParameterException', 'Exactly one of tableBody or queryId must be provided, but not both')

Cause 5 — logs.insights-stddev-second-argument-rejected (mismatch):
  AssertionError: stddev with two arguments answered 'MalformedQueryException' 'Too Many Arguments ([91,106]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: cd48c816-...; Proxy: null)', expected 'Too Many Arguments ([91,116]) (...same suffix...)'
  The start offset 91 and the whole message suffix already match; the end offset is 106 (the ')' of stddev(bytes, 2)) where AWS reports 116 (the last character of 'stats stddev(bytes, 2) as spread'). The Request ID is reused from the emulator's own response and is not part of the requirement. The single-argument query stddev(bytes) is accepted and its value is correct.

In every case the HTTP status and error code already match AWS; the generated log-group, delivery-source, destination and lookup-table names and the request ids are per-run values.

## Steps to Reproduce
Cause 1:
1. CreateLogGroup(<group>); read its logGroupArn from DescribeLogGroups.
2. KMS CreateKey with a policy allowing logs.<region>.amazonaws.com the encrypt/decrypt actions.
3. AssociateKmsKey(kmsKeyId=<key ARN>, resourceIdentifier=<logGroupArn padded with 'x' to 2049 characters>).
   Expect: 400 ValidationException "Failed to parse <padded value> to ARN".
   Observed: 400 ValidationException "Could not parse value as a valid ARN."
4. DescribeLogGroups — the group must still carry no kmsKeyId; then AssociateKmsKey with the un-padded ARN must succeed.

Cause 2:
1. PutDeliverySource(name=<src>, resourceArn=<an EventBridge bus ARN>, logType=INFO_LOGS).
2. PutDeliveryDestination(name=<dst>, outputFormat=plain, deliveryDestinationConfiguration={destinationResourceArn: arn:aws:s3:::<bucket>}).
3. CreateDelivery(deliverySourceName=<src>, deliveryDestinationArn=<dst arn>, fieldDelimiter=';;;;;') (5 characters).
   Expect: 400 ValidationException "Provided field delimiter is invalid for delivery destination's type".
   Observed: 400 ValidationException "Provided field delimiter is not offered".

Cause 3:
1. PutDeliverySource(name=<src>, resourceArn=<a bedrock-agentcore runtime ARN>, logType=APPLICATION_LOGS).
2. PutDeliveryDestination(name=<xray>, deliveryDestinationType=XRAY).
3. CreateDelivery(deliverySourceName=<src>, deliveryDestinationArn=<xray arn>).
   Expect: 400 ValidationException "Invalid destination type provided for this resource and log type."
   Observed: 400 ValidationException "Delivery of APPLICATION_LOGS to a XRAY delivery destination is not offered".

Cause 4:
1. StartQuery/GetQueryResults to obtain a completed queryId (or any valid query id).
2. CreateLookupTable(lookupTableName=<name>, tableBody=<CSV bytes>, queryId=<that id>).
   Expect: 400 InvalidParameterException "Exactly one of tableBody or queryId must be provided, but not both".
   Observed: 400 InvalidParameterException "You must specify either tableBody or queryId, but not both."

Cause 5:
1. CreateLogGroup + CreateLogStream; PutLogEvents with a few JSON events carrying a numeric 'bytes' field.
2. StartQuery(logGroupNames=[<group>], startTime=<t_from>, endTime=<t_to>, queryString='stats stddev(bytes, 2) as spread').
   Expect: 400 MalformedQueryException 'Too Many Arguments ([<offset of "stddev">,<offset of the last character of the whole stats expression, i.e. of "spread">]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <id>; Proxy: null)'.
   Observed: the end offset is that of the ')' closing stddev(bytes, 2), 10 characters short of the expression end.
3. 'stats stddev(bytes) as spread' must still be accepted and return the population standard deviation.

Replay: the five behavioral checks named in trace_ids.
