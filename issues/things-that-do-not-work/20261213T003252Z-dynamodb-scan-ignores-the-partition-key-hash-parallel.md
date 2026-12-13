Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-total-segments-4096-pins-number-partition-keys
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Count
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].id.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].status.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].timestamp.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].workflowId.S
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8d346f3e037a1112cf587079710956b498a9f7ba

# dynamodb Scan ignores the partition-key hash: parallel-scan segments and unfiltered item order both wrong

> _Note: this issue was identified against the code base at commit `8d346f3e037a1112cf587079710956b498a9f7ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
This bundle carries 5 causes, all in dynamodb Scan, and all rooted in the same defect: the emulator does not place or iterate a table's items by a hash of their partition key. AWS derives both the segment an item belongs to (Segment/TotalSegments) and the order an unfiltered Scan returns items in from that hash; the emulator instead serves items in its own storage/insertion order and splits segments by some other rule, so a parallel Scan both drops items from one segment and duplicates the whole table into another. All five causes must be closed before this issue is submitted.

Cause 1 of 5: a high-TotalSegments parallel Scan returns an empty segment that AWS fills.
AWS: Smithy: Scan.Segment (ScanSegment, range 0..999999) "identifies an individual segment to be scanned by an application worker... Segment IDs are zero-based"; Scan.TotalSegments (ScanTotalSegments, range 1..1000000). AWS assigns every item of the table to exactly ONE segment by hashing its partition key, so for any TotalSegments the union of all segments is the whole table and each item appears in exactly one of them. For a table whose items are numeric partition keys, scanning the segment that owns a given key returns that key with Count = ScannedCount = 1.
Emulator: that same Scan returns 200 with Count 0, ScannedCount 0 and no Items — the item that AWS reports in this segment is reported in none, because segment membership is not computed from the partition-key hash.
Why: a client doing a parallel scan (the documented way to read a large table with N workers) silently loses rows. Nothing errors; the worker just sees an empty segment, so aggregate counts and copies come out short, which is worse than a failure because it looks like success.
Fix: the Scan handler's segment partitioning — the item-to-segment assignment must be a hash of the item's partition key reduced modulo TotalSegments, applied before Limit/pagination.
Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (also task#8, task#9).

Cause 2 of 5: an unfiltered Scan of a table with NUMBER partition keys returns items in the wrong order.
AWS: recorded behavior only (the Smithy model constrains Scan.Items shape but not ordering). An unfiltered Scan returns items grouped by the partition-key hash, which is neither insertion order nor numeric/lexicographic order of the key, and the same table replayed returns the same stable sequence.
Emulator: the same unfiltered Scan returns the identical SET of items but in a different sequence — the recorded run shows the emulator ordering numeric partition keys ascending by value (2, 3, 8, 99, 150, 255 ...) where AWS interleaves them in hash order, so several Items[i].pk.N positions differ.
Why: a client that pages a Scan, or that asserts on Items[0] / the sequence it gets across pages, sees a different row at a given position than on AWS. Combined with Limit, the page boundary falls in a different place, so a paged scan reads a different subset per page.
Fix: the Scan handler's item iteration order (and the state layer's item ordering it reads), which must follow the partition-key hash rather than the key's natural or insertion order.
Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (also task#5).

Cause 3 of 5: an unfiltered Scan of a table with STRING partition keys returns items in the wrong order.
AWS: recorded behavior only, same rule as Cause 2 — the returned sequence is the partition-key hash order, stable across replays, and not the lexicographic or insertion order of the string key.
Emulator: the same unfiltered Scan returns the same items in a different sequence; the recorded run shows pairs of string keys transposed relative to AWS (the item AWS puts at Items[1] appears at Items[2] and vice versa, and likewise further down the list).
Why: identical to Cause 2 — position-sensitive and paged clients read different rows. Listing it separately from Cause 2 because it is exercised through the string-key path, which may hash through different code than the numeric one.
Fix: the Scan handler's item iteration order for string partition keys — the same hash-order rule, applied to the S attribute form of the key.
Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (also task#5).

Cause 4 of 5: Segment 0 of a two-segment parallel Scan comes back empty.
AWS: Smithy: Scan.Segment / Scan.TotalSegments as cited in Cause 1. With TotalSegments = 2, segment 0 returns the items whose partition-key hash falls in that half, with Count and ScannedCount equal to that number.
Emulator: segment 0 returns 200 with Count 0, ScannedCount 0 and no Items, omitting every item AWS reports for it.
Why: half the table is invisible to the worker that owns segment 0, so a parallel scan returns a strict subset of the table while reporting success.
Fix: the Scan handler's segment partitioning (same component as Cause 1): a segment must select the items whose partition-key hash maps to it, not an empty slice.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 5 of 5: Segment 1 of the same two-segment parallel Scan returns the ENTIRE table.
AWS: as above — segments are disjoint and each item belongs to exactly one, so segment 1 returns only its own share and Count/ScannedCount equal that share.
Emulator: segment 1 returns every item in the table (Count and ScannedCount equal to the full item count instead of the segment's share), including the items AWS places in segment 0, and consequently a different item at Items[0]. Taken with Cause 4 this means Segment/TotalSegments is effectively ignored and one segment serves the whole table.
Why: a client that fans out N workers and concatenates their results gets every row N-1 times over from one worker and nothing from the others — duplicated rows, wrong aggregates, and per-worker throughput assumptions broken.
Fix: the Scan handler's segment partitioning must actually filter by segment; the Segment/TotalSegments members must not be dropped on the way into the scan.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

None of the five is covered by an open issue: the open dynamodb issues on this corpus (20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped.md, 20261211T222119Z-dynamodb-request-validation-messages-wrong-error-template-wrong.md, 20261212T202040Z-dynamodb-4-net-new-causes-a-malformed-partiql.md, 20261209T164212Z-dynamodb-request-validation-wrong-refusal-precedence-wrong-error.md) are all about 400-level validation wording and precedence, and 20261208T185859Z-dynamodb-2-net-new-causes-the-transactgetitems-100.md is about item/attribute content, not Scan segment membership or Scan ordering.

## Evidence
Replay of trace set simparity-wire-aws-v1 (891 fixtures, 9143 steps). All five clusters are HTTP 200 vs HTTP 200 body mismatches — the status and error shape are right, the item set/order is not.

Cause 1 - dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (Scan, 200->200):
  $.Count: expected 1, got 0
  $.ScannedCount: expected 1, got 0
  $.Items[0]: expected the item whose partition key hashes to the requested segment ({'pk': {'N': '300300'}} in this recording), got None
  cluster also covers task#8, task#9 of the same fixture.

Cause 2 - dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (Scan, 200->200):
  $.Items[0].pk.N expected '8', got '150'; $.Items[1].pk.N expected '3', got '2'; $.Items[2].pk.N expected '2', got '3'; $.Items[3].pk.N expected '255', got '8'; $.Items[4].pk.N expected '150', got '99'; $.Items[9].pk.N expected '99', got '255'
  i.e. same items, emulator sequence is ascending-by-numeric-key, AWS sequence is hash order. Also task#5.

Cause 3 - dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (Scan, 200->200):
  $.Items[1].pk.S expected 'pluto', got 'earth'; $.Items[2].pk.S expected 'earth', got 'pluto'; $.Items[3].pk.S expected 'mars', got 'mercury'; $.Items[6].pk.S expected 'mercury', got 'mars'; $.Items[7].pk.S expected 'jupiter', got 'saturn'; $.Items[9].pk.S expected 'saturn', got 'jupiter'. Also task#5.

Cause 4 - dynamodb-trajwf-parallel-scan-segment-contract#task#6 (Scan, 200->200):
  $.Count: expected 2, got 0; $.ScannedCount: expected 2, got 0; $.Items[0] and $.Items[1]: expected the two items AWS places in this segment, got None.

Cause 5 - dynamodb-trajwf-parallel-scan-segment-contract#task#7 (Scan, 200->200):
  $.Count: expected 1, got 3; $.ScannedCount: expected 1, got 3; $.Items[0] members all differ (the emulator returns the item AWS put in segment 0); $.Items[1] and $.Items[2]: extra (expected None, got the remaining two table items).

Together, Causes 4 and 5 show the whole table served from a single segment: 0 items in segment 0 and all 3 in segment 1, against AWS's 2 and 1.

## Steps to Reproduce
1. git_clone() and boot the emulator built from this checkout.
2. replay_wire_corpus() and read the dynamodb Scan clusters.
3. Parallel-scan segment membership (Causes 1, 4, 5): create a table with a simple partition key, put several items, then Scan the table once per segment with TotalSegments = N and Segment = 0..N-1 (N = 2 in dynamodb-trajwf-parallel-scan-segment-contract, N = 4096 in dynamodb-scan-total-segments-4096-pins-number-partition-keys). Concatenate the per-segment Items. On AWS the segments are disjoint and their union is the whole table, with each segment's Count/ScannedCount equal to its share. On the emulator one segment returns Count 0 with no Items while another returns the entire table, so the union contains duplicates and omissions.
4. Unfiltered Scan ordering (Causes 2, 3): put a known set of items keyed by number (Cause 2) or by string (Cause 3), then Scan with no FilterExpression, no Segment and no Limit, twice. The emulator returns the correct item SET but orders it by the key's natural value instead of AWS's partition-key hash order, so Items[i] holds a different item than AWS at several positions.
5. Replay the fixtures named under Traces/trace_ids to confirm: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6, dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4, dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4, dynamodb-trajwf-parallel-scan-segment-contract#task#6 and #task#7.
