Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__dynamodb.appsync-js-cancelled-transact-get-still-hands-items-and-reasons-to-response appsync__dynamodb.appsync-vtl-transact-get-mistyped-key-cancels-whole-read-rejected appsync__dynamodb.appsync-js-transact-get-without-transact-items-field-rejected appsync__dynamodb.appsync-js-transact-write-without-transact-items-field-rejected appsync__dynamodb.appsync-vtl-transact-get-without-transact-items-rejected appsync__dynamodb.appsync-js-transact-put-item-without-key-rejected-and-tally-update-not-applied appsync__dynamodb.appsync-js-transact-write-on-versioned-data-source-rejected appsync__dynamodb.appsync-vtl-sync-last-sync-older-than-delta-ttl-scans-base-table
Issue-Key: appsync__dynamodb.appsync-js-cancelled-transact-get-still-hands-items-and-reasons-to-response|run#38|AssertionError|assert reasons[0] == {"type": "None", "message": "None"}, (
Issue-Key: appsync__dynamodb.appsync-vtl-transact-get-mistyped-key-cancels-whole-read-rejected|run#45|AssertionError|assert result["cancellationReasons"] == reasons, (
Issue-Key: appsync__dynamodb.appsync-js-transact-get-without-transact-items-field-rejected|run#34|AssertionError|assert got == MISSING, f"a read with no transactItems field: expected {MISSING!r}, got {got!r}"
Issue-Key: appsync__dynamodb.appsync-js-transact-write-without-transact-items-field-rejected|run#35|AssertionError|assert got == MISSING, f"a write with no transactItems field: expected {MISSING!r}, got {got!r}"
Issue-Key: appsync__dynamodb.appsync-vtl-transact-get-without-transact-items-rejected|run#39|AssertionError|assert omitted == want, f"an absent transactItems was refused as {omitted!r}, expected {want!r}"
Issue-Key: appsync__dynamodb.appsync-js-transact-put-item-without-key-rejected-and-tally-update-not-applied|run#43|AssertionError|assert got == want, f"keyless PutItem: expected {want!r}, got {got!r}"
Issue-Key: appsync__dynamodb.appsync-js-transact-write-on-versioned-data-source-rejected|run#35|AssertionError|assert refused.get("data") == {"detected": None}, (
Issue-Key: appsync__dynamodb.appsync-vtl-sync-last-sync-older-than-delta-ttl-scans-base-table|_settle#39|AssertionError|assert time.monotonic() < deadline, f"{what}: expected ids {sorted(want)!r}, last read {sorted(seen)!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: a002c20ab9e7f9ca380a32e0484493f0b42f3be8

# appsync__dynamodb: 5 net-new causes — cancellationReasons carry an extra item member, missing-transactItems refusals use the empty-list wording, a keyless TransactPutItem message gains a period, a versioned data source executes TransactWriteItems, and a stale Sync does not fall back to the base table

> _Note: this issue was identified against the code base at commit `a002c20ab9e7f9ca380a32e0484493f0b42f3be8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
Five independent divergences in the emulator's AMAZON_DYNAMODB resolver support (JS and VTL). Each cause is numbered; a fixer must close all five.

Cause 1 of 5: cancellationReasons entries carry an `item` member AWS does not send.
AWS: recorded behavior only (reference: the DynamoDB TransactGetItems resolver reference). When a transactional read is cancelled, each entry handed to the response handler is exactly {"type": <reason type>, "message": <reason message>} — for an item that itself was fine, {"type": "None", "message": "None"}; there is no `item` key.
Emulator: every entry additionally carries "item": null, in both the JS and the VTL path.
Why: a response handler that enumerates the reason object's keys, or compares it for equality, sees a member AWS never sends.
Fix: the serialization of cancellationReasons in the DynamoDB resolver's response context.
Traces: appsync__dynamodb.appsync-js-cancelled-transact-get-still-hands-items-and-reasons-to-response, appsync__dynamodb.appsync-vtl-transact-get-mistyped-key-cancels-whole-read-rejected

Cause 2 of 5: an ABSENT transactItems field is refused with the empty-list wording.
AWS: a TransactGetItems/TransactWriteItems request object with no transactItems field at all is refused with a GraphQL error errorType "Code" (VTL: "MappingTemplate") and the fixed message "TransactGetItems requires a transactItems to be provided." / "TransactWriteItems requires a transactItems to be provided." — distinct from the message for a transactItems present but empty.
Emulator: answers "TransactGetItems requires at least one transact get item to be provided." / "TransactWriteItems requires at least one transact write item to be provided.", i.e. it collapses the absent-field case into the empty-list case.
Why: a client cannot tell a handler that forgot the field from one that built an empty list, and the message it is shown is not AWS's.
Fix: the DynamoDB transact request validation (absent vs empty transactItems) for both the JS and VTL paths.
Traces: appsync__dynamodb.appsync-js-transact-get-without-transact-items-field-rejected, appsync__dynamodb.appsync-js-transact-write-without-transact-items-field-rejected, appsync__dynamodb.appsync-vtl-transact-get-without-transact-items-rejected

Cause 3 of 5: the keyless TransactPutItem refusal gains a trailing period.
AWS: a TransactWriteItems PutItem entry with no key is refused with errorType "Code" and the fixed message "TransactPutItem requires a key to be provided" — no trailing period — and no part of the transaction is applied.
Emulator: answers "TransactPutItem requires a key to be provided."
Why: the message is part of the contract; a client matching it exactly does not recognise the refusal.
Fix: the wording of that refusal in the DynamoDB transact request validation.
Traces: appsync__dynamodb.appsync-js-transact-put-item-without-key-rejected-and-tally-update-not-applied

Cause 4 of 5: a versioned data source executes TransactWriteItems instead of refusing it.
AWS: a resolver issuing TransactWriteItems through a data source with dynamodbConfig.versioned = true is refused — with or without a syncConfig conflict detector — with data {<field>: null} and one GraphQL error, errorType "Code", message "Unsupported operation 'TransactWriteItems'. Datasource Versioning only supports the following operations (TransactGetItems,PutItem,BatchGetItem,Scan,Query,GetItem,DeleteItem,UpdateItem,Sync)" (fixed text), and the table is left untouched.
Emulator: the write is executed — the field returns data (the written item list) and the row is stored.
Why: a client relying on versioning to block unsupported operations gets writes that bypass conflict detection entirely, and its negative path never fires.
Fix: the DynamoDB resolver's operation gate for versioned data sources.
Traces: appsync__dynamodb.appsync-js-transact-write-on-versioned-data-source-rejected

Cause 5 of 5: a Sync whose lastSync is older than the delta retention does not fall back to a base-table scan.
AWS: when the requested lastSync predates deltaSyncTableTTL, AppSync scans the BASE table, so the answer is the table's current rows — including a row written straight to the base table and excluding a row that was deleted.
Emulator: answers from the delta table instead, returning the deleted ("erased") row and omitting the row written directly to the base table.
Why: a client resuming from a stale cursor is handed a resurrected deleted item and misses live items — the delta-sync contract's whole point.
Fix: the Sync operation's cursor-age branch in the DynamoDB resolver (base-table scan vs delta query).
Traces: appsync__dynamodb.appsync-vtl-sync-last-sync-older-than-delta-ttl-scans-base-table

## Evidence
cancellationReasons: "the well-typed first request item's reason was {'type': 'None', 'message': 'None', 'item': None}" (expected {'type': 'None', 'message': 'None'}); VTL: reasons [{'type': 'None', 'message': 'None', 'item': None}, {'type': 'ValidationError', 'message': 'The provided key element does not match the schema', 'item': None}, …] expected the same entries without 'item'.
missing transactItems: got ('Code', 'TransactGetItems requires at least one transact get item to be provided.') expected ('Code', 'TransactGetItems requires a transactItems to be provided.'); write path: got ('Code', 'TransactWriteItems requires at least one transact write item to be provided.') expected ('Code', 'TransactWriteItems requires a transactItems to be provided.'); VTL: ('MappingTemplate', 'TransactGetItems requires at least one transact get item to be provided.') expected ('MappingTemplate', 'TransactGetItems requires a transactItems to be provided.').
keyless put: got ('Code', 'TransactPutItem requires a key to be provided.') expected ('Code', 'TransactPutItem requires a key to be provided').
versioned source: "the write under conflict detection still returned data: {'detected': '[{\"id\":\"crate-held\"}]'}"; expected data {'detected': None} plus ('Code', "Unsupported operation 'TransactWriteItems'. Datasource Versioning only supports the following operations (TransactGetItems,PutItem,BatchGetItem,Scan,Query,GetItem,DeleteItem,UpdateItem,Sync)").
stale Sync: "expected ids ['direct-…', 'kept-…'], last read ['erased-…', 'kept-…']" (the ids are per-run values; the shape is: the deleted row is returned and the base-table-only row is missing).

## Steps to Reproduce
1. Create a GraphQL API with an AMAZON_DYNAMODB data source over a base table (and a delta table) and JS/VTL resolvers issuing TransactGetItems / TransactWriteItems.
2. Issue a transactional read whose second item has a mistyped key -> inspect ctx.result.cancellationReasons: each entry carries an extra 'item': null.
3. Issue a request object with no transactItems field -> the refusal uses the 'at least one …' wording.
4. Issue TransactWriteItems with a PutItem entry lacking a key -> the message ends with a period.
5. CreateDataSource with dynamodbConfig.versioned=true (with and without syncConfig conflictDetection VERSION) and run a TransactWriteItems resolver -> the write succeeds instead of the 'Unsupported operation' refusal; GetItem shows the row stored.
6. Run a Sync with lastSync older than deltaSyncTableTTL after deleting one row and writing another straight to the base table -> the deleted row comes back and the base-table row is missing.
