Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected ec2__s3.storing-an-ami-already-in-the-bucket-rejected ec2__s3.store-image-task-writes-one-ami-object-carrying-its-metadata ec2__s3.stored-ami-object-is-compressed-below-its-written-snapshot-data ec2__s3.store-image-task-writes-ami-id-bin-object-with-ami-user-metadata ec2__s3.cancelled-image-export-leaves-nothing-under-its-prefix ec2__s3.export-from-a-route-table-that-does-not-exist-rejected ec2__s3.exported-route-table-object-lists-its-static-routes-and-echoes-the-filter ec2__s3.tgw-route-export-to-a-bucket-refusing-object-writes-rejected ec2__s3.import-snapshot-from-a-raw-object-reproduces-its-bytes
Issue-Key: ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected|_refusal#29|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Key: ec2__s3.storing-an-ami-already-in-the-bucket-rejected|_error#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2__s3.store-image-task-writes-one-ami-object-carrying-its-metadata|run#24|AssertionError|assert got == want, f"object metadata {got!r} does not carry the AMI's {want!r}"
Issue-Key: ec2__s3.stored-ami-object-is-compressed-below-its-written-snapshot-data|run#25|AssertionError|assert carried == expected, f"{kind} object metadata carries {carried!r}, expected {expected!r}"
Issue-Key: ec2|CreateStoreImageTask|InvalidRequest
Issue-Key: ec2__s3.cancelled-image-export-leaves-nothing-under-its-prefix|run#15|AssertionError|assert status == "active", f"the export left the active state before it wrote: {status!r}"
Issue-Key: ec2__s3.export-from-a-route-table-that-does-not-exist-rejected|_read_export#24|AssertionError|assert re.fullmatch(want, location), (
Issue-Key: ec2__s3.exported-route-table-object-lists-its-static-routes-and-echoes-the-filter|_read_export#19|AssertionError|assert re.fullmatch(want, location), (
Issue-Key: ec2__s3.tgw-route-export-to-a-bucket-refusing-object-writes-rejected|run#26|AssertionError|assert code == "InaccessibleStorageLocation" and msg.startswith(head) and msg.endswith(tail), (
Issue-Key: ec2__s3.import-snapshot-from-a-raw-object-reproduces-its-bytes|run#38|KeyError|assert final["DiskImageSize"] == float(len(disk)), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# ec2: 7 net-new causes in the S3-backed AMI store, image/route export and snapshot import tasks

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStoreImageTask

## Description
Seven independent defects in the EC2 task families that write to or read from S3. All seven are net-new under the `ec2__s3` heading; the open issue 20261216T234432Z-ebs-ec2-s3-5-net-new-causes-createstoreimagetask.md carries the `ebs__ec2__s3` pairing's CreateStoreImageTask causes and does not carry these replay keys.

Cause 1 of 7: CreateStoreImageTask accepts a repeat store of an AMI whose object is already in the bucket.
AWS: recorded behavior only — storing an AMI into a bucket that already holds its `<ami-id>.bin` object is refused (the task is not created and the bucket keeps exactly the one existing object). Smithy: CreateStoreImageTask input is `ImageId` + `Bucket`, both @required, and the operation models no errors, so the refusal is an EC2 query-protocol client error.
Emulator: returns HTTP 200 with `ObjectKey: <ami-id>.bin` for the second store.
Why: a caller can silently overwrite an archived AMI; the idempotency boundary of the archive is gone.
Fix: CreateStoreImageTask's handler — the pre-flight check that the AMI's object is not already present in the target bucket.
Traces: ec2__s3.second-store-of-an-ami-into-the-same-bucket-rejected, ec2__s3.storing-an-ami-already-in-the-bucket-rejected.

Cause 2 of 7: the stored AMI object carries no AMI user metadata.
AWS: recorded behavior only — the `<ami-id>.bin` object written by a store-image task carries S3 user metadata `ami-name`, `ami-description` and `ami-owner-account` taken from the image and its owner; the values are the request's/state's AMI name, description and 12-digit owner account.
Emulator: HeadObject reports all three as absent (`{'ami-name': None, 'ami-description': None, 'ami-owner-account': None}`), for both the plain and the patterned-snapshot AMI.
Why: tooling that identifies an archived AMI from the object alone (the documented way to inventory an S3 AMI archive) has nothing to read.
Fix: the store-image task's object writer — set the three user-metadata headers from the image record.
Traces: ec2__s3.store-image-task-writes-one-ami-object-carrying-its-metadata, ec2__s3.stored-ami-object-is-compressed-below-its-written-snapshot-data.

Cause 3 of 7: CreateStoreImageTask refuses a valid bucket name as containing invalid characters.
AWS: recorded behavior only — a store into an existing, normally named bucket is accepted and returns `ObjectKey: <ami-id>.bin`. `InvalidRequest` with `The S3 bucket name contains invalid characters.` is AWS's refusal for a name that is actually malformed, not for a valid one.
Emulator: answers `InvalidRequest` / `The S3 bucket name contains invalid characters.` for a bucket the same run created and can write to.
Why: the whole store-image path is unreachable for the affected bucket names, and the error misdirects the caller to the bucket name.
Fix: CreateStoreImageTask's bucket-name validation.
Traces: ec2__s3.store-image-task-writes-ami-id-bin-object-with-ami-user-metadata.

Cause 4 of 7: an export-image task reports `completed` before it has written anything.
AWS: recorded behavior only — DescribeExportImageTasks reports an in-flight export as `active` until its object is written under the task's S3 prefix; only then does it move to `completed`, and a cancelled task leaves nothing under its prefix.
Emulator: the task is already `completed` on the first read, before any object exists, so the cancel path can never be exercised.
Why: a caller that polls for `completed` and then reads the exported object finds nothing, and CancelExportTask has no window to act in.
Fix: the export-image task state machine (its progression and the write it is supposed to gate on).
Traces: ec2__s3.cancelled-image-export-leaves-nothing-under-its-prefix.

Cause 5 of 7: an exported transit-gateway route table object is keyed without the account id and region.
AWS: recorded behavior only — ExportTransitGatewayRoutes writes to `s3://<bucket>/VPCTransitGateway/TransitGatewayRouteTables/<account>_<region>_<route-table-id>_<timestamp>.json` and returns that URI as `S3Location`. Fixed parts: the `VPCTransitGateway/TransitGatewayRouteTables/` prefix, the `_` separators and the `.json` suffix; variable parts: the caller's account id, the endpoint's region, the route table id and the export timestamp.
Emulator: returns `s3://<bucket>/VPCTransitGateway/TransitGatewayRouteTables/<route-table-id>_<timestamp>.json` — the account id and region segments are missing.
Why: exports from several accounts/regions into one bucket collide, and any consumer that parses the key for account/region gets the route-table id instead.
Fix: ExportTransitGatewayRoutes' object-key construction.
Traces: ec2__s3.export-from-a-route-table-that-does-not-exist-rejected, ec2__s3.exported-route-table-object-lists-its-static-routes-and-echoes-the-filter.

Cause 6 of 7: an export into a bucket that refuses object writes is refused with the wrong code and sentence.
AWS: recorded behavior only — ExportTransitGatewayRoutes into a bucket whose policy denies the write is refused with code `InaccessibleStorageLocation`, and the refused export leaves no object behind.
Emulator: answers `InvalidRequest` with `Error accessing resource in S3. Check permissions, naming, and ensure the bucket is within the same region as the API endpoint. Bucket: <bucket>, Key: <key>.` — wrong code and a message AWS uses for a different condition.
Why: a caller branching on `InaccessibleStorageLocation` to re-grant the bucket policy never matches.
Fix: ExportTransitGatewayRoutes' S3 write error mapping.
Traces: ec2__s3.tgw-route-export-to-a-bucket-refusing-object-writes-rejected.

Cause 7 of 7: an import-snapshot task's description omits DiskImageSize.
AWS: recorded behavior only — DescribeImportSnapshotTasks reports `SnapshotTaskDetail.DiskImageSize` as the byte size of the imported raw object (a double), alongside the resulting snapshot id.
Emulator: the member is absent from the response (`KeyError: 'DiskImageSize'`).
Why: a client that verifies the import consumed the whole object, or sizes the resulting volume from it, has no value to read.
Fix: the ImportSnapshot task's state and the DescribeImportSnapshotTasks serializer.
Traces: ec2__s3.import-snapshot-from-a-raw-object-reproduces-its-bytes.

## Evidence
Cause 1 — `AssertionError: the call was expected to be refused but was accepted: {'ObjectKey': 'ami-...bin', ... 'HTTPStatusCode': 200 ...}` (twice).
Cause 2 — `AssertionError: object metadata {'ami-name': None, 'ami-description': None, 'ami-owner-account': None} does not carry the AMI's {'ami-name': <name>, 'ami-description': <desc>, 'ami-owner-account': '<12 digits>'}`.
Cause 3 — `ClientError: An error occurred (InvalidRequest) when calling the CreateStoreImageTask operation: The S3 bucket name contains invalid characters.`
Cause 4 — `AssertionError: the export left the active state before it wrote: 'completed'`.
Cause 5 — `AssertionError: S3Location 's3://<bucket>/VPCTransitGateway/TransitGatewayRouteTables/tgw-rtb-..._<stamp>.json' is not s3://<bucket>/VPCTransitGateway/TransitGatewayRouteTables/<account>_<region>_<route table id>_<timestamp>.json` (twice).
Cause 6 — `AssertionError: export into the write-refusing bucket answered ('InvalidRequest', 'Error accessing resource in S3. Check permissions, naming, and ensure the bucket is within the same region as the API endpoint. Bucket: <bucket>, Key: <key>.')`, expected code `InaccessibleStorageLocation`.
Cause 7 — `KeyError: 'DiskImageSize'` on the final DescribeImportSnapshotTasks detail.
(Bucket names, AMI ids, route-table ids and timestamps above are per-run; the key SHAPE, codes and messages are the requirement.)

## Steps to Reproduce
1. Register an AMI, CreateStoreImageTask into a bucket, wait for the object, then call CreateStoreImageTask again with the same ImageId and Bucket — cause 1.
2. HeadObject the resulting `<ami-id>.bin` and read its Metadata — cause 2; for some bucket names the first CreateStoreImageTask itself is refused — cause 3.
3. ExportImage to an S3 prefix and poll DescribeExportImageTasks before any object exists — cause 4.
4. ExportTransitGatewayRoutes for a transit-gateway route table and read the returned S3Location — cause 5; repeat against a bucket whose policy denies s3:PutObject — cause 6.
5. ImportSnapshot from a raw object, poll DescribeImportSnapshotTasks and read SnapshotTaskDetail.DiskImageSize — cause 7.
