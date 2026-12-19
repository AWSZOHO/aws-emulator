Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.provisioned-write-throttle-reason-and-metric-agreement-rejected dynamodb.execute-transaction-on-large-item-throttled-at-one-wcu-rejected dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.provisioned-write-throttle-reason-and-metric-agreement-rejected|run#33|AssertionError|assert len(w2['accepted']) < 0.5 * len(w1['accepted']), (
Issue-Key: dynamodb.execute-transaction-on-large-item-throttled-at-one-wcu-rejected|run#16|AssertionError|assert committed >= 1, (
Issue-Key: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5

# dynamodb: 2 net-new causes — a freshly created PROVISIONED table carries no accumulated burst credit (so a write whose billed cost exceeds the per-second rate can never be admitted), and an index-bearing table still never settles ACTIVE with its GSI

> _Resolution. Cause 1 is FIXED and both of its checks replay green. Neither the capacity a
> table PROVISIONS nor the per-partition-key ceiling beneath it refuses one write for its
> SIZE any more: a draw larger than one second of the rate in force is served while that
> ceiling has not already been lent, ahead of its own refill, more than the greater of the
> documented burst window's worth of its rate and this one draw's billed cost
> (`state::capacity::table_lending_allowance`), and the partition behind a key admits one such
> draw while it has not been drawn past its own refill and is charged it in full
> (`state::capacity::KeyWriteBudgets::admits_draw`). So the ~372 KB item the item API writes to
> a table seconds old can be rewritten TRANSACTIONALLY at twice the units — 744 on a 1-WCU
> table — and is charged what it consumed, while a RUN of such draws still runs the lending out
> and is refused with the quota's own sentence and `ThrottlingReasons`. Pinned by
> `tests/all/draws_past_the_rate_in_succession.rs` beside the first-write half in
> `tests/all/large_write_on_a_table_seconds_old.rs`.
> Cause 2 is DECLINED as not a defect of this emulator, for the fifth time: a `CreateTable`
> that declares its indexes answers the table `CREATING` with every global secondary index
> `CREATING`, and the FIRST `DescribeTable` poll after it reports the table `ACTIVE` with every
> one of those indexes `ACTIVE` — for the very shape these two checks build — pinned over the
> wire by `tests/all/index_bearing_table_capacity_arms.rs` (which also drives the per-index
> `INDEXES` arms and the `UpdateItem` key-vs-projected ladder behind the wait),
> `tests/all/secondary_index_first_poll.rs` and `tests/all/new_table_polling.rs`;
> `LocalSecondaryIndexDescription` declares no `IndexStatus` member at all, so the report's
> claim that both index lists carry one holds only for the global list. The attempt recorded on
> `issues/things-that-now-work/20261205T000000Z-dynamodb-a-table-with-a-gsi-does-not-settle-inside-the-checks-wait-and-the-paced-hot-key-load.md`
> logged the COMPLETE request stream of these same two check ids and found no `DescribeTable`
> in it — `CreateTable` and, 8–9 ms later, the cleanup `DeleteTable` — so the wait raises
> before one poll of its loop, and no answer this emulator gives can change it._

> _Note: this issue was identified against the code base at commit `ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutItem

## Description
THIS BUNDLE CONTAINS 2 CAUSES. Both must be closed before submitting. Neither of the 4 failing checks below is reported by the behavioral suite as ALREADY FILED or OWNED by an open issue; related-but-different open issues are named per cause.

Cause 1 of 2: the provisioned-throughput limiter starts a table's bucket empty and only refills at the configured rate, so a fresh PROVISIONED table admits almost nothing and an operation whose single billed cost exceeds the per-second rate can never be admitted at all.
Failing check ids: dynamodb.provisioned-write-throttle-reason-and-metric-agreement-rejected, dynamodb.execute-transaction-on-large-item-throttled-at-one-wcu-rejected.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): CreateTable.ProvisionedThroughput -> ProvisionedThroughput{ReadCapacityUnits, WriteCapacityUnits}; ProvisionedThroughputExceededException is a client error, HTTP 400 (defaulted), with members message and ThrottlingReasons -> ThrottlingReasonList, and ThrottlingReason{reason, resource} is documented as ResourceType+OperationType+LimitType with ProvisionedThroughputExceeded = "the request rate is exceeding the provisioned throughput capacity ... configured for a table". The model says nothing about burst; the rest is recorded behavior plus the DynamoDB provisioned-capacity documentation: unused capacity is retained as burst credit (documented as up to 300 s of unused capacity), so a table that has just been created and has consumed nothing admits a BURST of writes well beyond its configured units/second before refusals begin, and a second wave offered immediately after meets a drained bucket and is admitted far less freely (the recording shows roughly 1,100 units admitted across the two 1,000-write waves on a 1-WCU table, with wave 2 under half of wave 1; those counts are recorded values, the requirement is burst-then-drain behaviour bounded by the configured capacity, not a literal number). A transactional write is billed twice the item's rounded size, so a PartiQL transaction on a ~372 KB item costs 744 WCU; on AWS the accrued credit of a fresh 1-WCU table admits the first such transaction (it returns ConsumedCapacity 744.0) and only a later one is refused.
Emulator: admission tracks the configured rate with no accrued credit. On the 1-WCU table, wave 1 of 1,000 concurrent 1 KB PutItems admitted 4 writes and wave 2 admitted 2 — no burst, and no burst-exhaustion split between the waves (the check asserts wave 2 < 0.5 x wave 1 and gets 2 against 4). On the same shape of table, the very FIRST ExecuteTransaction on a ~372 KB item is refused 400 ProvisionedThroughputExceededException — the status, the code, the message ("The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.") and ThrottlingReasons ([{reason: TableWriteProvisionedThroughputExceeded, resource: <the table ARN>}]) are all correct, but the refusal fires before anything commits, so nothing with a billed cost above the configured per-second rate can ever succeed.
Why: every client that writes a short burst against a newly created provisioned table — a seeding loop, an import, a fixture, a CloudFormation post-deploy load — is refused where AWS accepts it, and retry/backoff logic never converges because the bucket never holds more than one second of capacity. Worse, any single operation billed above the configured rate (a transactional write of a large item: 744 WCU on a 1-WCU table, but equally a 400 KB PutItem on a small table) is refused unconditionally and forever on the emulator, while on AWS it is admitted out of accrued credit; a caller cannot distinguish "too fast" from "impossible" and the per-item capacity figures AWS would return are never observable.
Fix: the provisioned-throughput limiter in the data-plane capacity metering/state (the token bucket consulted by the PutItem / BatchWriteItem / ExecuteTransaction / TransactWriteItems handlers) — a table's bucket must start with and accrue unused capacity up to the documented burst window, and its depth must be at least large enough that a single legal request's billed cost can be admitted. The refusal shape itself (code, message, ThrottlingReasons.reason/resource) is already correct and must be preserved.

Cause 2 of 2: an index-bearing table still never settles ACTIVE with its secondary indexes inside a client's bounded wait.
Failing check ids: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate, dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change.
AWS: Smithy: CreateTable answers a TableDescription whose TableStatus is the TableStatus enum (CREATING, UPDATING, DELETING, ACTIVE, ...) and whose GlobalSecondaryIndexes[]/LocalSecondaryIndexes[] entries each carry IndexStatus (CREATING, UPDATING, DELETING, ACTIVE); ResourceInUseException documents CREATING as a transient state a caller waits out. A PAY_PER_REQUEST table created with one GSI and one LSI therefore converges, inside an ordinary DescribeTable poll (the SDK table_exists/table-active waiters, or these checks' 2 s loop), to TableStatus=ACTIVE with every index IndexStatus=ACTIVE.
Emulator: the converged state is never observed inside the window the client allows — both checks give up from their own 2 s DescribeTable loop with "table <name> did not reach ACTIVE with its GSI before the deadline" (the deadline is the check's whole remaining budget minus 60 s). The generated table names in the output are per-run values and are not part of the requirement.
Why: any client that creates an index-bearing table and waits for it — an SDK waiter, CloudFormation/CDK, or a hand-written poll — blocks to its own deadline and fails, and everything behind that wait is unreachable: here the per-table/per-index ConsumedCapacity breakdown under ReturnConsumedCapacity=INDEXES for DeleteItem/BatchWriteItem/PutItem on a sparse item, and the UpdateItem index write-unit ladder (2 units for an index whose key value moved, 1 for an index that only re-stores a changed projected attribute).
Fix: the CreateTable/UpdateTable table-and-index state machine and DescribeTable's projection of index status — index statuses must settle to ACTIVE together with the table, and the control-plane calls preceding the wait must not consume the caller's whole budget. This exact surface is carried open by 20261213T055745Z-dynamodb-7-net-new-causes-the-exclusivestartkey-refusal.md (Cause 3) and 20261207T160746Z-dynamodb-2-net-new-causes-an-index-bearing.md (Cause 1), and was claimed fixed by 20261212T021747Z-dynamodb-3-net-new-causes-an-index-bearing.md and 20261202T041207Z-dynamodb-4-net-new-causes-an-index-bearing.md; none of them carries these two check ids, so they are filed here and should be closed together with those open issues.

Traces: the 4 failing check ids listed per cause above, as examples.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 2539/2617 passed; 72 mismatched, 6 errored. The 4 checks below are this service's failures that the report marks neither ALREADY FILED nor OWNED. All four are reported with verdict 'mismatch'.

Cause 1 — dynamodb.provisioned-write-throttle-reason-and-metric-agreement-rejected: table created with BillingMode=PROVISIONED, ProvisionedThroughput={ReadCapacityUnits:500, WriteCapacityUnits:1}; two back-to-back waves of 1,000 PutItems of 1 KB items (20 workers, retries disabled). Expected: wave 1 admits a burst out of accrued credit and wave 2, meeting a drained bucket, admits fewer than half as many (total admitted bounded by the burst ceiling the recording measured, ~1,100, padded to 1,500). Actual: AssertionError "wave 2 admitted 2 writes against wave 1's 4 -- the accumulated burst credit was not consumed by wave 1, so the limiter is not a token bucket" — i.e. 4 admitted then 2 admitted, which is simply the configured 1 unit/s, with no credit ever accrued.

Cause 1 — dynamodb.execute-transaction-on-large-item-throttled-at-one-wcu-rejected: same 1-WCU PROVISIONED table; a 2-unit transaction on a small item commits correctly, then ExecuteTransaction `UPDATE "<table>" SET bumps = bumps + ? WHERE pk = ?` against a ~372 KB item. Expected: the first such transaction commits and reports ConsumedCapacity CapacityUnits 744.0, a later one is refused. Actual: the FIRST one is refused — HTTP 400, Code 'ProvisionedThroughputExceededException', Message 'The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.', ThrottlingReasons [{'reason': 'TableWriteProvisionedThroughputExceeded', 'resource': 'arn:aws:dynamodb:<region>:<account>:table/<table>'}] — status, code, message and reason all match AWS; the defect is that it fires with zero transactions committed ("the first transaction on the ~372 KB item was refused on a fresh 1-WCU table, so its billed size was never returned"). The request id, ARN account/region and table name in that response are per-run values.

Cause 2 — Expected: after CreateTable(BillingMode=PAY_PER_REQUEST) with GSI gsi1 (HASH gpk) and LSI lsi1 (HASH pk, RANGE lsk), a 2 s DescribeTable poll reports TableStatus=ACTIVE with every GlobalSecondaryIndexes[].IndexStatus=ACTIVE and the data-plane body runs. Actual: AssertionError raised by each check's own poll — "table sim2real-behav-ddbbwdl-82739923a4f5 did not reach ACTIVE with its GSI before the deadline" and "table sim2real-behav-ddbupl-bca63f54670c did not reach ACTIVE with its GSI before the deadline" (table names are per-run generated values). Neither check reaches its ReturnConsumedCapacity=INDEXES assertions.

Model citations (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): ProvisionedThroughputExceededException — errorKind client, httpError 400 (defaulted), members message -> ErrorMessage and ThrottlingReasons -> ThrottlingReasonList; ThrottlingReason{reason -> Reason, resource -> Resource} documented as ResourceType+OperationType+LimitType with ProvisionedThroughputExceeded / AccountLimitExceeded / KeyRangeThroughputExceeded; CreateTable.ProvisionedThroughput -> ProvisionedThroughput; TableDescription.TableStatus -> TableStatus enum; GlobalSecondaryIndexDescription.IndexStatus / LocalSecondaryIndexDescription -> IndexStatus enum.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 suite.
2. Cause 1 (burst credit): CreateTable with BillingMode=PROVISIONED and ProvisionedThroughput {ReadCapacityUnits:500, WriteCapacityUnits:1}; with retries disabled, fire 1,000 PutItems of 1 KB items concurrently, then immediately fire a second identical wave. Expect the first wave to admit a burst out of accrued credit, the second to admit fewer than half as many, the total to stay inside the configured capacity's burst window, every refusal to be 400 ProvisionedThroughputExceededException with the 'The level of configured provisioned throughput for the table was exceeded...' message and one ThrottlingReasons entry {reason: TableWriteProvisionedThroughputExceeded, resource: <table ARN>}, and exactly the accepted keys to be readable on a consistent read.
3. Cause 1 (a single request billed above the rate): on a fresh 1-WCU PROVISIONED table, PutItem a ~372 KB item, then ExecuteTransaction a single PartiQL UPDATE against it. Expect the first transaction to COMMIT and report ConsumedCapacity CapacityUnits 744.0 (twice the rounded item size); only a subsequent transaction may be refused.
4. Cause 2: CreateTable BillingMode=PAY_PER_REQUEST with one GSI (HASH gpk, Projection ALL or INCLUDE) and one LSI (HASH pk, RANGE lsk), then poll DescribeTable every 2 s for TableStatus=ACTIVE with every GlobalSecondaryIndexes[].IndexStatus=ACTIVE — it must converge inside an ordinary client wait; then exercise DeleteItem/BatchWriteItem/PutItem/UpdateItem with ReturnConsumedCapacity=INDEXES and check the Table/GlobalSecondaryIndexes/LocalSecondaryIndexes arms.
5. Or replay the check ids in trace_ids; both causes must pass before closing.
