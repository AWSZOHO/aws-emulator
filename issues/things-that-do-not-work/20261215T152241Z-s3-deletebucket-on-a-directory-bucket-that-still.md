Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.directory-bucket-delete-rejected-while-access-point-attached s3.directory-bucket-delete-with-access-point-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.directory-bucket-delete-rejected-while-access-point-attached|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: s3.directory-bucket-delete-with-access-point-rejected|_refused#16|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: f639c1c7e9cdee69828e396867706878a68cef13

# s3: DeleteBucket on a directory bucket that still has an access point attached succeeds (HTTP 204) instead of being refused with BucketHasAccessPointsAttached

> _Note: this issue was identified against the code base at commit `f639c1c7e9cdee69828e396867706878a68cef13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
Cause 1 of 1: DeleteBucket does not check for attached access points on a directory bucket, so a bucket AWS protects is destroyed.

AWS: recorded behavior only for the error itself — the S3 Smithy model declares no errors for DeleteBucket (DeleteBucket: input {Bucket @httpLabel @required, ExpectedBucketOwner}, output Unit, errors [], http DELETE /{Bucket} code 204), so the refusal is not modelled and comes from the recorded responses and from the documented rule (https://docs.aws.amazon.com/AmazonS3/latest/userguide/directory-bucket-delete.html, https://docs.aws.amazon.com/AmazonS3/latest/userguide/access-points-directory-buckets-delete.html): a directory bucket that still carries an S3 access point cannot be deleted. The recorded response is HTTP 400 with error Code 'BucketHasAccessPointsAttached' and Message 'Bucket has access points attached and cannot be deleted.' — the whole message is fixed text for this error class; it carries no value from the request or from state (no bucket name, no access-point name, no count). After the refusal the bucket is still there: HeadBucket answers 200 and ListDirectoryBuckets still names it. Once the access point is deleted (GetAccessPoint answers NoSuchAccessPoint), the identical DeleteBucket succeeds and HeadBucket then answers 404.

Emulator: DeleteBucket succeeds while the access point is attached. It answers HTTP 204 with an empty body (ResponseMetadata HTTPStatusCode 204, no Error member), i.e. the bucket is deleted. Both checks created the directory bucket (CreateBucket with CreateBucketConfiguration Location {Type AvailabilityZone} / Bucket {Type Directory, DataRedundancy SingleAvailabilityZone}), created an access point over it with s3control CreateAccessPoint and confirmed GetAccessPoint reads back Bucket == that directory bucket, then called DeleteBucket and got a 204 where a 400 was required. No error code and no message are produced at all.

Why: a client that relies on this guard loses the bucket. AWS's contract is that the access point keeps the bucket alive, so teardown order (delete access points first, then the bucket) is enforced by the service; against the emulator the bucket vanishes while an access point still references it, leaving a dangling access point that points at a bucket that no longer exists, and any caller that treats the refusal as 'there are still access points to clean up' never sees it. A negative-path test suite cannot distinguish 'protected' from 'deleted'.

Fix: the DeleteBucket handler's pre-delete validation in the s3 service — before removing a directory bucket it must consult the access-point state s3control CreateAccessPoint writes for that bucket and, when any access point is still bound to it, refuse with HTTP 400 / Code BucketHasAccessPointsAttached / Message 'Bucket has access points attached and cannot be deleted.' and leave the bucket (and its presence in ListDirectoryBuckets and HeadBucket) untouched. The related open issue 20261129T083755Z-s3-directory-bucket-unsupported-feature-refusals-createsession-encryption.md covers other directory-bucket refusals but not this one, and 20261022T213144Z-s3control-access-points-directory-bucket-listing-job-object.md covers s3control-side access-point gaps, not the DeleteBucket guard.

Traces: s3.directory-bucket-delete-rejected-while-access-point-attached (asserts code/message/HTTP 400 and then HeadBucket 200), s3.directory-bucket-delete-with-access-point-rejected (asserts code/message and that ListDirectoryBuckets still names the bucket).

## Evidence
Both failures are [mismatch] under '### s3':

1) s3.directory-bucket-delete-rejected-while-access-point-attached, line 121 in run:
   code, message, status = _refusal(lambda: s3.delete_bucket(Bucket=bucket))
   AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 204, ...}}
   Expected (asserted by the check): (code, message) == ('BucketHasAccessPointsAttached', 'Bucket has access points attached and cannot be deleted.') and status == 400.

2) s3.directory-bucket-delete-with-access-point-rejected, line 124 in run:
   got = _refused(lambda: bucket_ops.delete_bucket(Bucket=bucket))
   AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 204, ...}}
   Expected: code == 'BucketHasAccessPointsAttached' and message == 'Bucket has access points attached and cannot be deleted.', then HeadBucket 200 and the bucket still in ListDirectoryBuckets.

Expected vs actual:
  expected: HTTP 400, Code 'BucketHasAccessPointsAttached', Message 'Bucket has access points attached and cannot be deleted.', bucket retained
  actual:   HTTP 204, no error, bucket deleted

Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): DeleteBucket errors [] — the refusal is unmodelled, so the status/code/message above come from the recorded behavior the checks assert.

## Steps to Reproduce
1. CreateBucket a directory bucket: Bucket='<name>--<az-id>--x-s3', CreateBucketConfiguration={'Location': {'Type': 'AvailabilityZone', 'Name': '<az-id>'}, 'Bucket': {'Type': 'Directory', 'DataRedundancy': 'SingleAvailabilityZone'}} (us-west-2 zones: usw2-az1 / usw2-az3 / usw2-az4).
2. s3control CreateAccessPoint(AccountId=<account>, Name='<name>--<az-id>--xa-s3', Bucket=<the directory bucket>); confirm GetAccessPoint returns Bucket == that bucket.
3. Confirm the bucket is empty (ListObjectsV2 KeyCount == 0).
4. Call DeleteBucket(Bucket=<the directory bucket>).
   Expected: HTTP 400, Code 'BucketHasAccessPointsAttached', Message 'Bucket has access points attached and cannot be deleted.'; HeadBucket then answers 200 and ListDirectoryBuckets still names the bucket.
   Actual: HTTP 204, the bucket is gone.
5. Delete the access point, wait until GetAccessPoint answers NoSuchAccessPoint, then DeleteBucket again — this call is the one that must succeed, after which HeadBucket answers 404.
