Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected dynamodb.batch-write-item-collection-metrics-list-only-the-lsi-table dynamodb.transact-write-items-collection-metrics-name-each-written-lsi-collection dynamodb.batch-write-item-fresh-5-wcu-table-with-gsi-absorbs-four-concurrent-full-batches dynamodb.execute-transaction-losing-to-a-concurrent-transaction-writes-none-of-its-statements dynamodb.put-item-racing-write-transaction-any-refusal-is-transaction-conflict dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests|_wait_active#9|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE before the deadline")
Issue-Key: dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary|_wait_active#6|AssertionError|raise AssertionError(f"table {table} not ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected|_wait_active#6|AssertionError|raise AssertionError(f"table {table} not ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.batch-write-item-collection-metrics-list-only-the-lsi-table|run#16|AssertionError|assert keys == ["ada", "bo"], (
Issue-Key: dynamodb.transact-write-items-collection-metrics-name-each-written-lsi-collection|run#16|AssertionError|assert reported == ["east", "north", "south"], (
Issue-Key: dynamodb.batch-write-item-fresh-5-wcu-table-with-gsi-absorbs-four-concurrent-full-batches|run#16|AssertionError|assert residue == {}, (
Issue-Key: dynamodb.execute-transaction-losing-to-a-concurrent-transaction-writes-none-of-its-statements|run#18|AssertionError|assert partiql_errors, (
Issue-Key: dynamodb.put-item-racing-write-transaction-any-refusal-is-transaction-conflict|run#8|AssertionError|assert refused_total, (
Issue-Key: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table|run#43|AssertionError|assert "DescribeEndpoints" in described_ops, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# dynamodb: index-bearing tables never settle, capacity bursts are not banked, metrics are duplicated and transactions never conflict (5 causes)

> _Resolution. Causes 2, 3 and 4 are FIXED and their five replay keys pass._
> _Cause 2: `ItemCollectionMetrics` is now keyed by the item COLLECTION, so a collection two of
> a call's writes reached is one entry on both multi-item surfaces
> (`state/multi_item.rs::WriteLedger::record_metrics`), pinned by
> `tests/all/item_collection_metrics_per_collection.rs`._
> _Cause 3: a global secondary index's write capacity is now the INDEX's own — the units a write
> projects into it are admitted from and charged to that index's own credit, and only the item's
> own units (and its local-index entries) are charged to the table
> (`state/table.rs::table_write_draw` / `index_write_draws`), pinned by
> `tests/all/index_write_capacity_is_the_index_own.rs`. A 5 WCU table with a 5 WCU index now
> absorbs exactly what the same table absorbs without an index._
> _Cause 4: a transaction now TAKES the items it is about before any predicate of it is weighed
> and holds them across its commit (`state/transaction_locks.rs`), so a single-item write that
> reaches one is `TransactionConflictException` and a second transaction is cancelled with the
> documented `TransactionConflict` reason and applies nothing — pinned by
> `tests/all/transaction_item_conflicts.rs` over `PutItem`/`UpdateItem`/`DeleteItem`,
> `TransactWriteItems` and `ExecuteTransaction`._
> _Cause 1 is DECLINED: a SIBLING check of this very bundle
> (`batch-write-item-fresh-5-wcu-table-with-gsi-absorbs-four-concurrent-full-batches`) waits for
> an index-bearing PROVISIONED table and its GSI to report `ACTIVE` and now passes, so the
> converged state these six checks poll for is one this emulator serves — measured on the FIRST
> `DescribeTable` after the create, for a table carrying a GSI, an LSI or both, in either capacity
> mode, and pinned over the wire by `tests/all/secondary_index_first_poll.rs`,
> `tests/all/new_table_polling.rs` and `tests/all/index_bearing_table_capacity_arms.rs`. Nothing
> in the answer differs between the sibling that converges and the six that do not._
> _Cause 5 is DECLINED: `DescribeEndpoints` answers HTTP 200 with exactly one endpoint whose
> `Address` is the `host[:port]` this emulator is reached at, stable across calls and dialable
> (`tests/all/endpoint_discovery.rs`), which is the fix the report asks for. The recorded failure
> is that the client never SENT the request; an address naming the service and region under a zone
> AWS publishes its own endpoints in is refused deliberately, because a client that adopted it
> would leave the emulator carrying the credentials it holds._

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
THIS BUNDLE CONTAINS 5 CAUSES. Each cause below must be closed before this issue is submitted; the failing check ids for each cause are named with it.

Cause 1 of 5: a table created with a secondary index never reports ACTIVE with that index.
Failing check ids: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests, dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item, dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole, dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary, dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi, dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected.
AWS: recorded behavior only: after CreateTable with a GlobalSecondaryIndexes or LocalSecondaryIndexes definition, DescribeTable converges to TableStatus ACTIVE with every GlobalSecondaryIndexes[].IndexStatus ACTIVE, which is the precondition the table_exists waiter and every client poll uses before writing.
Emulator: the poll never converges — DescribeTable keeps answering a non-ACTIVE table or an index that is not ACTIVE until the check's deadline, in six separate checks ("table <name> did not reach ACTIVE with its GSI before the deadline" / "did not reach ACTIVE before the deadline"). The table name in each message is a per-run generated value.
Why: nothing that uses a secondary index can be exercised at all — every client that waits for ACTIVE before its first write hangs. Several earlier issues on this exact symptom were marked fixed (most recently 20261212T021747Z-dynamodb-3-net-new-causes-an-index-bearing.md and 20261207T160746Z-dynamodb-2-net-new-causes-an-index-bearing.md), so the settlement path regresses repeatedly and needs a durable fix.
Fix: table and index state settlement in the CreateTable/UpdateTable control plane and what DescribeTable reports for IndexStatus.
Traces: the six check ids above.

Cause 2 of 5: ItemCollectionMetrics is emitted once per write request instead of once per item collection.
Failing check ids: dynamodb.batch-write-item-collection-metrics-list-only-the-lsi-table, dynamodb.transact-write-items-collection-metrics-name-each-written-lsi-collection.
AWS: recorded behavior only: with ReturnItemCollectionMetrics=SIZE, the response reports one entry per item collection that the request wrote on a table that has a local secondary index, however many writes touched that collection; a ConditionCheck writes nothing and contributes no entry.
Emulator: it emits one entry per write request, so a collection written twice appears twice — collection keys ['ada', 'ada', 'bo'] from BatchWriteItem and ['east', 'east', 'north', 'south'] from TransactWriteItems (the last also counting the ConditionCheck's collection).
Why: a client that sums SizeEstimateRangeGB per collection to watch the 10 GB item-collection limit double-counts a collection and mis-reports how close it is to the limit.
Fix: ItemCollectionMetrics aggregation in the BatchWriteItem and TransactWriteItems response builders — key by collection, and exclude ConditionCheck actions.
Traces: the two check ids above.

Cause 3 of 5: a provisioned table banks no burst capacity, so a batch inside the burst allowance is throttled.
Failing check ids: dynamodb.batch-write-item-fresh-5-wcu-table-with-gsi-absorbs-four-concurrent-full-batches.
AWS: recorded behavior only (burst and adaptive capacity): unused provisioned throughput is banked for up to 300 s, so a 5 WCU table with a 5 WCU index left idle for ~20 s after it becomes ACTIVE absorbs four concurrent 25-item BatchWriteItem calls whole — each answers HTTP 200 with an empty UnprocessedItems and all 100 items land.
Emulator: the second batch comes back with 5 of its 25 requests in UnprocessedItems — no burst credit was available even though the table had been idle.
Why: every ordinary bursty workload on a small provisioned table is throttled against the emulator although AWS serves it, so capacity planning done against the emulator is wrong by the size of the burst bank. (The open issue 20261215T111200Z-dynamodb-2-net-new-causes-a-freshly-created.md reports the same missing burst bank for single large writes and does not carry this check id.)
Fix: the provisioned-throughput limiter's accrual of unused capacity for the table and its indexes.
Traces: the check id above.

Cause 4 of 5: concurrent writers never conflict, so no transaction is ever cancelled.
Failing check ids: dynamodb.execute-transaction-losing-to-a-concurrent-transaction-writes-none-of-its-statements, dynamodb.put-item-racing-write-transaction-any-refusal-is-transaction-conflict.
AWS: Smithy TransactWriteItems models TransactionCanceledException, and ExecuteTransaction the same: when two transactions touch the same item concurrently one of them is cancelled (CancellationReasons carrying TransactionConflict) and none of its statements is applied; a PutItem that races an in-flight write transaction on the same item is refused TransactionConflictException.
Emulator: neither refusal was ever produced — no PartiQL transaction was cancelled in 4 rounds of contention, and no racing PutItem was refused in 6 rounds. Both checks ran their full contention budget without observing a single conflict.
Why: a client cannot test or exercise its transaction-conflict retry path at all, and work that AWS would serialize is silently interleaved, so a last-writer-wins outcome replaces the transactional guarantee.
Fix: item-level conflict detection in the transaction execution path (TransactWriteItems / ExecuteTransaction) and the single-item write path that must observe an in-flight transaction.
Traces: the two check ids above.

Cause 5 of 5: a client with SDK endpoint discovery enabled never sends DescribeEndpoints.
Failing check ids: dynamodb.discovery-enabled-and-disabled-clients-share-items-and-refusals-on-own-table.
AWS: recorded behavior only (API_DescribeEndpoints and the SDK endpoint-discovery feature): a DynamoDB client configured with endpoint discovery enabled describes endpoints once and then sends its table requests to the described Address, while a client with discovery disabled never describes them; both see the same items.
Emulator: the discovery-enabled client sent only GetItem, PutItem, Query and UpdateItem — no DescribeEndpoints request at all — so the discovered-address leg is never exercised. Hypothesis: DescribeEndpoints publishes a bare loopback host:port rather than an address naming the service and region (the open issue 20261117T055822Z-dynamodb-describeendpoints-publishes-a-bare-loopback-host-port.md reports exactly that), and an address that is not the one the client is reached on cannot be adopted, so the discovery path collapses.
Why: a tenant that relies on endpoint discovery (the pattern DynamoDB uses for account-specific endpoints) gets no discovery at all, and cannot tell whether its configuration is effective.
Fix: the DescribeEndpoints handler and the address it announces — it must name an address clients are actually reached on.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb: 1737/1824 (95%), 87 failed. Per cause:

Cause 1 — AssertionError: "table <generated-name> did not reach ACTIVE with its GSI before the deadline" (five checks) and "table <generated-name> did not reach ACTIVE before the deadline" (one check); the helper polls DescribeTable for TableStatus ACTIVE and every GlobalSecondaryIndexes[].IndexStatus ACTIVE.
Cause 2 — AssertionError: "one entry per item collection written, however many puts it took; got collection keys ['ada', 'ada', 'bo']"; "each collection a Put, Update or Delete wrote is reported once and the ConditionCheck's is not; got ['east', 'east', 'north', 'south']".
Cause 3 — AssertionError: "batch 2: burst capacity must absorb the write, so UnprocessedItems must be empty; 5 of 25 requests came back unprocessed".
Cause 4 — AssertionError: "no PartiQL transaction was cancelled in 4 rounds, so the losing case was never observed"; "no put was refused in 6 rounds, so the race with the transaction was never observed".
Cause 5 — AssertionError: "client with discovery on sent no DescribeEndpoints request; it sent ['GetItem', 'PutItem', 'Query', 'UpdateItem']".

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreateTable with a GlobalSecondaryIndex (or LSI) and poll DescribeTable for TableStatus ACTIVE with IndexStatus ACTIVE.
3. Cause 2: on a table with an LSI, BatchWriteItem several puts into the same partition key and TransactWriteItems a Put/Update/Delete plus a ConditionCheck, both with ReturnItemCollectionMetrics=SIZE; count the entries per collection.
4. Cause 3: create a PROVISIONED table at 5 RCU/5 WCU with a 5/5 GSI, wait ~20 s after ACTIVE, then issue four concurrent 25-item BatchWriteItem calls with retries disabled and read UnprocessedItems.
5. Cause 4: run two concurrent ExecuteTransaction calls over the same item, and a PutItem concurrent with a TransactWriteItems on the same item; look for TransactionCanceledException / TransactionConflictException.
6. Cause 5: create a dynamodb client with endpoint_discovery_enabled=True and record the operations it sends.
7. Or replay the check ids in trace_ids.
