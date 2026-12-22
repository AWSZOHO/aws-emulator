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
Issue-Related: 20261219T221849Z-dynamodb-scan-enumerates-items-in-an-order-other.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4c8bd76a8aae71cb9993e997b70c7f7eb3b90815

# Parallel Scan segments do not partition the table

> _Note: this issue was identified against the code base at commit `4c8bd76a8aae71cb9993e997b70c7f7eb3b90815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 3 CAUSES (3 wire divergence clusters sharing one root fault). All 3 must be closed before submitting. None of them is stub-blocked or OWNED in the wire replay report.

Shared fault: a parallel Scan (Segment + TotalSegments) does not assign items to segments the way AWS does, so an item that AWS returns from segment S is returned from a different segment by the emulator. Every one of these steps answers HTTP 200; the divergence is in Items/Count/ScannedCount.

Cause 1 of 3: with a large TotalSegments (4096) and numeric partition keys, the segment AWS pins an item to comes back EMPTY from the emulator.
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): Scan input Segment -> ScanSegment @range 0..999999, TotalSegments -> ScanTotalSegments @range 1..1000000; Segment doc — "For a parallel Scan request, Segment identifies an individual segment to be scanned by an application worker. Segment IDs are zero-based... The value for Segment must be greater than or equal to 0, and less than the value provided for TotalSegments." The partitioning itself is recorded behavior: AWS assigns each item to EXACTLY ONE segment by a deterministic function of its partition key, so for a given table and TotalSegments the scan of one segment returns a fixed, repeatable subset, and the union over all segments is the whole table with no duplicates. The recording shows the item with partition key N '300300' being returned by the queried segment with Count 1 / ScannedCount 1.
Emulator: the same Scan answers 200 with Count 0, ScannedCount 0 and no Items — the item is assigned to some other segment. Replay diff: `$.Count: value_mismatch (expected 1, got 0)`, `$.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)`, `$.ScannedCount: value_mismatch (expected 1, got 0)`.
Why: a client that shards a scan across workers by Segment reads a different partitioning than AWS's. A worker that checkpoints on (Segment, LastEvaluatedKey) and resumes, or a job that validates per-segment counts, sees rows move between segments; any worker-local invariant ("segment 3 owns these keys") is false. Combined with Cause 3 the same item is observed in more than one segment, so a per-segment aggregation double-counts while another segment yields nothing.
Fix: the Scan handler's segment-assignment logic in the dynamodb service crate (the component that filters the enumerated items by Segment/TotalSegments) — the segment of an item must be a deterministic function of its partition key, stable across pages and independent of insertion order, with every item in exactly one segment and the union of all segments equal to the unsegmented scan.
Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (representative), same cluster #task#8 and #task#9.

Cause 2 of 3: with TotalSegments=2 the FIRST segment returns nothing where AWS returns its two items.
AWS: as Cause 1; the recording has segment 0 returning Count 2 / ScannedCount 2 with the two items it owns.
Emulator: 200 with Count 0, ScannedCount 0, no Items. Replay diff: `$.Count: value_mismatch (expected 2, got 0)`, `$.Items[0]: missing (...)`, `$.Items[1]: missing (...)`, `$.ScannedCount: value_mismatch (expected 2, got 0)`.
Why / Fix: as Cause 1.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 3 of 3: the complementary segment of the same scan returns the WHOLE table instead of its own share, so items are duplicated across segments.
AWS: as Cause 1 — each item is in exactly one segment, so this segment returns Count 1 / ScannedCount 1 (its single owned item).
Emulator: 200 with Count 3 / ScannedCount 3 — all three table items, i.e. the Segment filter is not applied at all for this segment. Replay diff: `$.Count: value_mismatch (expected 1, got 3)` plus two `extra` Items and the wrong item in position 0.
Why / Fix: as Cause 1. Taken with Cause 2 the emulator funnels every item into one segment, so a parallel scan returns each row N times for one worker and nothing for the others, and a client that merges worker outputs gets duplicates and a total ScannedCount of TotalSegments x table size.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

Related but NOT covering these: open issue 20261219T221849Z-dynamodb-scan-enumerates-items-in-an-order-other.md concerns the ORDER in which Scan enumerates items within one unsegmented scan and carries none of these fixture/step keys; the fault here is which segment owns an item, which must hold whatever the enumeration order is.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 11368/11606 steps passed (97.9%), bootstrap_signal false, emulator_up true, 39 divergence clusters, all dynamodb. The three clusters below carry stub_path "" and owned_by [].

Cluster 1 (index 30) fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys step task#6, operation Scan, expected status 200, actual 200:
  $.Count: value_mismatch (expected 1, got 0)
  $.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)
  $.ScannedCount: value_mismatch (expected 1, got 0)
  Also affected: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#8, #task#9.

Cluster 2 (index 33) fixture dynamodb-trajwf-parallel-scan-segment-contract step task#6, expected 200, actual 200:
  $.Count: value_mismatch (expected 2, got 0)
  $.Items[0]: missing (expected {'workflowId': {'S': 'wf-alpha'}, 'id': {'S': 'web-003'}, 'status': {'S': 'completed'}, 'timestamp': {'S': '2024-01-15T12:45:00Z'}}, got None)
  $.Items[1]: missing (expected {'workflowId': {'S': 'wf-alpha'}, 'id': {'S': 'web-001'}, ...}, got None)
  $.ScannedCount: value_mismatch (expected 2, got 0)

Cluster 3 (index 34) fixture dynamodb-trajwf-parallel-scan-segment-contract step task#7, expected 200, actual 200:
  $.Count: value_mismatch (expected 1, got 3)
  $.Items[0].workflowId.S: value_mismatch (expected 'wf-beta', got 'wf-alpha'); $.Items[0].id.S: (expected 'web-002', got 'web-001'); $.Items[0].status.S: (expected 'processing', got 'completed')
  $.Items[1]: extra (expected None, got the wf-alpha/web-003 item); $.Items[2]: extra (expected None, got the wf-beta/web-002 item)
  $.ScannedCount: value_mismatch (expected 1, got 3)
The two clusters together show segment 0 of a TotalSegments=2 scan returning nothing and segment 1 returning all three items of the table.

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan.Segment -> ScanSegment @range 0..999999, Scan.TotalSegments -> ScanTotalSegments @range 1..1000000, Scan paginated by ExclusiveStartKey/LastEvaluatedKey. The item ids, workflow ids, key values and table names in the recordings are per-run values; the requirement is the partitioning property (exactly one segment per item, deterministic in the partition key).

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator and replay simparity-wire-aws-v1; the three fixtures named in Traces reproduce it.
2. Manually (Cause 2/3): CreateTable keyed (workflowId HASH, id RANGE) PAY_PER_REQUEST, wait ACTIVE, and put three items: (wf-alpha, web-001), (wf-alpha, web-003), (wf-beta, web-002).
3. Scan(TableName=<t>, TotalSegments=2, Segment=0) and Scan(TableName=<t>, TotalSegments=2, Segment=1). Assert each item appears in EXACTLY ONE of the two results, that the two Counts sum to 3, and that neither segment returns the whole table. The emulator returns Count 0 for segment 0 and Count 3 for segment 1.
4. Assert the assignment is stable: repeat both scans and assert each segment returns the same key set as before.
5. Manually (Cause 1): on a table with a numeric partition key, write the item pk={'N':'300300'}, then Scan with TotalSegments=4096 over the segment that owns it (sweep all segments if needed) and assert exactly one segment returns Count 1/ScannedCount 1 with that item, and that the union over all 4096 segments is the whole table with no duplicates.
6. Regression guard: an unsegmented Scan of the same table must still return every item exactly once with the same Count/ScannedCount as the union of the segmented scans, and paging a segment with LastEvaluatedKey/ExclusiveStartKey must stay inside that segment.
