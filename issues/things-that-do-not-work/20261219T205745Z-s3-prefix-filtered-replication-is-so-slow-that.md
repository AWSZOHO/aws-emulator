Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# s3: prefix-filtered replication is so slow that the two-round priority check exhausts its budget before it can prove no stray copy

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Cause 1 of 1: replication of a single small object under a prefix-filtered rule takes long enough that the check's time budget is gone before the absence window it needs can be held.

AWS: with two replication rules whose prefix filters select disjoint keys, each object is copied only to its own rule's destination, and swapping the rules' Priority values changes nothing. Recorded behaviour: both rounds (priorities 1/2 and 2/1) complete inside the check's budget, with per-round copy latency small enough that a 3x-latency absence window (floor 10s) still fits — the check only needs the measured latency plus a 10s window and 45s of headroom.

Emulator: the copies do land, but by the time the check reaches the absence window it has only 45s of its budget left and cannot hold even the 10s minimum window, so it aborts. The emulator's replication/bucket/role setup path consumes essentially the whole budget for two rounds of two 20-byte objects.

Why: a client cannot distinguish "replication is correct" from "replication is unusably slow": any consumer that polls for a replica within a reasonable window sees nothing, and the property that a key never appears in the other rule's destination cannot be established at all.

Fix: the S3 replication engine's copy scheduling/latency (and whatever in the replication-configuration + role-usability path dominates the elapsed time), so a small object replicates within a latency comparable to the recorded one.

Traces: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

## Evidence
Expected: after each round's copies land, the check holds an absence window of max(10s, 3x measured copy latency) with at least 45s of budget to spare, and ends with east holding exactly ['east/first.txt','east/second.txt'] and west ['west/first.txt','west/second.txt'].
Actual: AssertionError: "45s left cannot hold the 10s absence window" raised at check line 203 from line 265 — the measured latency and the setup had already consumed the budget down to 45s, below the window plus the 45s headroom the check requires.

## Steps to Reproduce
1. Create three versioned buckets (source, east, west) and a replication role.
2. PutBucketReplication with rules east-feed (Filter prefix east/, Priority 1) and west-feed (Filter prefix west/, Priority 2), then write east/first.txt and west/first.txt and measure how long each replica takes to appear.
3. Swap the priorities and repeat: the elapsed time leaves under the window+headroom the absence assertion needs.
