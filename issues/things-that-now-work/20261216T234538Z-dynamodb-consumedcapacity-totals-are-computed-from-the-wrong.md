Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-index-and-table-scan-consumed-capacity
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-index-and-table-scan-consumed-capacity dynamodb-index-query-and-scan-answers-and-capacity-over-large-items dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions dynamodb-partiql-local-index-reads-fetching-unprojected-attributes dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits
Issue-Related: 20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dynamodb: ConsumedCapacity totals are computed from the wrong read accounting on tables and indexes (8 causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Eight net-new wire causes sharing one root cause: the read-capacity accounting the emulator reports in ConsumedCapacity does not follow AWS's rule (4 KB per read capacity unit over the sum of the item sizes actually read, halved for eventually-consistent reads, and charged against the index actually read). The emulator's number is wrong in both directions and the table/index sub-totals inherit the same error. There are 8 causes to close.

Cause 1 of 8: Scan of a local secondary index over-bills.
  AWS: Smithy models ConsumedCapacity{CapacityUnits: ConsumedCapacityUnits (double), Table: Capacity, LocalSecondaryIndexes/GlobalSecondaryIndexes: SecondaryIndexesCapacityMap} and documents CapacityUnits as 'the total number of capacity units consumed by the operation'; the recording shows 4.0 for this LSI scan.
  Emulator: reports 5.0 both at $.ConsumedCapacity.CapacityUnits and at the per-index entry.
  Why: a client that budgets or throttles on the reported units over-charges itself by 25% for an LSI scan.
  Fix: the Scan handler's capacity accounting (item-byte accumulation and the 4 KB rounding), and the per-index roll-up that mirrors it.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#10 (cluster also covers task#11).

Cause 2 of 8: Scan of a global secondary index over-bills by more than a factor of two.
  AWS: as cause 1; the recording shows 4.0.
  Emulator: 9.0 at CapacityUnits and at $.ConsumedCapacity.GlobalSecondaryIndexes.<indexName>.CapacityUnits.
  Why: a GSI scan appears to cost more than twice what AWS charges, so capacity-driven back-pressure fires spuriously.
  Fix: as cause 1, for the GSI read path (projection-aware item sizing).
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#12.

Cause 3 of 8: base-table Scan over-bills by one unit.
  AWS: as cause 1; the recording shows 8.0.
  Emulator: 9.0 at CapacityUnits and $.ConsumedCapacity.Table.CapacityUnits.
  Why: the off-by-one shows the rounding boundary is applied per item rather than over the summed bytes.
  Fix: as cause 1 - round once over the total bytes read, not once per item.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#13.

Cause 4 of 8: Scan of an INCLUDE-projected LSI over large items under-bills.
  AWS: as cause 1; the recording shows 4.0.
  Emulator: 3.0.
  Why: under-reporting hides real consumption from a client that meters it.
  Fix: as cause 1 - the projected attribute set must determine the billed item size.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13.

Cause 5 of 8: Scan of a KEYS_ONLY GSI over large items over-bills.
  AWS: as cause 1; the recording shows 2.0.
  Emulator: 3.0.
  Why: as cause 2.
  Fix: as cause 4.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14.

Cause 6 of 8: PartiQL ExecuteStatement under-bills a table read.
  AWS: as cause 1 (ExecuteStatementOutput.ConsumedCapacity is the same shape); the recording shows 2.5, i.e. the half-unit of an eventually-consistent read.
  Emulator: 1.5 at both CapacityUnits and Table.CapacityUnits.
  Why: PartiQL reads are metered differently from the equivalent Scan/Query, so a client cannot compare them.
  Fix: the ExecuteStatement handler must share the Scan/Query capacity accounting rather than its own.
  Traces: dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12 (cluster also covers dynamodb-partiql-local-index-reads-fetching-unprojected-attributes#task#9).

Cause 7 of 8: a PartiQL read that fetches unprojected attributes from an LSI doubles the bill.
  AWS: as cause 6; the recording shows 4.0.
  Emulator: 8.0 - exactly twice, i.e. the index read and the base-table fetch are each billed in full.
  Why: the most expensive LSI access pattern is reported at double its AWS cost.
  Fix: the unprojected-attribute fetch path's capacity accounting in the ExecuteStatement handler.
  Traces: dynamodb-partiql-local-index-reads-fetching-unprojected-attributes#task#11.

Cause 8 of 8: a paged Scan resumed from an ExclusiveStartKey under-bills.
  AWS: as cause 1; the recording shows 4.0.
  Emulator: 3.0.
  Why: the capacity a client sums across a paging loop does not match AWS's, so a loop tuned against AWS mis-paces itself here.
  Fix: as cause 1, on the resumed-page path.
  Traces: dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#8 (cluster also covers task#9).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. All eight clusters are status 200 vs 200 - only the capacity numbers diverge.

  dynamodb-index-and-table-scan-consumed-capacity#task#10: $.ConsumedCapacity.CapacityUnits expected 4.0, got 5.0; $.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits expected 4.0, got 5.0
  dynamodb-index-and-table-scan-consumed-capacity#task#12: CapacityUnits and GlobalSecondaryIndexes.by-g-all.CapacityUnits expected 4.0, got 9.0
  dynamodb-index-and-table-scan-consumed-capacity#task#13: CapacityUnits and Table.CapacityUnits expected 8.0, got 9.0
  dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13: CapacityUnits and LocalSecondaryIndexes.by-n-inc.CapacityUnits expected 4.0, got 3.0
  dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14: CapacityUnits and GlobalSecondaryIndexes.by-g-keys.CapacityUnits expected 2.0, got 3.0
  dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12: CapacityUnits and Table.CapacityUnits expected 2.5, got 1.5
  dynamodb-partiql-local-index-reads-fetching-unprojected-attributes#task#11: CapacityUnits expected 4.0, got 8.0
  dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#8: CapacityUnits expected 4.0, got 3.0

Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810): ConsumedCapacity{TableName, CapacityUnits: double, ReadCapacityUnits, WriteCapacityUnits, Table: Capacity, LocalSecondaryIndexes: SecondaryIndexesCapacityMap, GlobalSecondaryIndexes: SecondaryIndexesCapacityMap}; returned by Scan, Query, ExecuteStatement.

## Resolution

The accounting defect this issue names is fixed: every reader that answers a page of rows —
`Scan`, `Query` and the PartiQL `SELECT` whose plan is one of the two — now takes ONE
rounding over the summed size of what the source held for the rows it evaluated (a read
capacity unit per started 4 KB, never fewer than one, halved for an eventually consistent
read), billed on the arm of the source that served the read, with each item a local-index
read fetched from the parent table charged per item on the table's arm. The per-row charge
helpers the three readers used are gone, so the readers can no longer drift. The rule is
pinned by `tests/all/read_capacity_aggregation.rs` in the DynamoDB service crate.

Cause 7 is DECLINED as filed: the recording quoted in
`20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md` shows AWS itself
billing both arms of a fetching local-index read (index 1.0 plus table 3.0 over three rows),
so charging the index walk and each fetched item is the rule rather than a double bill.

STILL OPEN, filed as its own issue
(`20261219T030000Z-dynamodb-read-capacity-page-bytes-differ-from-the-recorded-totals.md`):
for several of the recorded pages the emulator's own byte total is up to one whole 4 KB unit
higher than the total AWS billed, with `Count`, `ScannedCount` and `Items` matching — a
difference in the SIZE a row is billed at (or in the rows the page evaluates), which no
rounding rule can reach. The recorded figures of causes 1-6 and 8 are therefore not
reproduced yet.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters whose detail names $.ConsumedCapacity.CapacityUnits.
3. Representative: fixture dynamodb-index-and-table-scan-consumed-capacity, step task#10 - stage the table and its LSI, then Scan the index with ReturnConsumedCapacity=INDEXES and compare CapacityUnits plus the per-index entry against the recording.
4. Repeat for each fixture#step in trace_ids.
