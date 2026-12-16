Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-total-segments-4096-pins-number-partition-keys
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Count
Issue-Key: dynamodb|Scan|2xx->2xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].id.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].status.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].timestamp.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].workflowId.S
Issue-Related: 20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dynamodb: parallel Scan segments partition the table wrongly, losing and duplicating items (3 causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Three net-new wire causes with one root cause: the emulator does not implement the Segment/TotalSegments partitioning contract. Items are assigned to segments by a rule other than AWS's partition-key hash, so a given segment returns items AWS would not place there (and omits the ones it would). There are 3 causes to close.

Cause 1 of 3: a high TotalSegments Scan over number partition keys returns an empty segment.
  AWS: recorded behavior only for the exact assignment function - the Smithy model constrains Scan.TotalSegments to range 1..1000000 and Scan.Segment to 0..999999, and the contract is that the union of all segments is the whole table, each item appearing in exactly one segment. The recording shows the probed segment owning one item.
  Emulator: answers that segment with Count 0, ScannedCount 0 and no Items at all, while AWS returns Count 1 / ScannedCount 1 with the pk=N item.
  Why: a client that fans a parallel Scan out over segments silently loses rows - the missing item is in no other segment either, so a full parallel sweep returns an incomplete table.
  Fix: the Scan handler's segment-assignment function (the hash of the partition key modulo TotalSegments), in the Scan handler's item enumeration.
  Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (cluster also covers task#8 and task#9).

Cause 2 of 3: a two-segment parallel Scan returns nothing for segment 0.
  AWS: recorded behavior only - segment 0 of this 3-item table owns two items (Count 2, ScannedCount 2).
  Emulator: Count 0, ScannedCount 0, no Items.
  Why: as cause 1 - half of a two-way parallel sweep returns nothing.
  Fix: as cause 1.
  Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 3 of 3: the sibling segment returns the whole table instead of its share.
  AWS: recorded behavior only - segment 1 of the same Scan owns exactly one item (Count 1, ScannedCount 1).
  Emulator: returns all three items with Count 3 / ScannedCount 3, i.e. it ignores Segment entirely and treats every segment as a full table scan.
  Why: a parallel sweep both loses items (cause 2) and processes others N times - any workload that de-duplicates by segment, or that bills/counts per segment, is wrong.
  Fix: as cause 1 - Segment must select a disjoint subset, not be ignored.
  Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6, Scan, 200 vs 200; cluster size 3):
  $.Count: expected 1, got 0
  $.ScannedCount: expected 1, got 0
  $.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)

Cause 2 (dynamodb-trajwf-parallel-scan-segment-contract#task#6, Scan, 200 vs 200):
  $.Count: expected 2, got 0
  $.ScannedCount: expected 2, got 0
  $.Items[0]: missing (expected the wf-alpha/web-003 item); $.Items[1]: missing (expected the wf-alpha/web-001 item)

Cause 3 (dynamodb-trajwf-parallel-scan-segment-contract#task#7, Scan, 200 vs 200):
  $.Count: expected 1, got 3
  $.ScannedCount: expected 1, got 3
  $.Items[0].id.S: expected 'web-002', got 'web-001'; $.Items[1] and $.Items[2] reported extra (web-003 and web-002)

Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810): Scan input members TotalSegments : ScanTotalSegments @range(min 1, max 1000000) and Segment : ScanSegment @range(min 0, max 999999); output Count/ScannedCount default 0.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|Scan|status=200->200 whose detail names $.Count/$.ScannedCount.
3. Representative: fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys, step task#6 - stage the table and issue the Scan with the fixture's TotalSegments/Segment pair; compare Count, ScannedCount and Items.
4. Then replay dynamodb-trajwf-parallel-scan-segment-contract#task#6 and #task#7 and check the two segments partition the 3-item table into 2 + 1 with no item appearing twice.
