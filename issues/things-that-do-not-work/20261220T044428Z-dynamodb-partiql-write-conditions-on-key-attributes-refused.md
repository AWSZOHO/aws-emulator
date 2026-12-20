Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.partiql-write-and-transaction-condition-function-ccf dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|ExecuteStatement|ValidationException
Issue-Key: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth|run#27|AssertionError|assert reason == "Request Entity Too Large", (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4164067afb2d4b8914a00ca1f30f1ee669c19977

# DynamoDB: PartiQL write conditions on key attributes refused, and the 16 MiB 413 carries the wrong reason phrase

> _Note: this issue was identified against the code base at commit `4164067afb2d4b8914a00ca1f30f1ee669c19977`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Two net-new root causes in the dynamodb emulator, both grounded in failing behavioral checks.

Cause 1 of 2: a PartiQL UPDATE/DELETE whose WHERE clause carries a condition function naming a key attribute is refused as a duplicate key condition.
Failing check id: dynamodb.partiql-write-and-transaction-condition-function-ccf
AWS: Smithy (com-amazonaws-dynamodb-dynamodb-20120810) models ExecuteStatement with Statement (PartiQLStatement, required, @length 1..8192) and the errors ConditionalCheckFailedException (client, HTTP 400), TransactionConflictException, ResourceNotFoundException, ... ; ValidationException is the service-common validation error. The PartiQL reference for DELETE and UPDATE (ql-reference.delete.html / ql-reference.update.html) states the WHERE clause must identify exactly one item by its complete primary key and MAY carry further conditions, including the condition functions begins_with, attribute_exists and attribute_not_exists, which are evaluated as a condition expression — those extra predicates are allowed to name a key attribute (e.g. `WHERE pk='p2' AND sk='c1' AND NOT begins_with("sk",'z')`). When the extra condition holds the write applies (and `RETURNING ALL OLD *` returns the pre-image); when it does not hold, the write is refused with ConditionalCheckFailedException, message "The conditional request failed" (fixed text; no variable part), and the item is left untouched. Inside ExecuteTransaction the same unmet condition cancels the whole transaction with TransactionCanceledException and the message "Transaction cancelled, please refer cancellation reasons for specific reasons [ConditionalCheckFailed]" (fixed text, with the bracketed list carrying one reason code per transact statement, in statement order).
Emulator: the first such statement is refused outright with HTTP 400 ValidationException and the message "Multiple conditions on same key sk. Only single item Update/Insert/Delete are supported" (the emulator's own wording; `sk` here is the key attribute named by the condition function in the request). The statement never executes, so none of the condition-true/condition-false arms are reachable.
Why: a client that follows the documented PartiQL condition syntax cannot do conditional writes at all through PartiQL — a statement real AWS applies is rejected as malformed, and a statement real AWS refuses with ConditionalCheckFailedException surfaces as a ValidationException, which is a non-retryable "your statement is wrong" signal rather than "your condition did not hold". Conditional-write control flow keyed on ConditionalCheckFailedException never fires.
Fix: the PartiQL statement planner/validator for ExecuteStatement (and ExecuteTransaction) must separate the key-equality predicates that select the item from the remaining WHERE predicates, which become the condition expression, instead of counting every predicate that mentions a key attribute as a second key condition; the residual condition must then be evaluated at write time and yield ConditionalCheckFailedException / TransactionCanceledException on failure.

Cause 2 of 2: the pre-auth 16 MiB body-size refusal answers 413 with the reason phrase "Payload Too Large" instead of "Request Entity Too Large".
Failing check id: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth
AWS: recorded behavior only — the Smithy model says nothing about HTTP framing. The recording shows a raw POST to the DynamoDB endpoint whose body is one byte over 16 MiB (16777217 bytes) refused, before authentication, with status line `HTTP/1.1 413 Request Entity Too Large` (the RFC 2616 phrase), an empty body and Content-Length: 0. The status code 413 itself is correct in the emulator; only the reason phrase diverges.
Emulator: the same request is refused 413 with the reason phrase "Payload Too Large" (the RFC 7231 / hyper default phrase).
Why: clients and proxies that branch on, log or match the status line's reason phrase see a different refusal than AWS emits; the whole point of this gate is that it is the wire-level refusal a client sees before any service error exists, so its status line is the only thing carrying the diagnosis.
Fix: the HTTP front end's request-body size gate, where the 413 response is constructed, must set the reason phrase explicitly rather than letting the HTTP library derive it from the status code.

Neither cause is covered by an open issue: no open issue names the PartiQL condition-function path or the 413 reason phrase.

## Evidence
Cause 1 — dynamodb.partiql-write-and-transaction-condition-function-ccf:
  request:  ExecuteStatement Statement=DELETE FROM "<table>" WHERE pk='p2' AND sk='c1' AND NOT begins_with("sk", 'z') RETURNING ALL OLD *   (table has pk HASH / sk RANGE, item {pk:p2, sk:c1} present)
  expected: HTTP 200, Items = [ {"pk":{"S":"p2"},"sk":{"S":"c1"}} ], item deleted; and for the false branch HTTP 400 ConditionalCheckFailedException / "The conditional request failed" with the item unchanged; inside ExecuteTransaction HTTP 400 TransactionCanceledException / "Transaction cancelled, please refer cancellation reasons for specific reasons [ConditionalCheckFailed]".
  actual:   botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the ExecuteStatement operation: Multiple conditions on same key sk. Only single item Update/Insert/Delete are supported

Cause 2 — dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth:
  request:  raw unsigned POST, x-amz-target DynamoDB_20120810.BatchWriteItem, content-type application/x-amz-json-1.0, body exactly 16*1024*1024+1 bytes of valid JSON ({"RequestItems":{},"pad":"aaa..."})
  expected: 413 with reason phrase "Request Entity Too Large", empty body, Content-Length: 0
  actual:   413 with reason phrase "Payload Too Large"
  assertion: AssertionError: the 413's reason phrase was 'Payload Too Large', not 'Request Entity Too Large'
  (controls in the same check pass: the same body at 1024 bytes is refused 400 MissingAuthenticationTokenException unsigned and 400 ValidationException "The requestItems parameter is required for BatchWriteItem" signed, so the size gate does run before authentication.)

## Steps to Reproduce
Cause 1:
1. CreateTable with KeySchema pk(HASH, S) + sk(RANGE, S), BillingMode PAY_PER_REQUEST; wait for ACTIVE.
2. PutItem {pk:{S:p2}, sk:{S:c1}}.
3. ExecuteStatement with Statement: DELETE FROM "<table>" WHERE pk='p2' AND sk='c1' AND NOT begins_with("sk", 'z') RETURNING ALL OLD *
   -> emulator answers 400 ValidationException "Multiple conditions on same key sk. ..."; AWS deletes the item and returns it in Items.
4. PutItem {pk:{S:p1}, sk:{S:a1}, flag:{S:active}} and run DELETE ... WHERE pk='p1' AND sk='a1' AND NOT begins_with("sk", 'a') -> AWS: 400 ConditionalCheckFailedException / "The conditional request failed", item unchanged.
5. ExecuteTransaction with UPDATE "<table>" SET v = ? WHERE pk='p1' AND sk='a1' AND attribute_exists(m) -> AWS: 400 TransactionCanceledException / "Transaction cancelled, please refer cancellation reasons for specific reasons [ConditionalCheckFailed]".

Cause 2:
1. POST to the DynamoDB endpoint with headers content-type: application/x-amz-json-1.0 and x-amz-target: DynamoDB_20120810.BatchWriteItem, no Authorization header, and a syntactically valid JSON body of exactly 16777217 bytes.
2. Inspect the HTTP status line: the status is 413 but the reason phrase is "Payload Too Large"; AWS sends "Request Entity Too Large".
