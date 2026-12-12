Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-ddbstrip-traj-partiql-bulk-update-mistakes
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-ddbstrip-traj-partiql-bulk-update-mistakes dynamodb-export-filter-expression-value-map-key-length dynamodb-export-filter-value-map-key-length-bound dynamodb-export-table-to-point-in-time-token-and-bucket-pattern-edges dynamodb-unsigned-and-interior-tab-header-requests-to-a-table
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|ExecuteStatement|4xx->2xx|$.__type
Issue-Key: dynamodb|ExecuteStatement|4xx->2xx|$.message
Issue-Key: dynamodb|ExecuteStatement|4xx->2xx|status
Issue-Key: dynamodb|ExportTableToPointInTime|4xx->4xx|$.message
Issue-Key: dynamodb|DescribeTimeToLive|2xx->4xx|$.TimeToLiveDescription
Issue-Key: dynamodb|DescribeTimeToLive|2xx->4xx|status
Issue-Related: 20261209T164212Z-dynamodb-request-validation-wrong-refusal-precedence-wrong-error.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: ce834a7fcd2eeda67128f6c0d65dbb68384ede91

# dynamodb: 4 net-new causes — a malformed PartiQL statement is accepted, export refusal wording and precedence diverge, and DescribeTimeToLive refuses a valid request

> _Note: this issue was identified against the code base at commit `ce834a7fcd2eeda67128f6c0d65dbb68384ede91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Four net-new DynamoDB wire divergences, all of the same shape: the emulator's refusal decision for a request is wrong — it refuses nothing where AWS refuses, refuses with AWS's message minus a fixed clause, picks the wrong refusal when two could apply, or refuses a request AWS serves. There are FOUR separate causes in this issue and all four must be closed.

Cause 1 of 4 — ExecuteStatement accepts a PartiQL statement that is not well formed (fixture dynamodb-ddbstrip-traj-partiql-bulk-update-mistakes, step task#6).
AWS: ExecuteStatement.Statement is a required PartiQLStatement with @length min 1 max 8192 (Smithy: ExecuteStatement input, shape PartiQLStatement); the modeled client errors do not include a syntax error shape, so a statement that does not parse is refused with the service-common ValidationException. Recorded behavior: HTTP 400, __type com.amazon.coral.validate#ValidationException, message "Statement wasn't well formed, can't be processed: Unexpected token after expression". The fixed text of that message is "Statement wasn't well formed, can't be processed: " followed by the parser's reason clause — here "Unexpected token after expression", i.e. the statement parsed to a complete expression and then more tokens followed. No part of this message is a per-run value.
Emulator: answers HTTP 200 with a success body — no __type and no message at all. The statement is executed (or silently treated as a no-op) instead of being refused.
Why: a client that mistypes a PartiQL DML statement gets a 2xx and believes its write happened. There is no error to catch, so bad statements pass CI against the emulator and only fail against AWS; worse, a partially-interpreted statement can mutate items the client never intended.
Fix: the ExecuteStatement handler's PartiQL parse/validate stage — the parser must reject trailing tokens after a complete expression and the handler must map any parse failure to ValidationException with the message template above, rather than falling through to execution. Note the already-open issue 20261113T061255Z-dynamodb-the-partiql-parser-s-refusal-detail-for.md covers a DIFFERENT symptom (a refusal that fires but carries the detail "Expected data manipulation" instead of "Unexpected token after expression"); it does not cover this step, where no refusal fires at all and the status is 200.
Traces: dynamodb-ddbstrip-traj-partiql-bulk-update-mistakes#task#6.

Cause 2 of 4 — ExportTableToPointInTime's oversize-attribute-name refusal drops AWS's "Invalid Request: " prefix (fixture dynamodb-export-filter-expression-value-map-key-length, step task#3).
AWS: FilterSpecification.ExpressionAttributeValues / ExpressionAttributeNames are the expression substitution maps (Smithy: shape FilterSpecification, members ExpressionAttributeNames -> ExpressionAttributeNameMap, ExpressionAttributeValues -> ExpressionAttributeValueMap); the model states no key-length bound, so this is the recorded refusal. Recorded behavior: HTTP 400 with message "Invalid Request: Attribute name is too large, must be less than 65536 bytes". Every word of that message is fixed text, including the leading "Invalid Request: " clause and the 65536-byte limit; nothing in it comes from the request.
Emulator: answers HTTP 400 with the same error class but message "Attribute name is too large, must be less than 65536 bytes" — AWS's "Invalid Request: " prefix is missing.
Why: the message is part of the contract. A client or test that matches on AWS's wording (an exact match, or a prefix/regex anchored on "Invalid Request:") does not recognize the emulator's refusal and reports an unexpected error instead of the modeled one.
Fix: the ExportTableToPointInTime validation path's message construction for the export filter-specification attribute-name check — emit the full AWS template including the "Invalid Request: " prefix. Related but not covering: 20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped.md is the same family of dropped message clauses but owns Scan/Query steps, not this export step.
Traces: dynamodb-export-filter-expression-value-map-key-length#task#3 (also dynamodb-export-filter-value-map-key-length-bound#task#5, dynamodb-export-table-to-point-in-time-token-and-bucket-pattern-edges#task#1 and #task#2).

Cause 3 of 4 — ExportTableToPointInTime validates the filter specification before the source table's existence, so the wrong error class is returned (fixture dynamodb-export-filter-expression-value-map-key-length, step task#5).
AWS: ExportTableToPointInTime.TableArn is required and models TableNotFoundException (Smithy: ExportTableToPointInTime errors include TableNotFoundException, client, HTTP 400; its doc: "A source table with the name TableName does not currently exist within the subscriber's account or the subscriber is operating in the wrong Amazon Web Services Region."). AWS resolves the source table FIRST: for an export request naming a table ARN that does not exist, the recorded response is HTTP 400, __type com.amazonaws.dynamodb.v20120810#TableNotFoundException, message "Table not found: <tableArn>". In that message "Table not found: " is the fixed text and <tableArn> is the TableArn value echoed from the request (in the recording an arn:aws:dynamodb:<region>:<account>:table/<name>, which is a per-run value and not part of the template).
Emulator: answers HTTP 400 with __type com.amazon.coral.validate#ValidationException and message "Empty attribute name" — it runs the FilterSpecification expression-map content check first and never reaches the table lookup, so the nonexistent source table is never reported.
Why: the client gets the wrong error class for the wrong problem. Code that branches on TableNotFoundException (create the table, pick another region, fail the job) never takes that branch, and the operator is told the filter expression is malformed when the real fault is a missing table.
Fix: the ExportTableToPointInTime handler's refusal ordering — resolve and existence-check TableArn against state before validating FilterSpecification, and raise TableNotFoundException with the "Table not found: <TableArn>" template.
Traces: dynamodb-export-filter-expression-value-map-key-length#task#5 (also dynamodb-export-filter-value-map-key-length-bound#task#6).

Cause 4 of 4 — DescribeTimeToLive refuses a request AWS serves when a request header value contains an interior tab (fixture dynamodb-unsigned-and-interior-tab-header-requests-to-a-table, step task#8).
AWS: DescribeTimeToLive takes a required TableName and returns TimeToLiveDescription; its only client errors are ResourceNotFoundException and InvalidEndpointException (Smithy: DescribeTimeToLive, output member TimeToLiveDescription -> shape TimeToLiveDescription with members TimeToLiveStatus and AttributeName). For an existing table on which TTL was never enabled, the recorded response is HTTP 200 with body {"TimeToLiveDescription": {"TimeToLiveStatus": "DISABLED"}} — AttributeName is absent while TTL is DISABLED. The recording shows AWS still serves this request when a header value in it carries an interior tab character. Hypothesis: SigV4 header canonicalization trims and collapses whitespace inside header values, so an interior tab does not make the request unacceptable.
Emulator: answers HTTP 400 and emits no TimeToLiveDescription at all, so a table whose TTL is simply disabled is indistinguishable from a request error.
Why: a well-formed DescribeTimeToLive is rejected. Any client whose HTTP stack emits a header value containing a tab (or any whitespace AWS canonicalizes away) cannot read TTL state, and because the refusal is a 4xx the client treats it as its own bug rather than retrying.
Fix: the request header parsing/canonicalization in front of the DynamoDB handlers must accept and canonicalize interior whitespace in header values instead of refusing the request, and DescribeTimeToLive must then answer 200 with TimeToLiveDescription.TimeToLiveStatus DISABLED for a table whose TTL was never enabled.
Traces: dynamodb-unsigned-and-interior-tab-header-requests-to-a-table#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (891 fixtures, 9143 steps, 8986 passed, score 98.3%) reported these four clusters with no owning issue and no blocking stub:

Cause 1 — ExecuteStatement, dynamodb-ddbstrip-traj-partiql-bulk-update-mistakes#task#6, verdict mismatch, divergence_key service=dynamodb|ExecuteStatement|status=400->200|keys=$.__type,$.message,status:
  expected status 400, actual 200
  $.__type: expected 'com.amazon.coral.validate#ValidationException', got None
  $.message: expected "Statement wasn't well formed, can't be processed: Unexpected token after expression", got None
  affected_count 1.

Cause 2 — ExportTableToPointInTime, dynamodb-export-filter-expression-value-map-key-length#task#3, verdict mismatch, divergence_key service=dynamodb|ExportTableToPointInTime|status=400->400|keys=$.message:
  $.message: expected 'Invalid Request: Attribute name is too large, must be less than 65536 bytes', got 'Attribute name is too large, must be less than 65536 bytes'
  affected_count 4: dynamodb-export-filter-expression-value-map-key-length#task#3, dynamodb-export-filter-value-map-key-length-bound#task#5, dynamodb-export-table-to-point-in-time-token-and-bucket-pattern-edges#task#1, dynamodb-export-table-to-point-in-time-token-and-bucket-pattern-edges#task#2.

Cause 3 — ExportTableToPointInTime, dynamodb-export-filter-expression-value-map-key-length#task#5, verdict mismatch, divergence_key service=dynamodb|ExportTableToPointInTime|status=400->400|keys=$.__type,$.message:
  $.__type: expected 'com.amazonaws.dynamodb.v20120810#TableNotFoundException', got 'com.amazon.coral.validate#ValidationException'
  $.message: expected 'Table not found: <the TableArn sent in the request>', got 'Empty attribute name'
  affected_count 2: dynamodb-export-filter-expression-value-map-key-length#task#5, dynamodb-export-filter-value-map-key-length-bound#task#6.

Cause 4 — DescribeTimeToLive, dynamodb-unsigned-and-interior-tab-header-requests-to-a-table#task#8, verdict mismatch, divergence_key service=dynamodb|DescribeTimeToLive|status=200->400|keys=$.TimeToLiveDescription,status:
  expected status 200, actual 400
  $.TimeToLiveDescription: expected {'TimeToLiveStatus': 'DISABLED'}, got None
  affected_count 1.

Model evidence used (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): ExecuteStatement.Statement required, PartiQLStatement @length 1..8192, no syntax-error shape among its errors; ExportTableToPointInTime errors include TableNotFoundException (client, 400); FilterSpecification members ExpressionAttributeNames/ExpressionAttributeValues carry no key-length constraint; DescribeTimeToLive output member TimeToLiveDescription {TimeToLiveStatus, AttributeName}, client errors only ResourceNotFoundException and InvalidEndpointException.

## Steps to Reproduce
Replay the bound wire corpus against the emulator built from this checkout (replay_wire_corpus) and inspect these steps:

Cause 1: fixture dynamodb-ddbstrip-traj-partiql-bulk-update-mistakes, step task#6 — ExecuteStatement with a PartiQL statement that has extra tokens after a complete expression. Expect HTTP 400 ValidationException "Statement wasn't well formed, can't be processed: Unexpected token after expression"; the emulator answers 200.

Cause 2: fixture dynamodb-export-filter-expression-value-map-key-length, step task#3 — ExportTableToPointInTime whose FilterSpecification expression-attribute map carries a key of 65536 bytes or more. Expect the message to begin with "Invalid Request: "; the emulator omits that prefix. Same divergence at dynamodb-export-filter-value-map-key-length-bound#task#5 and dynamodb-export-table-to-point-in-time-token-and-bucket-pattern-edges#task#1 / #task#2.

Cause 3: fixture dynamodb-export-filter-expression-value-map-key-length, step task#5 — ExportTableToPointInTime naming a TableArn for a table that does not exist AND carrying a filter specification with an empty attribute name. Expect TableNotFoundException "Table not found: <TableArn>"; the emulator answers ValidationException "Empty attribute name". Same divergence at dynamodb-export-filter-value-map-key-length-bound#task#6.

Cause 4: fixture dynamodb-unsigned-and-interior-tab-header-requests-to-a-table, step task#8 — DescribeTimeToLive on an existing table whose TTL was never enabled, sent with a request header value containing an interior tab. Expect HTTP 200 with {"TimeToLiveDescription":{"TimeToLiveStatus":"DISABLED"}}; the emulator answers 400 with no TimeToLiveDescription.
