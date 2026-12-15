Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 0db50414e9711dc96558eaa14222e88633ea8f63

# s3: cross-bucket replication of a prefix-filtered key does not complete promptly — the per-key replication waits consume the check's clock, so the two-round prefix/priority check reaches no verdict

> _Note: this issue was identified against the code base at commit `0db50414e9711dc96558eaa14222e88633ea8f63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Cause 1 of 1: a replication configuration whose two rules select disjoint prefixes does not land copies promptly enough for the routing to be graded — the per-key waits for ReplicationStatus to reach COMPLETED on the source and for the replica to appear in the destination eat the check's whole clock, leaving under the margin the absence window needs, so the check ends with no verdict on either the routing or the priority-swap round. Failing check: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

AWS: Smithy (s3) models PutBucketReplication/GetBucketReplication with per-rule ID, Status, Priority, Filter.Prefix, DeleteMarkerReplication and Destination.Bucket, and models ReplicationStatus as an enum with values COMPLETE, PENDING, FAILED, REPLICA, COMPLETED — HeadObject on the source object reports COMPLETED once the copy is done and HeadObject on the replica reports REPLICA. AWS's documented behavior (https://docs.aws.amazon.com/AmazonS3/latest/userguide/replication-add-config.html) is that each PUT matching exactly one rule's prefix filter is copied byte-identically to that rule's destination bucket and to no other, whatever the rules' relative Priority values, and that replication of a small object completes in seconds. The exact latency is recorded behavior only; the recording shows each key completing fast enough that three times the measured latency still fits inside the check's budget.

Emulator: the configuration round-trips (the stored Priority values read back correctly), but the replication effect does not land within a usable time: by the time the per-key waits (HeadObject ReplicationStatus on the source, then the replica's appearance and REPLICA status in the destination) return, the check has only ~45 s of its budget left and aborts with 'AssertionError: 45s left cannot hold the 10s absence window' raised from _never_in_other. No assertion about where each key landed, about the replica bytes, or about the second (priority-swapped) round is ever reached.

Why: a client that enables prefix-scoped replication cannot rely on the copy ever showing up in a bounded time, and cannot distinguish 'routed to the right destination' from 'not yet replicated anywhere' — a reader of the destination bucket sees a key that is simply missing. It also makes the safety half of the contract (a key must NEVER appear in the other rule's destination) unverifiable, so a mis-routed copy would go unnoticed.

Fix: the s3 replication engine behind PutBucketReplication — the component that evaluates each rule's Filter.Prefix on write, copies the object to that rule's Destination.Bucket, and maintains ReplicationStatus (COMPLETED on the source object, REPLICA on the copy) — and the promptness of that pipeline relative to a normal client wait.

A separate open issue, 20261129T100000Z-s3-two-putbucketreplication-refusal-sentences-are-not-aws-wording.md, covers PutBucketReplication REFUSAL wording and does not cover this replication-effect cause.

Traces: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

## Evidence
Expected (AWS): after PutBucketReplication on a versioned source with rules {ID 'east-feed', Filter.Prefix 'east/', Destination <east bucket>} and {ID 'west-feed', Filter.Prefix 'west/', Destination <west bucket>}, a PutObject at key 'east/<round>.txt' reaches HeadObject(source).ReplicationStatus == 'COMPLETED' within seconds, appears in the east bucket with ReplicationStatus 'REPLICA' and byte-identical body, and never appears in the west bucket (and symmetrically for 'west/'); swapping the two rules' Priority values changes none of that.

Actual (emulator): GetBucketReplication reports the stored priorities correctly, but the replication waits exhaust the check's budget and it aborts — the suite reports '[mismatch] s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority / AssertionError: 45s left cannot hold the 10s absence window' (raised at _never_in_other after _copied_home returned). Consequently the destination listings are never asserted: the final expectation that the east bucket holds exactly ['east/first.txt','east/second.txt'] and the west bucket exactly ['west/first.txt','west/second.txt'] is never evaluated.

## Steps to Reproduce
1. Create three versioning-enabled buckets (source, east, west) and an IAM role S3 can assume to replicate from the source into both destinations.
2. PutBucketReplication on the source with two Enabled rules: 'east-feed' (Priority 1, Filter.Prefix 'east/', DeleteMarkerReplication Disabled, Destination.Bucket arn:aws:s3:::<east>) and 'west-feed' (Priority 2, Filter.Prefix 'west/', Destination.Bucket arn:aws:s3:::<west>); confirm GetBucketReplication returns those priorities.
3. PutObject 'east/first.txt' and 'west/first.txt' into the source.
4. Poll HeadObject on each source key until ReplicationStatus is 'COMPLETED', then poll the matching destination bucket until the key is readable with ReplicationStatus 'REPLICA' and identical bytes. AWS completes this in seconds; on the emulator these waits consume the check's remaining budget.
5. For a window of three times the measured latency, assert each key is absent from the OTHER destination (ListObjectsV2 and HeadObject).
6. Repeat steps 2-5 with the two rules' Priority values swapped, then assert the east bucket holds exactly ['east/first.txt','east/second.txt'] and the west bucket exactly ['west/first.txt','west/second.txt']. On the emulator the run aborts in step 5 with '45s left cannot hold the 10s absence window'.
