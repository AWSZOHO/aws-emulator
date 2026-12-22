Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# s3: the two-rule prefix-filtered replication scenario cannot be completed — the pre-window phase consumes the whole replay budget, so per-prefix routing is never confirmed

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Cause 1 of 1: the replication check that proves two prefix-filtered rules each copy only their own keys (whatever their Priority) never gets to its stray-absence window — by the time the first round's copies have completed, too little of the replay budget is left to hold the window, and the check aborts with "45s left cannot hold the 10s absence window".

AWS: Smithy (com.amazonaws.s3) — ReplicationStatus is an enum over COMPLETE, COMPLETED, PENDING, FAILED, REPLICA. AWS documents (replication-add-config) that each rule's Filter.Prefix selects the keys that rule replicates and Priority only breaks overlaps, so a key under east/ reaches the east destination with ReplicationStatus REPLICA, the source object reads COMPLETED, and the key never appears in the other rule's destination — swapping the two rules' Priority values changes none of this.

Emulator: the scenario's first round (create three versioned buckets, make the copier role usable, PutBucketReplication, put one key per prefix and wait for each to read COMPLETED on the source and appear as REPLICA in its destination) consumes enough of the 60s replay budget that ctx.time_left() is 45s at the stray check, below the 55s the absence window requires, and the check raises before any stray-destination read is taken. The second round (priorities swapped) and the final per-destination key-set assertions are never reached.

Why: the per-prefix routing guarantee a client relies on — a key under one rule's prefix is never also copied to the other rule's destination, and Priority does not change routing — is never confirmed on the emulator; a wrong-destination copy that lags the right one would go unnoticed, and nothing establishes that each destination ends with exactly its own two keys.

Fix: the S3 replication engine's time-to-COMPLETED path and the bucket/role setup the scenario walks before it (PutBucketReplication and the object-replication state in the S3 service crate); the replication routing itself must be observable within a replay budget comparable to the recording's. Note for the fixer: the check's own guard reserves 45s of its budget, so confirm the end-to-end wall time of the setup-plus-first-round phase rather than only the routing logic.

Traces: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority (verdict: mismatch, AssertionError "45s left cannot hold the 10s absence window" raised from _never_in_other). No open issue carries this check: 20261129T100000Z-s3-two-putbucketreplication-refusal-sentences-are-not-aws-wording.md covers only refusal wording and 20261217T035410Z-s3-9-net-new-causes-unvalidated-bucket-policy.md covers configuration validation.

## Evidence
Expected (AWS): with rules east-feed (Filter.Prefix east/) and west-feed (Filter.Prefix west/), each written key reads ReplicationStatus COMPLETED on the source, appears as REPLICA in its own destination with identical bytes, and stays absent from the other destination for the whole absence window; after both rounds east holds exactly ['east/first.txt','east/second.txt'] and west exactly ['west/first.txt','west/second.txt'].
Actual (emulator): the check aborts with AssertionError "45s left cannot hold the 10s absence window" before any stray-destination read; the priority-swapped round and the final key-set assertions never run.

## Steps to Reproduce
1. Create three versioned buckets (source, east, west) and a replication role granting the copier access to all three.
2. PutBucketReplication on the source with rule east-feed (Priority 1, Filter.Prefix east/, Destination east) and west-feed (Priority 2, Filter.Prefix west/, Destination west); read it back and confirm the stored priorities.
3. Put east/first.txt and west/first.txt in the source and wait for each to read ReplicationStatus COMPLETED on the source and REPLICA in its own destination.
4. Watch the other destination for at least max(10s, 3x the measured copy latency) and confirm the key never appears there; then repeat with the two Priority values swapped.
5. On the emulator steps 1-3 consume the replay budget, so step 4 aborts on the remaining-time guard instead of taking any reading.
