Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority|_never_in_other#14|AssertionError|raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 26d8f306ef15a8a490d5047bf973c0f8ebf5657a

# s3: the two-rule replication prefix-routing check never reaches its stray-copy absence window — replication set-up consumes the check's whole time budget

> _Note: this issue was identified against the code base at commit `26d8f306ef15a8a490d5047bf973c0f8ebf5657a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketReplication

## Description
Cause 1 of 1: the S3 replication path is answered so slowly that a client that configures two prefix-filtered replication rules, writes one object under each prefix and then watches for a stray copy cannot complete that sequence inside a normal client timeout.

AWS: a bucket with two Enabled replication rules whose Filter.Prefix values are disjoint (here `east/` and `west/`, each with its own Destination.Bucket and DeleteMarkerReplication Disabled) copies each newly written object only into the destination its own prefix rule names, and Priority only breaks ties between OVERLAPPING filters, so swapping the two Priority values changes nothing. Smithy: PutBucketReplication, PUT /{Bucket}?replication, required member ReplicationConfiguration (httpPayload), HTTP 200 and no modeled errors; GetBucketReplication returns the stored Rules with their Priority values; HeadObject on the source reports ReplicationStatus COMPLETED once the copy is done and the replica reports ReplicationStatus REPLICA. Reference: https://docs.aws.amazon.com/AmazonS3/latest/userguide/replication-add-config.html. The latency of the copy itself is not a modeled requirement — recorded behavior only — but the whole configure/write/observe round must complete promptly enough that a client can observe both the copy AND the continued absence of a stray copy.

Emulator: the check gets a correct first-round result (PutBucketReplication is accepted, GetBucketReplication returns the expected priorities, both objects reach ReplicationStatus COMPLETED on the source and land byte-identical as REPLICA in the destination their prefix names, in under ~3.3 s of measured copy latency), and then dies before it can assert the absence of a stray copy: `AssertionError: 45s left cannot hold the 10s absence window`, raised from `_never_in_other`. That is, by the time the first of the two priority rounds had finished, the emulator had already spent all but 45 s of the check's wall-clock budget, even though the copies themselves were fast. Hypothesis: the time is spent in the steps that precede the copies — CreateBucket + PutBucketVersioning + PutBucketTagging for three buckets, CreateRole/PutRolePolicy, and in particular `_role_usable`, which retries sts:AssumeRole plus a GetBucketVersioning probe with the assumed credentials (up to 10 attempts with 1→8 s backoff, i.e. ~60 s) while the emulator answers AccessDenied/InvalidClientTokenId for the freshly created role. Nothing in the replay output pins which of those calls is slow; what it does establish is that the emulator cannot serve this sequence inside the budget.

Why: a client that configures prefix-scoped replication and then verifies the routing — exactly what the AWS replication documentation tells it to do — never gets to the verification step. Negative verification ("the object was NOT also copied to the other destination") is impossible against this emulator, so a routing bug that sends a second, lagging copy to the wrong destination would go unnoticed, and any real client that creates a replication role and immediately uses it pays tens of seconds of unexplained latency per bucket.

Fix: the S3 replication engine and the identity path it depends on — the freshly created role must become assumable and usable without a multi-tens-of-seconds propagation delay, and the per-bucket set-up calls (CreateBucket/PutBucketVersioning/PutBucketTagging) must answer promptly, so the configure→write→observe round fits in a client-sized budget. Related but distinct open issues, neither of which covers this: 20261128T022809Z-s3-bucket-policy-and-replication-documents-are-stored.md (documents stored without validation / not returned verbatim) and 20261129T100000Z-s3-two-putbucketreplication-refusal-sentences-are-not-aws-wording.md (refusal wording).

Traces: s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority.

## Evidence
Expected (AWS): the check completes both priority rounds. Round 1 (east Priority 1 / west Priority 2) and round 2 (east Priority 2 / west Priority 1) each: PutBucketReplication accepted; GetBucketReplication returns {"east-feed": <east priority>, "west-feed": <west priority>}; `east/<round>.txt` and `west/<round>.txt` each reach ReplicationStatus COMPLETED on the source, appear as ReplicationStatus REPLICA with identical bytes in the destination their prefix names, and stay absent from the other destination for at least max(10 s, 3x the measured copy latency). Final listings: east == ["east/first.txt", "east/second.txt"], west == ["west/first.txt", "west/second.txt"].

Actual (emulator): round 1's copies succeed, then the check aborts in `_never_in_other` with
  File "check_s3_replication_prefix_rules_route_each_object_by_its_filter_whatever_the_priority.py", line 265, in run
    _never_in_other(ctx, s3, {key: other for key, (_, other, _, _) in written.items()}, latency)
  File "check_s3_replication_prefix_rules_route_each_object_by_its_filter_whatever_the_priority.py", line 203, in _never_in_other
    raise AssertionError(f"{left:.0f}s left cannot hold the {window:.0f}s absence window")
  AssertionError: 45s left cannot hold the 10s absence window
The 10 s window means max(10.0, 3.0 * latency) == 10.0, i.e. the measured copy latency was under ~3.3 s — the copies were fast; the budget had already been spent before them. Round 2 and the final destination listings are never exercised.

## Steps to Reproduce
1. Create three versioning-enabled buckets in the check's region: a source and two destinations (east, west).
2. Create an IAM role trusted by s3.amazonaws.com (and by the account root, so it can be probed) granting GetReplicationConfiguration/ListBucket/GetBucketVersioning on the source, GetObjectVersionForReplication/GetObjectVersionAcl/GetObjectVersionTagging on source/*, and ReplicateObject/ReplicateDelete/ReplicateTags on both destinations/*.
3. Wait until the role is usable: sts:AssumeRole and then s3:GetBucketVersioning on the source with the assumed credentials. Time this loop — this is where the budget appears to go.
4. PutBucketReplication on the source with two Enabled rules: ID east-feed, Filter.Prefix "east/", Destination east, Priority 1; ID west-feed, Filter.Prefix "west/", Destination west, Priority 2. GetBucketReplication and confirm the priorities round-trip.
5. PutObject "east/first.txt" and "west/first.txt" on the source; poll HeadObject on the source until ReplicationStatus is COMPLETED, then HeadObject/GetObject in the named destination and confirm REPLICA plus identical bytes.
6. Then poll both wrong destinations for at least max(10 s, 3x the measured copy latency) and confirm each key never appears there. Observe that less than that window of the check's budget remains.
7. Repeat steps 4-6 with the two Priority values swapped and assert each destination ends up holding exactly its own two keys.
