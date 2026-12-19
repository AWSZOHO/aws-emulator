Issue-Source: issue-fixer-residual
Issue-Trace: dynamodb-index-and-table-scan-consumed-capacity
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-index-and-table-scan-consumed-capacity dynamodb-index-query-and-scan-answers-and-capacity-over-large-items dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Related: 20261216T234538Z-dynamodb-consumedcapacity-totals-are-computed-from-the-wrong.md
Issue-Related: 20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810

# dynamodb: the bytes a read page is billed over still differ from the recorded ones, after the rounding rule was fixed

## Operation
Scan

## Description
This is the RESIDUE of `20261216T234538Z-dynamodb-consumedcapacity-totals-are-computed-from-the-wrong.md`
(now under `issues/things-that-now-work/`). That issue's named defect — the capacity figure
was built by rounding EACH evaluated row up to its own 4 KB read unit and summing those
roundings, so `Scan` and the PartiQL `SELECT` disagreed with `Query` about the cost of the
same page — is fixed: every reader now takes ONE rounding over the summed size of what the
source held for the rows it evaluated, halved for an eventually consistent read, billed on
the arm of the source that served the read, with each item a local-index read fetched from
the parent table charged per item on the table's arm.

What remains is a different cause, which the capacity ROUNDING cannot reach: for several
recorded pages the emulator's own byte total for the page is up to one whole 4 KB unit
HIGHER than the total AWS billed, while `Count`, `ScannedCount` and `Items` match. So either
the stored item size this service meters (`crate::state::item_size` /
`Table::metered_item_size`, built from the Developer Guide's "Item sizes and formats") is
larger than the size AWS bills these items at, or the recorded pages evaluated a different
set of rows (see the related enumeration-order issue, whose own evidence shows the same
PartiQL step billing `CapacityUnits 5.0` against AWS's `4.0` with `Table.CapacityUnits 4.0`
against `3.0` — one row too many).

Evidence gathered by replaying the fixtures with the reported figure replaced in turn by the
row count, by `ceil(bytes/4096)` and by `ceil(bytes/4096) - 1`, over the item bytes and over
the index-entry bytes, halved and unhalved:

  * `dynamodb-index-and-table-scan-consumed-capacity#task#10` (Scan of the KEYS_ONLY local
    index) and `#task#12` (Scan of the ALL-projected global index) match the recording only
    when the page's byte total is rounded DOWN, i.e. our total is one started unit past the
    boundary AWS billed. The index entries the emulator builds for `#task#10` are far too
    small to reach the recorded figure at all, so the bytes AWS billed that walk over are
    item-scale.
  * `dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13` / `#task#14`
    match none of the eight combinations above: no rounding of either byte total reproduces
    the recorded pair 4.0 / 2.0.
  * The `ExecuteStatement` steps of
    `dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12` and
    `dynamodb-partiql-local-index-reads-fetching-unprojected-attributes#task#11` are the same
    shape: the recorded figure is above anything the emulator's bytes for that page round to.

## Steps to Reproduce
1. Clone this branch and boot the emulator built from it.
2. `replay_wire_corpus()` and read the clusters whose detail names
   `$.ConsumedCapacity.CapacityUnits` for `Scan` and `ExecuteStatement`.
3. Representative: fixture `dynamodb-index-and-table-scan-consumed-capacity`, step `task#10`
   — stage the table and its local index, `Scan` the index with
   `ReturnConsumedCapacity=INDEXES`, and compare the figure against the summed
   `Table::metered_item_size` of the rows the page evaluated.
4. Fix the SIZE a row is billed at (or the rows the page evaluates), not the rounding: the
   rounding is pinned by
   `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/read_capacity_aggregation.rs`.
