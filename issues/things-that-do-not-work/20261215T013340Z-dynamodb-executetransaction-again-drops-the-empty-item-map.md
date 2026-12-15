Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.execute-transaction-read-response-shapes-and-write-consumed-capacity dynamodb.execute-transaction-read-responses-three-way-shape-and-write-consumed-capacity
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.execute-transaction-read-response-shapes-and-write-consumed-capacity|run#10|AssertionError|assert responses == [{"Item": {"attr": {"S": "v1"}}}, {"Item": {}}, {}], (
Issue-Key: dynamodb.execute-transaction-read-responses-three-way-shape-and-write-consumed-capacity|run#13|AssertionError|assert responses[1] == {"Item": {}}, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 71d760c48e8aaa4f4b5da724c95a63d7051d01c2

# dynamodb: ExecuteTransaction again drops the empty Item map for a sparse projection, so an existing key reads as absent (regression)

> _Note: this issue was identified against the code base at commit `71d760c48e8aaa4f4b5da724c95a63d7051d01c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteTransaction

## Description
THIS BUNDLE CONTAINS 1 CAUSE, grounded in 2 failing behavioral checks, both listed under the replay report heading `### dynamodb`. Neither is marked ALREADY FILED nor OWNED in the report. This is a re-appearance of behavior TWO resolved issues already claimed to fix — issues/things-that-now-work/20261129T202112Z-dynamodb-2-net-new-causes-executetransaction-drops-the.md (Cause 1) and issues/things-that-now-work/20261211T202135Z-dynamodb-2-regressed-partiql-causes-executetransaction-again-drops.md (Cause 1), both of which carry exactly these two check ids in Issue-Trace-Ids and these two assertion lines as Issue-Keys — so it is described as a regression, not as a newly discovered defect. The call is NOT refused (HTTP 200 both in AWS and in the emulator), so this is a response-shape divergence, not a reopened refusal.

=== Cause 1 of 1: a read-only ExecuteTransaction answers no `Item` key at all for a key that EXISTS but carries none of the projected attributes, so a sparse hit is indistinguishable from a miss. Failing checks: dynamodb.execute-transaction-read-response-shapes-and-write-consumed-capacity, dynamodb.execute-transaction-read-responses-three-way-shape-and-write-consumed-capacity. ===
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810, awsJson1_0): ExecuteTransaction input TransactStatements -> ParameterizedStatements @required @length 1..100; output Responses -> ItemResponseList @length 1..100 of ItemResponse. ItemResponse has exactly ONE member, `Item` -> AttributeMap, and it is OPTIONAL (no @required, no @default). Because that member is optional and the map it targets may be empty, a SELECT of one projected attribute renders three DISTINCT per-statement wire shapes, one entry per TransactStatement in request order: {"Item": {<projected attributes>}} when the key exists and the projection yields attributes; {"Item": {}} — member PRESENT, map EMPTY — when the key exists but the projection selects nothing on that item; and {} — member ABSENT — when the key does not exist. HTTP 200, no error code, on all three. The three-way distinction itself is recorded behavior only; the model contributes the optionality of `Item`, which is precisely what makes present-but-empty and absent different values on the wire.
Emulator: the middle entry comes back as {} — no `Item` member — byte-identical to the absent-key entry. Replay output: "expected [hit, exists-without-attr, absent] shapes, got [{'Item': {'attr': {'S': 'v1'}}}, {}, {}]" and "expected an existing item lacking the projected attribute to answer an empty Item, got {}". The hit entry and the absent-key entry are both correct; ONLY the exists-without-projected-attribute case is collapsed. The attribute names, key values and table name in those excerpts are per-run request values and are not part of the requirement — the requirement is the presence/absence of the `Item` member on each entry.
Why: clients use a read transaction as an existence probe by projecting one attribute and testing whether `Item` is set (SDKs surface it as present/absent, several expose a hasItem()-style accessor). With the member omitted, every row whose projected attribute happens to be unset reads as non-existent, so the caller INSERTs over a live item or reports a record as missing. The divergence is silent — HTTP 200 with a well-formed body — so nothing surfaces it to the client.
Fix: the ExecuteTransaction read path / ItemResponse serializer in the dynamodb service. Build one ItemResponse per statement and set `Item` to an EMPTY AttributeMap when the key MATCHED but the projection yielded nothing, leaving the member unset only when the key did not match. The decision is per entry, not per list. IMPORTANT: do not implement it by sharing one "omit `Item` when the projected map is empty" rule with TransactGetItems — TransactGetItems requires the OPPOSITE (AWS documents TransactGetItemsOutput.Responses as "if the requested item has no projected attributes, the corresponding ItemResponse object is an empty Map", i.e. a bare {}), which is what issue 20261208T001927Z-dynamodb-transactgetitems-emits-an-empty-item-member-instead.md tracks. Hypothesis: a shared ItemResponse serializer omits `Item` whenever the projected attribute map is empty, which satisfies TransactGetItems and regresses ExecuteTransaction; the two operations need per-operation rules, and the two prior resolutions evidently did not pin that apart durably since the same two checks have now regressed twice.
Traces: dynamodb.execute-transaction-read-response-shapes-and-write-consumed-capacity, dynamodb.execute-transaction-read-responses-three-way-shape-and-write-consumed-capacity.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 2540/2617 checks passed (97.1%), mismatched 71, errored 6, skipped 0, bootstrap_signal false. Service dynamodb answered 1639 of 1679 checks (98%), so this is a fidelity defect, not a service that is down. Both checks below are listed under the report heading `### dynamodb`, verdict=mismatch, with no ALREADY FILED stub marker and no OWNED-by line.

ExecuteTransaction, 200 -> 200, response-shape divergence (no status code and no error code involved):

  check dynamodb.execute-transaction-read-response-shapes-and-write-consumed-capacity (check source line 43):
    AssertionError: expected [hit, exists-without-attr, absent] shapes, got [{'Item': {'attr': {'S': 'v1'}}}, {}, {}]
    expected: [{"Item": {"attr": {"S": "v1"}}}, {"Item": {}}, {}]

  check dynamodb.execute-transaction-read-responses-three-way-shape-and-write-consumed-capacity (check source line 50):
    AssertionError: expected an existing item lacking the projected attribute to answer an empty Item, got {}
    expected: responses[1] == {"Item": {}}

Both checks seed (pk='p1', sk=<present>) WITH the projected attribute and (pk='p1', sk=<sparse>) WITHOUT it, and never write the third sort key at all. Entry 0 and entry 2 match AWS in both checks, so the single diverging value is the PRESENCE of the `Item` member on the sparse entry. The write-transaction legs of both checks (Responses == [] and exactly one ConsumedCapacity entry naming the table, 4.0 units for the INSERT+DELETE pair in the second check) are never reached — the read assertion fires first — so they are unverified, not known-good.

Model citation: ItemResponse = structure { Item: AttributeMap } with Item OPTIONAL (no @required/@default); ExecuteTransactionOutput.Responses -> ItemResponseList @length 1..100; ExecuteTransactionInput.TransactStatements -> ParameterizedStatements @required @length 1..100. ExecuteTransaction's modeled errors (IdempotentParameterMismatchException, InternalServerError, ProvisionedThroughputExceededException, RequestLimitExceeded, ResourceNotFoundException, ThrottlingException, TransactionCanceledException, TransactionInProgressException) are all irrelevant here: the recorded response is a 200.

Prior resolutions that no longer hold (same check ids, same assertion keys, byte-identical assertion output):
  issues/things-that-now-work/20261129T202112Z-dynamodb-2-net-new-causes-executetransaction-drops-the.md (Cause 1)
  issues/things-that-now-work/20261211T202135Z-dynamodb-2-regressed-partiql-causes-executetransaction-again-drops.md (Cause 1)
The second of those was itself filed as a regression of the first; this is the third observation of the same collapse.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1, specifically the two check ids in trace_ids.
2. Create a PAY_PER_REQUEST table keyed (pk HASH, sk RANGE) with AttributeDefinitions pk:S, sk:S and wait for table_exists.
3. PutItem {pk:'p1', sk:'<present>', attr:'<value>'} (carries the attribute that will be projected) and PutItem {pk:'p1', sk:'<sparse>'} (no such attribute). Do NOT write a third sort key.
4. Call ExecuteTransaction with three statements in this order: SELECT attr FROM "<table>" WHERE pk='p1' AND sk='<present>' / '<sparse>' / '<absent>' (the second check binds the same keys through Parameters instead of literals — both forms must behave identically).
5. Assert Responses has 3 entries and equals [{"Item": {"attr": {"S": "<value>"}}}, {"Item": {}}, {}]: entry 1 must carry a PRESENT but EMPTY Item map, and entry 2 must have NO Item member at all. The emulator currently returns {} for entry 1.
6. Then run a write-only ExecuteTransaction (two UPDATEs, or an INSERT plus a DELETE) with ReturnConsumedCapacity=TOTAL and confirm Responses == [] and exactly one ConsumedCapacity entry naming the table (4.0 CapacityUnits for the transactional INSERT+DELETE pair of two small items), then confirm the effects with independent ConsistentRead GetItems. These legs are currently unreached and must also be verified.
7. Re-replay the TransactGetItems bindings of 20261208T001927Z-dynamodb-transactgetitems-emits-an-empty-item-member-instead.md and confirm they STILL answer a bare {} for an item that projects nothing — the ExecuteTransaction fix must not be applied to TransactGetItems.
8. Both checks in trace_ids must pass before closing.
