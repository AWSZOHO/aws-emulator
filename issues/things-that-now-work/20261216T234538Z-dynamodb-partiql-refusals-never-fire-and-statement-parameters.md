Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-partiql-empty-string-key-values-in-every-statement
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-partiql-empty-string-key-values-in-every-statement dynamodb-partiql-insert-values-keyword-refusals dynamodb-partiql-negative-zero-number-literals dynamodb-partiql-parameter-and-literal-data-types-and-number-limits dynamodb-partiql-parameters-and-literals-of-every-type dynamodb-partiql-statement-validation-messages dynamodb-partiql-insert-bag-refusals dynamodb-partiql-null-key-value-refusals dynamodb-partiql-update-with-an-empty-set-clause dynamodb-partiql-batch-statement-per-entry-errors dynamodb-partiql-more-parameters-than-placeholders dynamodb-partiql-transaction-member-refusals-and-cancellations
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|ExecuteStatement|4xx->2xx|$.__type
Issue-Key: dynamodb|ExecuteStatement|4xx->2xx|$.message
Issue-Key: dynamodb|ExecuteStatement|4xx->2xx|status
Issue-Key: dynamodb|BatchExecuteStatement|2xx->2xx|$.Responses[*].Error.Message
Issue-Key: dynamodb|BatchExecuteStatement|4xx->2xx|$.__type
Issue-Key: dynamodb|BatchExecuteStatement|4xx->2xx|$.message
Issue-Key: dynamodb|BatchExecuteStatement|4xx->2xx|status
Issue-Key: dynamodb|BatchExecuteStatement|2xx->2xx|$.Responses[*].Error
Issue-Key: dynamodb|GetItem|2xx->2xx|$
Issue-Key: dynamodb|ExecuteStatement|2xx->4xx|$.Items
Issue-Key: dynamodb|ExecuteStatement|2xx->4xx|status
Issue-Key: dynamodb|BatchExecuteStatement|2xx->2xx|$.Responses[*].TableName
Issue-Key: dynamodb|ExecuteTransaction|2xx->4xx|$.Responses
Issue-Key: dynamodb|ExecuteTransaction|2xx->4xx|status
Issue-Key: dynamodb|GetItem|2xx->2xx|$.Item.v.N
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.Items[*].n.N
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dynamodb: PartiQL refusals never fire and statement parameters bind to the wrong values (10 causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Ten net-new wire causes in the PartiQL surface. Two families, both rooted in the statement executor: refusals AWS makes are not made (so invalid items are written and then read back), and refusals AWS does NOT make are invented (extra parameters), while numeric parameters lose their value on the way into the item. There are 10 causes to close.

Cause 1 of 10: an empty-string key value is accepted by ExecuteStatement.
  AWS: 400 ValidationException ($.__type 'com.amazon.coral.validate#ValidationException') with message 'One or more key attribute values are not valid: The AttributeValue for a key attribute cannot contain an empty string value.' - the whole string is fixed text for this error class; nothing in it varies with the request.
  Emulator: 200 with no __type and no message - the statement is executed and the item written.
  Why: a client can create items whose key attribute is the empty string, which AWS makes unreachable; every later key-based read of that table diverges.
  Fix: key-value validation in the ExecuteStatement handler, applied to every statement kind (SELECT/INSERT/UPDATE/DELETE).
  Traces: dynamodb-partiql-empty-string-key-values-in-every-statement#task#6 (cluster of 12, also covering dynamodb-partiql-insert-values-keyword-refusals#task#3, dynamodb-partiql-negative-zero-number-literals#task#6..12, dynamodb-partiql-parameter-and-literal-data-types-and-number-limits#task#5, dynamodb-partiql-parameters-and-literals-of-every-type#task#14, dynamodb-partiql-statement-validation-messages#task#13).

Cause 2 of 10: BatchExecuteStatement words the same refusal differently.
  AWS: 200 with the per-entry error $.Responses[0].Error.Message = 'One or more key attribute values are not valid: The AttributeValue for a key attribute cannot contain an empty string value.' (all fixed text).
  Emulator: 'One or more parameter values are not valid. The AttributeValue for a key attribute cannot contain an empty string value. Key: pk' - a different fixed prefix ('One or more parameter values are not valid.' instead of 'One or more key attribute values are not valid:'), a full stop where AWS has none, and an extra ' Key: <attributeName>' suffix taken from the request that AWS does not emit.
  Why: a client matching on the documented message text does not recognise the error.
  Fix: the BatchExecuteStatement per-entry error message template.
  Traces: dynamodb-partiql-empty-string-key-values-in-every-statement#task#10 (cluster also covers dynamodb-partiql-insert-bag-refusals#task#7, dynamodb-partiql-null-key-value-refusals#task#9, dynamodb-partiql-update-with-an-empty-set-clause#task#7).

Cause 3 of 10: duplicate item keys in one BatchExecuteStatement are not refused.
  AWS: 400 ValidationException with message 'Provided list of item keys contains duplicates' (entirely fixed text).
  Emulator: 200 with no __type and no message - the batch runs.
  Why: AWS guarantees a batch never touches the same key twice; the emulator applies both statements, so the resulting item depends on ordering the client cannot control.
  Fix: duplicate-key detection across Statements in the BatchExecuteStatement handler's validation.
  Traces: dynamodb-partiql-batch-statement-per-entry-errors#task#11.

Cause 4 of 10: a malformed INSERT ... VALUES entry in a batch produces no per-entry Error.
  AWS: 200 with $.Responses[0].Error = {'Code': 'ValidationError', 'Message': "Statement wasn't well formed, can't be processed: Expected LEFT_PAREN for row value constructor"} - fixed text; only the parser's expectation token varies with the statement.
  Emulator: the Responses[0] entry carries no Error member at all, so the entry reads as successful.
  Why: a client iterating Responses for Error sees a clean batch and never learns the statement was rejected.
  Fix: the BatchExecuteStatement handler must surface the parser's refusal as the entry's BatchStatementError (modeled as BatchStatementResponse.Error : BatchStatementError).
  Traces: dynamodb-partiql-insert-values-keyword-refusals#task#8.

Cause 5 of 10: the unrefused INSERT is actually applied.
  AWS: recorded behavior only - the follow-up GetItem answers 200 with no Item, because the malformed INSERT of cause 4 wrote nothing.
  Emulator: 200 with Item {'pk': {'S': 'f'}} - the item exists.
  Why: the missing refusal is not cosmetic; it leaves state AWS would not have.
  Fix: once cause 4 refuses the statement, the write must not be applied - validate before mutating state in the batch handler.
  Traces: dynamodb-partiql-insert-values-keyword-refusals#task#9 (cluster also covers dynamodb-partiql-more-parameters-than-placeholders#task#6, #task#13 and dynamodb-partiql-parameter-and-literal-data-types-and-number-limits#task#6).

Cause 6 of 10: ExecuteStatement invents a refusal when Parameters outnumber the statement's placeholders.
  AWS: 200 with Items [] - surplus parameters are ignored. ExecuteStatement.Parameters is modeled only as PreparedStatementParameters @length(min 1); no arity constraint against the statement is modeled, and the recording shows the request succeeding.
  Emulator: 400, with no Items member at all.
  Why: a client that reuses one parameter array across statements is refused outright where AWS serves the query.
  Fix: remove the placeholder/parameter arity check from the ExecuteStatement handler's validation.
  Traces: dynamodb-partiql-more-parameters-than-placeholders#task#5 (cluster of 5, also covering task#7..#9 and dynamodb-partiql-parameters-and-literals-of-every-type#task#10).

Cause 7 of 10: BatchExecuteStatement omits TableName from a batch response entry.
  AWS: $.Responses[0].TableName names the table the entry's statement addressed; BatchStatementResponse.TableName is modeled (TableName, length 3..255, pattern ^[a-zA-Z0-9_.-]+$).
  Emulator: the member is absent.
  Why: a client correlating batch responses to tables (the only way to do so for a multi-table batch) has nothing to correlate on.
  Fix: the BatchExecuteStatement response serializer must populate TableName for every entry.
  Traces: dynamodb-partiql-more-parameters-than-placeholders#task#10.

Cause 8 of 10: ExecuteTransaction invents the same surplus-parameter refusal.
  AWS: 200 with Responses [].
  Emulator: 400 with no Responses member.
  Why: as cause 6, on the transactional path - a whole transaction is refused where AWS commits it.
  Fix: as cause 6, in the ExecuteTransaction handler.
  Traces: dynamodb-partiql-more-parameters-than-placeholders#task#11 (cluster also covers dynamodb-partiql-transaction-member-refusals-and-cancellations#task#11).

Cause 9 of 10: a numeric parameter is written as 0.
  AWS: recorded behavior only - the item written by the parameterised statement reads back with its submitted numeric value ($.Item.v.N '3').
  Emulator: the attribute is present but reads '0' - the N parameter's value is lost during binding and defaults to zero.
  Why: silent data corruption: every PartiQL write that passes a number as a parameter stores 0, and the client only finds out on read.
  Fix: parameter binding for AttributeValue N in the ExecuteStatement handler (value parsing, not the serializer - the attribute itself is present and typed).
  Traces: dynamodb-partiql-more-parameters-than-placeholders#task#12.

Cause 10 of 10: the same zeroing on a SELECT of a parameterised write of every literal type.
  AWS: recorded behavior only - $.Items[0].n.N is '150'.
  Emulator: '0'.
  Why: as cause 9, confirming the defect is in binding rather than in one statement form.
  Fix: as cause 9.
  Traces: dynamodb-partiql-parameters-and-literals-of-every-type#task#21.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (dynamodb-partiql-empty-string-key-values-in-every-statement#task#6, ExecuteStatement): status expected 400, got 200; $.__type missing (expected 'com.amazon.coral.validate#ValidationException'); $.message missing (expected 'One or more key attribute values are not valid: The AttributeValue for a key attribute cannot contain an empty string value.'). Cluster size 12.
Cause 2 (same fixture #task#10, BatchExecuteStatement, 200 vs 200): $.Responses[0].Error.Message expected 'One or more key attribute values are not valid: The AttributeValue for a key attribute cannot contain an empty string value.', got 'One or more parameter values are not valid. The AttributeValue for a key attribute cannot contain an empty string value. Key: pk'.
Cause 3 (dynamodb-partiql-batch-statement-per-entry-errors#task#11, BatchExecuteStatement): status expected 400, got 200; $.__type missing (expected 'com.amazon.coral.validate#ValidationException'); $.message missing (expected 'Provided list of item keys contains duplicates').
Cause 4 (dynamodb-partiql-insert-values-keyword-refusals#task#8, BatchExecuteStatement, 200 vs 200): $.Responses[0].Error missing (expected {'Code': 'ValidationError', 'Message': "Statement wasn't well formed, can't be processed: Expected LEFT_PAREN for row value constructor"}).
Cause 5 (same fixture #task#9, GetItem, 200 vs 200): $ expected {}, got {'Item': {'pk': {'S': 'f'}}}.
Cause 6 (dynamodb-partiql-more-parameters-than-placeholders#task#5, ExecuteStatement): status expected 200, got 400; $.Items missing (expected []).
Cause 7 (same fixture #task#10, BatchExecuteStatement, 200 vs 200): $.Responses[0].TableName missing (expected the fixture's table name).
Cause 8 (same fixture #task#11, ExecuteTransaction): status expected 200, got 400; $.Responses missing (expected []).
Cause 9 (same fixture #task#12, GetItem, 200 vs 200): $.Item.v.N expected '3', got '0'.
Cause 10 (dynamodb-partiql-parameters-and-literals-of-every-type#task#21, ExecuteStatement, 200 vs 200): $.Items[0].n.N expected '150', got '0'.

Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810): ExecuteStatement{Statement @required @length(1..8192), Parameters: PreparedStatementParameters @length(min 1)} -> errors include ConditionalCheckFailedException, DuplicateItemException, ResourceNotFoundException (no arity error); BatchExecuteStatement{Statements @required @length(1..25)} -> BatchStatementResponse{Error: BatchStatementError, TableName: TableName, Item: AttributeMap}; ExecuteTransaction{TransactStatements @required @length(1..100)} -> ExecuteTransactionOutput{Responses: ItemResponseList}.

Related open issues that do NOT carry these replay keys: 20261113T061255Z-dynamodb-the-partiql-parser-s-refusal-detail-for.md (a different PartiQL parser detail clause) and 20261216T114935Z-dynamodb-3-net-new-causes-the-16-mib.md (comma-joined SET clause).

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|ExecuteStatement, |BatchExecuteStatement and |ExecuteTransaction.
3. Representative: fixture dynamodb-partiql-empty-string-key-values-in-every-statement, step task#6 - run the fixture's statement with an empty-string key value and check for 400 ValidationException with the documented message instead of 200.
4. Repeat for each fixture#step in trace_ids; for causes 9 and 10 write via a parameterised statement and read the attribute back to see the N value become '0'.
