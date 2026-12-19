Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not dynamodb-scan-filter-count-paging-and-segments
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].l.L[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].n.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].ns
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].s.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Related: 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# dynamodb: Scan enumerates items in an order other than AWS's, changing which rows a page contains (4 causes)

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Four net-new wire causes with one root cause: the order in which Scan walks a table's items is not the order AWS walks it in. AWS returns items in storage order — ascending order of the internal hash of the partition key, which is neither the key's lexical nor its numeric order — and the emulator returns them in an order derived from the key value itself. On an unfiltered Scan this shows up as a permuted Items list; on a Limit-ed Scan it changes WHICH rows land on the page. There are 4 causes to close.

Shared AWS reference: recorded behavior only — Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810) models Scan output as Items : ItemList with Count/ScannedCount (Integer, default 0) and LastEvaluatedKey : Key, and states no ordering, but the recordings pin a specific, repeatable sequence for each staged table, and AWS's Scan contract is that a page is the next contiguous run of that same storage order (with LastEvaluatedKey/ExclusiveStartKey resuming it).

Shared why: every client that pages a Scan with Limit/ExclusiveStartKey, or that asserts on a scan snapshot, depends on this order. Because the emulator's order differs, a Limit-ed page returns rows AWS would have put on a LATER page (cause 4), so a paging sweep sees rows in a different sequence, de-duplication and resume-token logic exercised against the emulator is never exercised against AWS's real ordering, and a fixed-order assertion fails even though the full table content is identical.

Shared fix: the item enumeration order of a table in the service's state (the key ordering the Scan handler iterates), not the filter evaluation or the projection — the filtering itself is correct in every cause, only the sequence is not.

Related, but not covering these: 20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md names the same enumeration-order fault; the replay reports all four clusters below as unowned, so they are filed here.

Cause 1 of 4: an unfiltered Scan over NUMBER partition keys returns the rows in a different sequence.
  AWS: Items[0..] for the staged 10-key table run pk.N = 8, 3, 2, 255, 150, ... , 99.
  Emulator: 150, 2, 3, 8, 99, ... , 255 — i.e. the rows sorted by the numeric value of pk, not by its stored hash order.
  Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (cluster also covers #task#5).

Cause 2 of 4: the same for STRING partition keys.
  AWS: Items[1..] run pk.S = pluto, earth, mars, ... , mercury, jupiter, saturn.
  Emulator: earth, pluto, mercury, ... , mars, saturn, jupiter — a different permutation of the same 10 rows.
  Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (cluster also covers #task#5).

Cause 3 of 4: a filtered Scan returns the two matching items in the opposite order.
  AWS: Items[0] is the pk='b' row (s='hi', n='-3') and Items[1] the pk='a' row (s='hello', n='7', with its l and ns attributes).
  Emulator: the same two rows with the slots swapped, so every leaf under Items[0]/Items[1] is reported mismatched and the second row's ns member reads as missing at the index AWS put it.
  Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

Cause 4 of 4: a filtered, Limit-ed Scan page contains different rows, not merely the same rows reordered.
  AWS: the page holds the r3 and r0 rows.
  Emulator: the page holds r4 and r1 — rows AWS puts further along the same scan.
  (The ConsumedCapacity 1.0 vs 0.5 reported in the same cluster is the separate capacity under-count filed as "dynamodb: Scan under-reports ConsumedCapacity for table and index reads".)
  Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. All four clusters are Scan, HTTP 200 vs 200.

Cause 1 (dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4, cluster size 2):
  $.Items[0].pk.N: expected '8', got '150'
  $.Items[1].pk.N: expected '3', got '2'
  $.Items[2].pk.N: expected '2', got '3'
  $.Items[3].pk.N: expected '255', got '8'
  $.Items[4].pk.N: expected '150', got '99'
  $.Items[9].pk.N: expected '99', got '255'

Cause 2 (dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4, cluster size 2):
  $.Items[1].pk.S: expected 'pluto', got 'earth'
  $.Items[2].pk.S: expected 'earth', got 'pluto'
  $.Items[3].pk.S: expected 'mars', got 'mercury'
  $.Items[6].pk.S: expected 'mercury', got 'mars'
  $.Items[7].pk.S: expected 'jupiter', got 'saturn'
  $.Items[9].pk.S: expected 'saturn', got 'jupiter'

Cause 3 (dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6):
  $.Items[0].pk.S: expected 'b', got 'a'; $.Items[0].s.S: expected 'hi', got 'hello'; $.Items[0].n.N: expected '-3', got '7'; $.Items[0].l.L[0]/[1]: extra
  $.Items[1].pk.S: expected 'a', got 'b'; $.Items[1].s.S: expected 'hello', got 'hi'; $.Items[1].l.L[0]/[1]: missing; $.Items[1].ns: missing (expected {'NS': ['1','2']})

Cause 4 (dynamodb-scan-filter-count-paging-and-segments#task#11):
  $.Items[0]: missing (expected {'pk': {'S': 'r3'}, 'score': {'N': '1'}, 'state': {'S': 'open'}, 'label': {'S': 'L3'}}, got the r4 row)
  $.Items[1]: extra (expected the r0 row, got the r1 row)
  $.ConsumedCapacity.CapacityUnits: expected 1.0, got 0.5 (separate capacity cause, filed separately)

Model evidence: smithy_query operation Scan -> output Items : ItemList, Count : Integer (default 0), ScannedCount : Integer (default 0), LastEvaluatedKey : Key; paginated {inputToken ExclusiveStartKey, outputToken LastEvaluatedKey, items Items, pageSize Limit}. The model states no ordering, so the recorded sequence is the requirement.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|Scan|status=200->200 whose detail names $.Items[*].pk.
3. Representative: fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, step task#4 — create the table with a single NUMBER partition key, put the fixture's 10 items, Scan with no filter and compare the Items sequence (not the set) against the recording.
4. Repeat for dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (STRING keys), dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6 (two-row filtered scan, slots swapped), and dynamodb-scan-filter-count-paging-and-segments#task#11 (filtered Scan with Limit — the page must hold r3 and r0).
5. Verify the fix by replaying all four and confirming both the sequence AND, for step 4's last fixture, the page membership match.
