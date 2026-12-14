Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-transact-get-items-list-index-and-nested-projection
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-transact-get-items-list-index-and-nested-projection dynamodb-transact-get-items-top-level-vs-cancellation-error-class dynamodb-transact-get-items-no-matching-projection-item-presence
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*].Item
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 23f6e3bed04c4218f1e6c1c60964e8c30f0f4f4f

# dynamodb: TransactGetItems emits an empty Item map instead of omitting Item when no attributes are projected

> _Note: this issue was identified against the code base at commit `23f6e3bed04c4218f1e6c1c60964e8c30f0f4f4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
TransactGetItems builds each element of `Responses` with an `Item` member that is always present, even when the transactional get produced no projected attributes. AWS distinguishes "an ItemResponse with no attributes" from "an ItemResponse carrying an empty attribute map": the member is simply not serialized. The emulator's output serializer emits `"Item": {}` in every such position, so `Responses[i].Item` is present-and-empty where AWS leaves it absent. This single fault shows up as three distinct replay clusters (3 + 2 + 1 = 6 affected steps), enumerated below; all three must be closed.

AWS (all three causes): Smithy com.amazonaws.dynamodb#TransactGetItemsOutput$Responses documents the rule verbatim: "If a requested item could not be retrieved, the corresponding ItemResponse object is Null, or if the requested item has no projected attributes, the corresponding ItemResponse object is an empty Map." The shape com.amazonaws.dynamodb#ItemResponse has exactly one member, `Item` (target AttributeMap), and it is NOT @required and carries no @default — so an ItemResponse with nothing projected serializes as the empty JSON object `{}`, with no `Item` key at all. HTTP status is 200 in all three cases; there is no error involved. There is no documented circumstance in which AWS emits `Item` bound to an empty map.

Emulator (all three causes): status is 200 as expected and the array length and ordering are correct, but every ItemResponse position is serialized as `{"Item": {}}`.

Why (all three causes): the presence of `Item` is the documented signal a client uses to decide whether a transactional get returned anything. Generated SDK clients surface the member as present-with-an-empty-map, so idiomatic existence tests (`if (response.responses().get(i).hasItem())` in the Java SDK, `"Item" in resp["Responses"][i]` in boto3, `resp.Responses[i].Item != nil` in Go) all answer true against the emulator and false against AWS. Code that then reads a projected attribute out of that map, or that branches on "item was retrieved", takes the wrong branch under the emulator and only fails in production. Response-equality assertions and recorded-fixture comparisons also break on the extra key.

Fix (all three causes): the TransactGetItems response serializer / handler — the point where each TransactGetItem result is turned into an ItemResponse. The ItemResponse must be constructed with `Item` unset (so the member is skipped on the wire, yielding `{}`) whenever the projection resolves to zero attributes or the key was not found, rather than being constructed with an empty AttributeMap. Because `Item` is an optional map member, the fix is to stop materializing an empty map in that position and let the serializer's omit-if-unset path run; do not special-case it in the JSON writer, since an empty AttributeMap that a caller genuinely projected to zero members is the same wire shape.

Cause 1 of 3: a projection expression that resolves through a list index and a nested path which the stored item does not contain. AWS returns the ItemResponse as the empty object `{}`; the emulator returns the whole body as `{"Responses": [{"Item": {}}]}` where AWS returns `{"Responses": [{}]}`. Fixture dynamodb-transact-get-items-list-index-and-nested-projection, step task#7 (cluster also covers that fixture's task#8 and dynamodb-transact-get-items-top-level-vs-cancellation-error-class#task#8, confirming the same shape appears alongside the cancellation-error-class path).

Cause 2 of 3: a single-element TransactItems whose ProjectionExpression names only attributes the retrieved item does not carry. AWS omits `Responses[0].Item`; the emulator reports it present as `{}`. Fixture dynamodb-transact-get-items-no-matching-projection-item-presence, step task#5 (cluster also covers task#6 of the same fixture).

Cause 3 of 3: the same no-matching-projection case across a multi-element TransactItems, where EVERY position must omit `Item`. AWS omits both `Responses[0].Item` and `Responses[1].Item`; the emulator reports both present as `{}`, showing the defect is per-element and not confined to the first position. Fixture dynamodb-transact-get-items-no-matching-projection-item-presence, step task#7.

Related but not covering: the open issue 20261208T185859Z-dynamodb-2-net-new-causes-the-transactgetitems-100.md concerns the TransactGetItems 100-item-cap refusal MESSAGE (a 400 validation path) and says nothing about the 200-response shape of ItemResponse, so it does not own any of the three causes above.

## Evidence
All six affected steps replay with the expected HTTP 200; the divergence is confined to the serialized shape of `Responses[i]`.

Cause 1 of 3 — fixture dynamodb-transact-get-items-list-index-and-nested-projection, step task#7 (divergence key service=dynamodb|TransactGetItems|status=200->200|keys=$):
  expected (AWS): {"Responses": [{}]}
  actual (emulator): {"Responses": [{"Item": {}}]}
  affected: dynamodb-transact-get-items-list-index-and-nested-projection#task#7, dynamodb-transact-get-items-list-index-and-nested-projection#task#8, dynamodb-transact-get-items-top-level-vs-cancellation-error-class#task#8

Cause 2 of 3 — fixture dynamodb-transact-get-items-no-matching-projection-item-presence, step task#5 (divergence key service=dynamodb|TransactGetItems|status=200->200|keys=$.Responses[0].Item):
  $.Responses[0].Item: unexpected_present (expected None, got {})
  affected: dynamodb-transact-get-items-no-matching-projection-item-presence#task#5, dynamodb-transact-get-items-no-matching-projection-item-presence#task#6

Cause 3 of 3 — fixture dynamodb-transact-get-items-no-matching-projection-item-presence, step task#7 (divergence key service=dynamodb|TransactGetItems|status=200->200|keys=$.Responses[0].Item,$.Responses[1].Item):
  $.Responses[0].Item: unexpected_present (expected None, got {})
  $.Responses[1].Item: unexpected_present (expected None, got {})
  affected: dynamodb-transact-get-items-no-matching-projection-item-presence#task#7

Model evidence: com.amazonaws.dynamodb#ItemResponse declares one member, `Item` -> AttributeMap, neither @required nor @default. com.amazonaws.dynamodb#TransactGetItemsOutput$Responses documentation: "...if the requested item has no projected attributes, the corresponding ItemResponse object is an empty Map." The requirement is therefore structural (member absent, object `{}`), not a message or status requirement, and carries no per-run values.

## Steps to Reproduce
1. Create a DynamoDB table and put one item whose attributes do not include the names used below.
2. Cause 1: call TransactGetItems with a single TransactItems entry whose Get targets that item and whose ProjectionExpression resolves through a list index and a nested path the item does not contain. Observe the response body is {"Responses": [{"Item": {}}]}; AWS returns {"Responses": [{}]}. Replay fixture dynamodb-transact-get-items-list-index-and-nested-projection step task#7 (and task#8, plus dynamodb-transact-get-items-top-level-vs-cancellation-error-class step task#8).
3. Cause 2: call TransactGetItems with a single Get whose ProjectionExpression names only attributes absent from the stored item. Observe Responses[0].Item is present as {}; AWS omits the member. Replay fixture dynamodb-transact-get-items-no-matching-projection-item-presence steps task#5 and task#6.
4. Cause 3: repeat step 3 with two TransactItems entries. Observe both Responses[0].Item and Responses[1].Item are present as {}; AWS omits both. Replay fixture dynamodb-transact-get-items-no-matching-projection-item-presence step task#7.
5. In each case assert on key PRESENCE, not value: `"Item" in Responses[i]` must be false against AWS and is true against the emulator.
