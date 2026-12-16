Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs__ec2.ec2-copy-of-completed-direct-snapshot-serves-written-block ebs__ec2.snapshot-of-never-written-volume-lists-no-blocks ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected ebs__ec2.resnapshot-of-volume-restored-from-direct-api-snapshot-serves-its-written-block ebs__ec2.start-snapshot-smaller-than-ec2-parent-rejected ebs__ec2.create-volume-from-uncompleted-direct-snapshot-rejected ebs__ec2.register-image-from-an-unsealed-direct-api-snapshot-rejected ebs__ec2.start-snapshot-reserved-aws-tag-prefix-rejected ebs__ec2.start-snapshot-tag-count-above-fifty-rejected ebs__ec2.start-snapshot-tags-without-ec2-create-tags-permission-rejected
Issue-Key: ebs|ListSnapshotBlocks|ResourceNotFoundException
Issue-Key: ebs|StartSnapshot|ResourceNotFoundException
Issue-Key: ebs__ec2.resnapshot-of-volume-restored-from-direct-api-snapshot-serves-its-written-block|_until#27|AssertionError|raise AssertionError(f"{what}: still {answer!r} after {cap_s:.0f}s")
Issue-Key: ebs__ec2.start-snapshot-smaller-than-ec2-parent-rejected|run#19|AssertionError|assert got == ("ValidationException", f"Volume size {smaller} is smaller than parent snapshot volume"), (
Issue-Key: ebs__ec2.create-volume-from-uncompleted-direct-snapshot-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ebs__ec2.register-image-from-an-unsealed-direct-api-snapshot-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, got a success: {out!r}")
Issue-Key: ebs__ec2.start-snapshot-reserved-aws-tag-prefix-rejected|run#16|AssertionError|raise AssertionError(f"StartSnapshot with an aws: tag key was accepted: {result.get('SnapshotId')!r}")
Issue-Key: ebs__ec2.start-snapshot-tag-count-above-fifty-rejected|run#16|AssertionError|assert got == ("ValidationException", "Too many tags specified."), f"StartSnapshot with 51 tags answered {got!r}"
Issue-Key: ebs__ec2.start-snapshot-tags-without-ec2-create-tags-permission-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected StartSnapshot to be refused, but it returned {result!r}")
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ebs__ec2: 6 net-new causes — EC2-created snapshots are invisible to the EBS direct API, open snapshots are accepted by CreateVolume/RegisterImage, and StartSnapshot skips the aws: tag-key, tag-count-message and ec2:CreateTags checks

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSnapshot

## Description
Six independent defects on the EBS-direct-API/EC2 boundary, all grounded in failing behavioral checks under the suite's `### ebs__ec2` heading.

Cause 1 of 6: a snapshot that EC2 created (CreateSnapshot / CopySnapshot) is not registered with the EBS direct API, so every direct-API read or lineage reference to it is refused as non-existent.
AWS: recorded behavior only (the Smithy model names no cross-service linkage). The recordings show EC2-created snapshots being fully usable through the direct API once DescribeSnapshots reports State 'completed': ListSnapshotBlocks serves their block listing (an empty Blocks list for a never-written volume's snapshot), and StartSnapshot accepts them as ParentSnapshotId. The 404 ResourceNotFoundException with message `The snapshot '<snapshot-id>' does not exist.` is AWS's answer for a snapshot id that does not exist at all — not for one DescribeSnapshots just described as completed.
Emulator: ListSnapshotBlocks and StartSnapshot(ParentSnapshotId=<EC2 snapshot>) both answer 404 ResourceNotFoundException `The snapshot 'snap-00000000000000090' does not exist.` for a snapshot EC2 reports as completed, and the direct-API listing of such a snapshot never becomes available. Only snapshots minted by StartSnapshot appear to be in the direct-API store. The id in the message is a value from the request; the fixed text is `The snapshot '` ... `' does not exist.`
Why: the whole snapshot lineage contract is broken for anything EC2 creates. A backup client cannot read a CreateSnapshot/CopySnapshot result through the direct API, cannot take a direct-API incremental on top of it, and cannot diff it — and it is told the snapshot does not exist, which a caller reasonably reads as "it was deleted" rather than "this plane cannot see it". It also masks Cause 1's sibling validations: the parent-size check below can never be reached for an EC2 parent.
Fix: the snapshot state shared between the EC2 snapshot handlers (CreateSnapshot, CopySnapshot, CreateRestoreImageTask) and the EBS direct-API handlers — a completed EC2 snapshot must be registered in the block store the direct API resolves against, with the blocks its source volume holds.
Traces: ebs__ec2.ec2-copy-of-completed-direct-snapshot-serves-written-block, ebs__ec2.snapshot-of-never-written-volume-lists-no-blocks, ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected, ebs__ec2.resnapshot-of-volume-restored-from-direct-api-snapshot-serves-its-written-block, ebs__ec2.start-snapshot-smaller-than-ec2-parent-rejected.

Cause 2 of 6: CreateVolume restores a volume from a direct-API snapshot that was never completed.
AWS: recorded behavior only for the message; the recording shows CreateVolume refusing a snapshot the direct API still holds open with code IncorrectState and message `Snapshot is in invalid state - <status>`, where the fixed text is `Snapshot is in invalid state - ` and <status> is the snapshot's current status from service state ('pending' for a started-but-not-completed snapshot), and leaving no volume behind. The identical request succeeds once CompleteSnapshot has sealed the snapshot.
Emulator: CreateVolume returns 200 with a volume in State 'creating' built from the still-open snapshot.
Why: a client gets a volume whose contents are undefined — the snapshot it was cut from is still being written — and the guard that tells it to wait for 'completed' never fires.
Fix: CreateVolume's snapshot-state precondition in the EC2 CreateVolume handler.
Traces: ebs__ec2.create-volume-from-uncompleted-direct-snapshot-rejected.

Cause 3 of 6: RegisterImage registers an AMI whose root snapshot was never completed.
AWS: recorded behavior only; the recording shows RegisterImage refusing a root-device snapshot the direct API left open with code IncorrectInstanceState and message `Snapshot '<snapshot-id> is not 'completed'` — note AWS omits the closing quote after the id. Fixed text: `Snapshot '` ... ` is not 'completed'`; the variable part is the SnapshotId from the request's BlockDeviceMappings. No image is registered. The identical RegisterImage succeeds after CompleteSnapshot.
Emulator: returns 200 with a new ImageId for the open snapshot.
Why: an AMI is registered against a snapshot that has no sealed contents, so every launch from it is undefined, and a client that keys off the refusal to wait for sealing never waits.
Fix: RegisterImage's block-device-mapping snapshot-state precondition in the EC2 RegisterImage handler.
Traces: ebs__ec2.register-image-from-an-unsealed-direct-api-snapshot-rejected.

Cause 4 of 6: StartSnapshot accepts a tag key in the reserved `aws:` prefix.
AWS: Smithy (com.amazonaws.ebs#StartSnapshot) models ValidationException (400), and the EBS Tag reference reserves the `aws:` prefix for AWS-managed tags. The recording shows StartSnapshot with a key `aws:<suffix>` refused with ValidationException and the message `Invalid tag key specified: aws:<suffix>`, creating no snapshot; the same key without the prefix is accepted and reaches the EC2 snapshot's tag set.
Emulator: accepts the request, returning a SnapshotId, and the reserved-key snapshot exists.
Why: a caller can plant keys in the reserved namespace that AWS forbids, so tag-based policy and cost allocation that trust the `aws:` prefix to be AWS-authored are poisoned, and the refusal a client expects never arrives.
Fix: the tag validation on StartSnapshot's Tags member in the EBS StartSnapshot handler's validation.
Traces: ebs__ec2.start-snapshot-reserved-aws-tag-prefix-rejected.

Cause 5 of 6: the over-fifty-tags refusal message is emulator-authored.
AWS: the refusal class is right — ValidationException (400) — but the recording shows AWS's message as exactly `Too many tags specified.` (fixed text, no variable parts) when StartSnapshot carries 51 tags.
Emulator: answers ValidationException with `You can specify up to 50 tags per snapshot`.
Why: a client matching the message cannot recognise the limit refusal, and the wording differs from the sentence AWS words for this error class.
Fix: the tag-count check's message in the EBS StartSnapshot handler's validation.
Traces: ebs__ec2.start-snapshot-tag-count-above-fifty-rejected.

Cause 6 of 6: a tagged StartSnapshot is not authorized against ec2:CreateTags.
AWS: Smithy models AccessDeniedException (403) on StartSnapshot. The recording shows that a role allowed ebs:StartSnapshot but NOT ec2:CreateTags is refused when the request carries Tags, with code AccessDeniedException and AWS's standard identity-based sentence: `User: <caller-arn> is not authorized to perform: ec2:CreateTags on resource: arn:<partition>:ec2:<region>::snapshot/* because no identity-based policy allows the ec2:CreateTags action` — fixed text as quoted, with the caller ARN (the assumed-role session), partition and region taken from the request's credentials and endpoint. No snapshot is created. The identical tagged request succeeds once ec2:CreateTags is granted.
Emulator: returns 201 with a pending snapshot carrying the tags, for the role that lacks ec2:CreateTags.
Why: tagging privilege is not separable from snapshot-creation privilege, so a least-privilege policy that deliberately withholds ec2:CreateTags is silently ineffective and a client never sees the refusal it is written to handle.
Fix: the IAM authorization step for the implicit ec2:CreateTags action on tagged StartSnapshot, in the EBS StartSnapshot handler.
Traces: ebs__ec2.start-snapshot-tags-without-ec2-create-tags-permission-rejected.

## Evidence
Cause 1 — four checks blocked on the same refusal:
  ebs__ec2.ec2-copy-of-completed-direct-snapshot-serves-written-block:
    botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the ListSnapshotBlocks operation: The snapshot 'snap-00000000000000090' does not exist.
  ebs__ec2.snapshot-of-never-written-volume-lists-no-blocks:
    botocore.errorfactory.ResourceNotFoundException: ... ListSnapshotBlocks ... The snapshot 'snap-00000000000000090' does not exist.
  ebs__ec2.list-changed-blocks-from-an-empty-ec2-volume-snapshot-rejected:
    botocore.errorfactory.ResourceNotFoundException: ... StartSnapshot ... The snapshot 'snap-00000000000000090' does not exist.
  ebs__ec2.resnapshot-of-volume-restored-from-direct-api-snapshot-serves-its-written-block:
    AssertionError: direct-API listing of snap-00000000000000090: still None after 5s
  ebs__ec2.start-snapshot-smaller-than-ec2-parent-rejected (the parent-size check is unreachable):
    expected ('ValidationException', 'Volume size <smaller> is smaller than parent snapshot volume')
    actual   ('ResourceNotFoundException', "The snapshot 'snap-00000000000000090' does not exist.")

Cause 2 — ebs__ec2.create-volume-from-uncompleted-direct-snapshot-rejected:
  expected refusal ('IncorrectState', "Snapshot is in invalid state - pending")
  actual   AssertionError: the call was expected to be refused but returned {'VolumeId': 'vol-...', 'State': 'creating', 'SnapshotId': 'snap-...', 'Size': 1, ... 'HTTPStatusCode': 200}

Cause 3 — ebs__ec2.register-image-from-an-unsealed-direct-api-snapshot-rejected:
  expected ('IncorrectInstanceState', "Snapshot '<sid> is not 'completed'")
  actual   AssertionError: expected a refusal, got a success: {'ImageId': 'ami-0000001003702d000', ... 'HTTPStatusCode': 200}

Cause 4 — ebs__ec2.start-snapshot-reserved-aws-tag-prefix-rejected:
  expected ('ValidationException', 'Invalid tag key specified: aws:<suffix>')
  actual   AssertionError: StartSnapshot with an aws: tag key was accepted: 'snap-4d08fdeec709bc59e'

Cause 5 — ebs__ec2.start-snapshot-tag-count-above-fifty-rejected:
  expected ('ValidationException', 'Too many tags specified.')
  actual   AssertionError: StartSnapshot with 51 tags answered ('ValidationException', 'You can specify up to 50 tags per snapshot')

Cause 6 — ebs__ec2.start-snapshot-tags-without-ec2-create-tags-permission-rejected:
  expected ('AccessDeniedException', 'User: arn:<partition>:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ec2:CreateTags on resource: arn:<partition>:ec2:<region>::snapshot/* because no identity-based policy allows the ec2:CreateTags action')
  actual   AssertionError: expected StartSnapshot to be refused, but it returned {'HTTPStatusCode': 201, 'SnapshotId': 'snap-c52babff2ede80a69', 'Status': 'pending', 'Tags': [{'Key': 'sim2real', 'Value': 'v-...'}]}

## Steps to Reproduce
Cause 1: create an EBS volume with ec2.create_volume, snapshot it with ec2.create_snapshot (or copy a completed snapshot with ec2.copy_snapshot), wait until ec2.describe_snapshots reports State 'completed', then call ebs.list_snapshot_blocks(SnapshotId=<that snapshot>) — 404 ResourceNotFoundException. Likewise ebs.start_snapshot(VolumeSize=<n>, ParentSnapshotId=<that snapshot>) — same refusal.

Cause 2: sid = ebs.start_snapshot(VolumeSize=1)['SnapshotId']; ebs.put_snapshot_block(...block 0...); then ec2.create_volume(SnapshotId=sid, AvailabilityZone=<az>, VolumeType='gp3') WITHOUT calling complete_snapshot.

Cause 3: sid = ebs.start_snapshot(VolumeSize=1)['SnapshotId']; put block 0; then ec2.register_image(Name=<n>, Architecture='x86_64', VirtualizationType='hvm', RootDeviceName='/dev/sda1', BlockDeviceMappings=[{'DeviceName':'/dev/sda1','Ebs':{'SnapshotId':sid}}]) WITHOUT completing the snapshot.

Cause 4: ebs.start_snapshot(VolumeSize=1, Timeout=60, Tags=[{'Key':'aws:purpose','Value':'x'}]).

Cause 5: ebs.start_snapshot(VolumeSize=1, Timeout=60, Tags=[51 distinct key/value pairs]) and read the message.

Cause 6: create an IAM role whose policy allows ebs:StartSnapshot but not ec2:CreateTags, assume it, and call ebs.start_snapshot(VolumeSize=1, Timeout=60, Tags=[{'Key':'sim2real','Value':'v'}]) with that session.
