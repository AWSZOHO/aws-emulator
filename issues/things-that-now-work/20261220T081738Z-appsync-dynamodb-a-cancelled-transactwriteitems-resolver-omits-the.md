Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected
Issue-Key: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected|run#38|AssertionError|assert reasons == [
Issue-Key: appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected|run#5|AssertionError|assert outcome == want, f"with only {broken} false the transaction gave {outcome!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 6695f92864f4961f73d516af98bbeb6c98998daa

# appsync__dynamodb: a cancelled TransactWriteItems resolver omits the `item` member from every cancellation reason that has no returned item, instead of emitting it as null

> _Note: this issue was identified against the code base at commit `6695f92864f4961f73d516af98bbeb6c98998daa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
Cause 1 of 1 — the AppSync DynamoDB resolver's `cancellationReasons` entries drop the `item` key whenever there is no item to return, instead of carrying it with a null value. Failing check ids: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected, appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected.

AWS: when a TransactWriteItems resolver request is cancelled, AppSync hands the invocation result back to the resolver with `ctx.result.cancellationReasons` — one entry per request item, in request order. Each entry is a three-member object `{type, message, item}`, which is AppSync's rendering of DynamoDB's CancellationReason structure (Smithy: com.amazonaws.dynamodb#CancellationReason has members Code, Message and Item; its doc states "If no error occurred for the associated item an error with a Null code and Null message will be present"). Recorded behavior: the `item` member is ALWAYS present on every entry — it is null for an entry whose condition passed (type "None", message "None"), null for a ConditionalCheckFailed entry whose condition carried `returnValuesOnConditionCheckFailure: false`, and the stored item (unmarshalled to plain JSON) for a ConditionalCheckFailed entry under the default `returnValuesOnConditionCheckFailure` of true. The entries' fixed text is the type token ("None", "ConditionalCheckFailed") and the message ("None", "The conditional request failed"); the item value is taken from the emulator's stored item for the key in the request, and the list's length and order are taken from the request's transactItems.

Emulator: the emulator only emits `item` when it actually has a stored item to put there; otherwise it omits the key entirely. In the first check, the cancelled transaction (PutItem of a note + conditional DeleteItem at a stale revision, default returnValuesOnConditionCheckFailure) produced reasons `[{'type': 'None', 'message': 'None'}, {'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': {...stored item...}}]` — the passing entry at index 0 has no `item` key, where AWS serves `{"type": "None", "message": "None", "item": null}`. In the second check, a four-item transaction (PutItem, UpdateItem, DeleteItem, ConditionCheck, each with `returnValuesOnConditionCheckFailure: false`) produced `[{'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}]` — all four entries are missing `item`, including the ConditionalCheckFailed one, which AWS serves with `"item": null` because the return of the stored item was switched off. Error type (DynamoDB:TransactionCanceledException), error message ("Transaction cancelled, please refer cancellation reasons for specific reasons [...]"), reason order and the cancellation semantics themselves are all correct — only the presence of the `item` member diverges.

Why: a resolver's response handler or a client reading `reason.item` gets `undefined` instead of `null`. Any code that distinguishes "the reason object has no item" from "the item was explicitly not returned" — a presence test (`'item' in reason`, `Object.keys(reason).length`), a JSON round-trip compared against a recorded shape, or a typed deserializer that requires the member — behaves differently against the emulator than against AWS. Code that pattern-matches the full reason object (equality against `{type, message, item}`) fails outright, which is exactly what both checks observe.

Fix: the serializer that builds `cancellationReasons` in the AppSync DynamoDB resolver's TransactWriteItems result — it must always emit the `item` member for every reason entry, populating it with the unmarshalled stored item when DynamoDB returned one and with null otherwise (both when the item's condition passed and when `returnValuesOnConditionCheckFailure` is false), rather than conditionally inserting the key.

Traces: appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected (APPSYNC_JS resolver, asserts the reason at index 0 is `{type: 'None', message: 'None', item: null}`); appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected (VTL resolver, asserts all four reasons carry `item: null` with `returnValuesOnConditionCheckFailure: false`).

## Evidence
Check appsync__dynamodb.appsync-transact-write-cancellation-reasons-carry-stored-item-rejected:
  Expected: [{'type': 'None', 'message': 'None', 'item': None}, {'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': {'pk': 'doc-b', 'rev': 3, 'title': 'memo'}}]
  Actual:   [{'type': 'None', 'message': 'None'}, {'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': {'title': 'memo', 'pk': 'doc-b', 'rev': 3}}]
  AssertionError: the cancellation reasons with the default return of the stored item were [...]

Check appsync__dynamodb.transact-write-condition-on-each-operation-type-cancels-whole-write-rejected (with only the PutItem condition false):
  Expected: {'error': 'DynamoDB:TransactionCanceledException', 'reasons': [{'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed', 'item': None}, {'type': 'None', 'message': 'None', 'item': None}, {'type': 'None', 'message': 'None', 'item': None}, {'type': 'None', 'message': 'None', 'item': None}]}
  Actual:   {'error': 'DynamoDB:TransactionCanceledException', 'reasons': [{'type': 'ConditionalCheckFailed', 'message': 'The conditional request failed'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}, {'type': 'None', 'message': 'None'}]}
  AssertionError: with only wp false the transaction gave {...}

The diverging part is solely the absent `item` member; the error type, the cancellation message and the per-item ordering match AWS.

## Steps to Reproduce
1. Create a DynamoDB table keyed on a single string hash attribute and seed an item carrying a guard attribute (e.g. {pk: 'doc-b', rev: 3, title: 'memo'} or {id: X, state: 'open'}).
2. Create an API_KEY GraphQL API with an AMAZON_DYNAMODB data source on that table (service role granting PutItem/UpdateItem/DeleteItem/ConditionCheckItem/GetItem) and a Mutation resolver whose request builds `operation: 'TransactWriteItems'` with two or more transactItems, at least one carrying a `condition` that will not hold.
3. Have the response handler return `ctx.result.cancellationReasons` verbatim (e.g. `$util.toJson($ctx.result.cancellationReasons)` or `return { result: ctx.result }`).
4. Invoke the mutation so the condition is false and the transaction cancels.
5. Observe the returned reasons: the entry whose condition passed has no `item` key at all, and so does the ConditionalCheckFailed entry when its condition set `returnValuesOnConditionCheckFailure: false`. AWS returns `"item": null` on each of those entries.
