Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not dynamodb-scan-filter-count-paging-and-segments dynamodb-partiql-select-local-index-consistency-projection-and-paging
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].l.L[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].n.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].ns
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].s.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.Items[*].name.S
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.Items[*].score.N
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.Items[*].sk.S
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.Items[*].extra.S
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.LastEvaluatedKey.score
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.LastEvaluatedKey.sk.S
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dynamodb: Scan and PartiQL SELECT return items in insertion order instead of AWS's key order (8 causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: causes 5-8 are FIXED and causes 1-4 are DECLINED. The four PartiQL causes were a
> different defect from the four Scan ones, despite the shared headline: a `SELECT` over a secondary
> index enumerated the base TABLE's key order instead of the index's own key order, reported a
> `LastEvaluatedKey` carrying only the table's primary key, and read (and charged for) every entry of
> the partition it addressed even where the clause bounded the index's sort key. All three are now
> served by the rule the `Scan` and the `Query` of the same index already follow —
> `src/ops/execute_statement.rs` places the rows by `crate::state::IndexItemKey` before the page is
> cut, reports where it stopped through `crate::state::evaluated_key`, and bounds the plan to the
> range the clause states on the source's sort key (`src/state/partiql/key_range.rs`) — and are read
> by `tests/all/partiql_select_index_order_and_key_range.rs`. Causes 1-4 ask again for WHERE a given
> partition key lands in the key space (which POSITION of the served sequence it takes, which page a
> filtered or `Limit`-cut walk puts it on, and the 4 KB rounding over the bytes THAT page held), and
> that placement is the output of the service's internal hash function over the partition key — a
> function published nowhere and derivable from neither the request, the model nor the stored state.
> It has now been re-filed and declined five times on these same fixtures; the fourth resolution,
> `issues/things-that-now-work/20261204T135837Z-dynamodb-scan-serves-items-in-the-wrong-order.md`,
> records 456 candidate placements (19 hash families over four serializations of a key value and six
> digest orderings) scored against the positions these two ordering fixtures pin, and the one before
> it 1380, with not one reproducing even the six pinned positions of either. What a paging or
> parallel-scan client CAN hold the service to is implemented in `src/ops/scan.rs` (the key-space walk
> ordered by `partition_hash`, with `Segmentation::owns` dividing that space into one contiguous block
> per segment, applied before `Limit`, the filter and the projection) and pinned by
> `tests/all/scan_parallel_paging_contract.rs`, `tests/all/scan_unfiltered_walk_order.rs` and their
> siblings. A later sweep that re-files the Scan steps should read this paragraph and close the
> re-file instead of re-deriving it._

## Operation
Scan

## Description
Eight net-new wire causes, all of them the same defect seen through different read paths: the emulator enumerates a table's (or index's) items in the order they were written, whereas AWS enumerates a partition-keyed collection in the internal hash order of the partition key. Every ordered read surface is affected (Scan unfiltered, Scan with a filter, PartiQL SELECT over an LSI) and the order leaks into the pagination token as well. There are 8 causes to close.

Cause 1 of 8: Scan over a table whose partition key is of type N.
  AWS: recorded behavior only - the Smithy model (Scan -> ScanOutput.Items : ItemList) places no ordering trait on Items, but the recording shows AWS returning a partition-key-hash order that is neither ascending numeric nor insertion order.
  Emulator: returns the items in ascending/insertion sequence; at Items[0] the recording has the hash-ordered first key where the emulator serves its own first-written key, and the whole list is permuted (6 of 10 positions differ).
  Why: a client that pages a Scan, or that asserts on the first page of an unfiltered Scan, sees a different item set per page than against AWS; two implementations of the same pagination loop no longer agree on which items landed on which page.
  Fix: the Scan handler's item enumeration order in the table's state/storage iterator - items must be yielded in the partition-key hash order AWS uses, not in write order.
  Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (cluster also covers task#5).

Cause 2 of 8: the same defect for a partition key of type S.
  AWS: recorded behavior only - the recorded Scan response orders the string partition keys by their internal hash, not lexicographically and not by write order.
  Emulator: serves them in write order, permuting 6 of 10 positions.
  Why: as cause 1, for the far more common string-keyed table.
  Fix: same enumeration order, in the Scan handler/state iterator.
  Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (cluster also covers task#5).

Cause 3 of 8: Scan with a FilterExpression (size/IN/BETWEEN/contains/attribute_type/NOT).
  AWS: recorded behavior only - filtering preserves the underlying hash enumeration order, so the surviving items keep their relative table order.
  Emulator: emits the surviving items in the reverse relative order (Items[0] and Items[1] are swapped, including their nested L and NS members).
  Why: the filter is evaluated correctly but the result list is ordered wrongly, so a client reading Items[0] of a filtered Scan gets a different item than AWS would return.
  Fix: the Scan handler's post-filter result assembly must not reorder the surviving items.
  Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

Cause 4 of 8: Scan with a filter plus Limit paging.
  AWS: recorded behavior only - the page is the hash-ordered prefix of the filtered set.
  Emulator: serves a different pair of items for the same page (the recorded Items[0]/Items[1] are absent from, and two other items present in, the emulator's page), and reports ConsumedCapacity.CapacityUnits 1.5 where AWS reports 1.0.
  Why: a filtered paged Scan visits a different subset of the table, so a client that walks all pages can see an item twice or not at all.
  Fix: the Scan handler's paging over the filtered enumeration (ordering first, then the Limit cut).
  Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

Cause 5 of 8: PartiQL SELECT over a local secondary index - projected result order.
  AWS: recorded behavior only - ExecuteStatement -> ExecuteStatementOutput.Items carries no ordering trait, and the recording shows the LSI's own sort order.
  Emulator: returns the three items rotated by one position, so every Items[i].sk/score/name triple differs from the recording.
  Why: a client reading the first row of a PartiQL SELECT gets the wrong row.
  Fix: the ExecuteStatement SELECT planner's index enumeration order.
  Traces: dynamodb-partiql-select-local-index-consistency-projection-and-paging#task#7.

Cause 6 of 8: the same SELECT with a consistent read.
  AWS: recorded behavior only - same index order as cause 5.
  Emulator: the two returned rows are swapped (Items[0]/Items[1] sk and score exchanged).
  Why: as cause 5, on the ConsistentRead path.
  Fix: as cause 5.
  Traces: dynamodb-partiql-select-local-index-consistency-projection-and-paging#task#8.

Cause 7 of 8: the same SELECT fetching an attribute not projected into the LSI.
  AWS: recorded behavior only.
  Emulator: rows swapped again (sk and extra exchanged) and the fetch is also mis-billed - ConsumedCapacity.CapacityUnits 5.0 vs AWS's 4.0 and ConsumedCapacity.Table.CapacityUnits 4.0 vs AWS's 3.0.
  Why: a client cannot correlate a row with its index position, and over-reports its own capacity use.
  Fix: as cause 5, plus the unprojected-attribute fetch's capacity accounting.
  Traces: dynamodb-partiql-select-local-index-consistency-projection-and-paging#task#9.

Cause 8 of 8: the ordering defect corrupts the PartiQL paging token.
  AWS: recorded behavior only - the LastEvaluatedKey of a paged LSI SELECT names the full index key, i.e. both the index sort attribute (score) and the table key attribute (sk).
  Emulator: the rows are rotated (Items[0..2].sk all differ) and LastEvaluatedKey omits the index sort attribute entirely ($.LastEvaluatedKey.score missing) while LastEvaluatedKey.sk names the wrong item.
  Why: the resume token is incomplete, so a client that feeds it back either restarts from the wrong item or is refused - PartiQL paging over an LSI cannot be driven to completion.
  Fix: the ExecuteStatement paging code that derives LastEvaluatedKey - it must carry every component of the index key of the last returned item.
  Traces: dynamodb-partiql-select-local-index-consistency-projection-and-paging#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4, Scan, 200 vs 200):
  $.Items[0].pk.N: expected '8', got '150'
  $.Items[1].pk.N: expected '3', got '2'
  $.Items[2].pk.N: expected '2', got '3'
  $.Items[3].pk.N: expected '255', got '8'
  $.Items[4].pk.N: expected '150', got '99'
  $.Items[9].pk.N: expected '99', got '255'

Cause 2 (dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4, Scan, 200 vs 200):
  $.Items[1].pk.S: expected 'pluto', got 'earth'
  $.Items[2].pk.S: expected 'earth', got 'pluto'
  $.Items[3].pk.S: expected 'mars', got 'mercury'
  $.Items[6].pk.S: expected 'mercury', got 'mars'
  $.Items[7].pk.S: expected 'jupiter', got 'saturn'
  $.Items[9].pk.S: expected 'saturn', got 'jupiter'

Cause 3 (dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6, Scan, 200 vs 200):
  $.Items[0].pk.S: expected 'b', got 'a'; $.Items[1].pk.S: expected 'a', got 'b'
  $.Items[0].n.N: expected '-3', got '7'; $.Items[1].n.N: expected '7', got '-3'
  $.Items[1].l.L[0]/[1] and $.Items[1].ns reported missing, the same members reported extra on Items[0]

Cause 4 (dynamodb-scan-filter-count-paging-and-segments#task#11, Scan, 200 vs 200):
  $.Items[0]: expected {'pk':{'S':'r3'},'score':{'N':'1'},'state':{'S':'open'},'label':{'S':'L3'}}, got the r4 item
  $.Items[1]: expected the r0 item, got the r1 item
  $.ConsumedCapacity.CapacityUnits: expected 1.0, got 1.5

Cause 5 (dynamodb-partiql-select-local-index-consistency-projection-and-paging#task#7, ExecuteStatement, 200 vs 200):
  $.Items[0].sk.S expected 'b' got 'a'; $.Items[1].sk.S expected 'c' got 'b'; $.Items[2].sk.S expected 'a' got 'c' (score/name follow the same rotation)

Cause 6 (same fixture #task#8): $.Items[0].sk.S expected 'c' got 'a'; $.Items[1].sk.S expected 'a' got 'c'; score likewise

Cause 7 (same fixture #task#9): $.Items[0].sk.S expected 'c' got 'a'; $.Items[0].extra.S expected 'ec' got 'ea'; $.ConsumedCapacity.CapacityUnits expected 4.0 got 5.0; $.ConsumedCapacity.Table.CapacityUnits expected 3.0 got 4.0

Cause 8 (same fixture #task#11): $.Items[0..2].sk.S rotated; $.LastEvaluatedKey.score: missing (expected {'N': '30'}, got None); $.LastEvaluatedKey.sk.S expected 'a' got 'c'

Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810): Scan -> ScanOutput{Items: ItemList, LastEvaluatedKey: Key}; ExecuteStatement -> ExecuteStatementOutput{Items: ItemList, LastEvaluatedKey: Key}. No ordering trait is modeled, so the ordering requirement is taken from the recordings; LastEvaluatedKey being a full Key map is modeled.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|Scan|status=200->200 and service=dynamodb|ExecuteStatement|status=200->200.
3. Representative: fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, step task#4 - create the 10-item N-keyed table the fixture stages and issue the unfiltered Scan; compare $.Items[*].pk.N position by position with the recorded response.
4. Repeat for each fixture#step in trace_ids; for dynamodb-partiql-select-local-index-consistency-projection-and-paging#task#11 additionally check that LastEvaluatedKey carries both score and sk.
