Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-batch-execute-statement-select-no-where-and-keyed-attribute-exists
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-batch-execute-statement-select-no-where-and-keyed-attribute-exists
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|BatchExecuteStatement|2xx->4xx|$.Responses
Issue-Key: dynamodb|BatchExecuteStatement|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4c8bd76a8aae71cb9993e997b70c7f7eb3b90815

# BatchExecuteStatement refuses whole batch instead of per-statement errors

> _Note: this issue was identified against the code base at commit `4c8bd76a8aae71cb9993e997b70c7f7eb3b90815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchExecuteStatement

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting. The cluster is neither stub-blocked nor OWNED in the wire replay report.

Cause 1 of 1: a BatchExecuteStatement containing statements that fail per-statement validation is refused as a whole with HTTP 400, where AWS answers HTTP 200 and reports each failure inside its own Responses entry.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810, awsJson1_0): BatchExecuteStatement input Statements -> PartiQLBatchRequest @required @length min 1 max 25; output Responses -> PartiQLBatchResponse of BatchStatementResponse = structure { Error -> BatchStatementError, TableName -> TableName, Item -> AttributeMap } ("The error associated with a failed PartiQL batch statement", "The table name associated with a failed PartiQL batch statement", "A DynamoDB item associated with a BatchStatementResponse"). The ONLY errors the operation models are InternalServerError, RequestLimitExceeded and ThrottlingException — no input-validation error — so a statement-level failure is not a top-level refusal: the request succeeds with 200 and the per-statement outcome rides in BatchStatementResponse.Error. Recorded behavior for this case: a SELECT inside a batch that does not restrict the primary key in its WHERE clause is reported positionally as {'Error': {'Code': 'ValidationError', 'Message': 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.'}} — the whole sentence is fixed text for this error class — while the statements in the same batch that are legal still return their results ({'Item': {...}, 'TableName': <the statement's table>}). The Responses list is positional: one entry per submitted statement, in request order.
Emulator: the call is refused with HTTP 400 and no Responses member at all. Replay diff: `status: expected 200, got 400` and `$.Responses: missing (expected [{'Error': {'Code': 'ValidationError', 'Message': 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.'}}, {'Error': {'Code': 'ValidationError', 'Message': 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.'}}, {'Item': {...}, 'TableName': <table>}], got None)`. So the valid statement in the batch is not executed either, and the per-statement error code/message the recording requires is never produced in the modeled place.
Why: BatchExecuteStatement's whole contract is partial success — a client issues a mixed batch and walks Responses, branching on `'Error' in response[i]` per statement. Against the emulator it gets an exception instead of a result list: the statements that were valid are silently not run, the caller cannot tell WHICH statement was rejected (there is no positional information in a top-level 400), and retry logic that would re-submit only the failed statements either re-submits everything or aborts. SDK-level error handling diverges too: AWS raises nothing here, so the client code path that handles a 400 is one AWS never takes.
Fix: the BatchExecuteStatement handler in the dynamodb service crate — statement-level validation must be performed per statement and rendered into that statement's BatchStatementResponse.Error (Code 'ValidationError' plus the error class's sentence), with the whole call answering 200, the Responses list positional and one entry long per submitted statement, and the legal statements still executed. Top-level refusals must remain reserved for request-level faults (e.g. the @length 1..25 bound on Statements).
Traces: dynamodb-batch-execute-statement-select-no-where-and-keyed-attribute-exists#task#4 (the only member of the cluster).

Related but NOT covering this: open issue 20261220T044428Z-dynamodb-partiql-write-conditions-on-key-attributes-refused.md concerns PartiQL write conditions on key attributes and the 16 MiB 413 reason phrase, and carries neither this fixture/step key nor the per-statement-error contract.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 11368/11606 steps passed (97.9%), bootstrap_signal false, emulator_up true, 39 divergence clusters, all dynamodb — a fidelity defect, not a service that is down. This cluster (index 4) carries stub_path "" and owned_by [].

Fixture dynamodb-batch-execute-statement-select-no-where-and-keyed-attribute-exists, step task#4, operation BatchExecuteStatement, expected status 200, actual status 400, affected_count 1:
  status: expected 200, got 400
  $.Responses: missing (expected [{'Error': {'Code': 'ValidationError', 'Message': 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.'}}, {'Error': {'Code': 'ValidationError', 'Message': 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.'}}, {'Item': {'pk': {'S': 'p1'}, 'ss': {'S': 'yes'}, 'sk': {'S': 's1'}}, 'TableName': 'sim2real-probe-dynamodb-pq-nowhere-16535698'}], got None)

Fixed vs variable parts of the recorded per-statement error: Code 'ValidationError' and the sentence 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.' are fixed text for this error class. The table name sim2real-probe-dynamodb-pq-nowhere-16535698, the item attributes (pk/ss/sk values) and the request id are this run's values filling the template — only the SHAPE (positional entries; 'Error' for the two failing SELECTs; 'Item' + 'TableName' for the legal one) is the requirement.

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): BatchExecuteStatement input Statements -> PartiQLBatchRequest @required @length 1..25; output Responses -> PartiQLBatchResponse of BatchStatementResponse { Error -> BatchStatementError, TableName, Item }; modeled errors are only InternalServerError (500), RequestLimitExceeded (400) and ThrottlingException (400) — no validation error, so statement-level failures belong in Responses.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay simparity-wire-aws-v1; fixture dynamodb-batch-execute-statement-select-no-where-and-keyed-attribute-exists step task#4 reproduces it.
2. Manually: CreateTable(TableName=<t>, KeySchema=[{pk,HASH},{sk,RANGE}], AttributeDefinitions=[{pk,S},{sk,S}], BillingMode='PAY_PER_REQUEST'); wait table_exists; PutItem {pk:{S:'p1'}, sk:{S:'s1'}, ss:{S:'yes'}}.
3. BatchExecuteStatement(Statements=[{'Statement': "SELECT * FROM \"<t>\""}, {'Statement': "SELECT * FROM \"<t>\" WHERE ss = 'yes'"}, {'Statement': "SELECT * FROM \"<t>\" WHERE pk = 'p1' AND sk = 's1'"}]) — i.e. two SELECTs that do not restrict the primary key plus one that does.
4. Assert HTTP 200 (not 400) and a Responses list with one entry per statement, in order: entries 1 and 2 carry Error {Code 'ValidationError', Message 'Select statements within BatchExecuteStatement must specify the primary key in the where clause.'} and entry 3 carries the matched Item together with TableName <t>. The emulator answers HTTP 400 with no Responses member.
5. Regression guards: a batch of more than 25 statements, or an empty Statements list, must still be refused at the top level (the @length 1..25 bound); and a batch whose statements are all legal must still answer 200 with the items it matched.
