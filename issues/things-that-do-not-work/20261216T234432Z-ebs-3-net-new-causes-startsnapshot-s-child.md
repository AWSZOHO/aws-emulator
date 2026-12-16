Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs.start-snapshot-child-smaller-than-parent-rejected ebs.larger-child-snapshot-serves-block-past-parent-extent ebs.list-changed-blocks-newer-snapshot-first-reverses-the-comparison
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs.start-snapshot-child-smaller-than-parent-rejected|run#19|AssertionError|assert got == (
Issue-Key: ebs.larger-child-snapshot-serves-block-past-parent-extent|run#26|AssertionError|assert diff_size == 1, f"the diff reports a volume of {diff_size!r} GiB, not the parent's 1"
Issue-Key: ebs.list-changed-blocks-newer-snapshot-first-reverses-the-comparison|run#21|AssertionError|assert _token_roles(reverse) == want_reverse, (
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ebs: 3 net-new causes — StartSnapshot's child-smaller-than-parent message is emulator-authored, and ListChangedBlocks reports the wrong VolumeSize and drops blocks held only by FirstSnapshotId

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChangedBlocks

## Description
Three independent defects in the EBS direct-API data plane, all grounded in failing behavioral checks under the suite's `### ebs` heading.

Cause 1 of 3: StartSnapshot refuses a child smaller than its parent with the wrong message.
AWS: Smithy (com.amazonaws.ebs#StartSnapshot) models ValidationException (httpError 400) with a Reason drawn from ValidationExceptionReason, which includes INVALID_VOLUME_SIZE; StartSnapshot.VolumeSize is @required with @range min 1 and ParentSnapshotId is the lineage parent. The recording shows AWS refusing a child whose VolumeSize is below its parent's with code ValidationException, Reason INVALID_VOLUME_SIZE and the message `Volume size <N> is smaller than parent snapshot volume`. Fixed text: `Volume size ` ... ` is smaller than parent snapshot volume`; the only variable part is <N>, the VolumeSize taken from the request (1 in the replay, because the parent was 2 GiB). The refusal class itself is correct — only the sentence diverges.
Emulator: answers ValidationException with Reason INVALID_VOLUME_SIZE but the message `Invalid volume size: 1` — the emulator's own generic bad-size sentence, which says nothing about the parent.
Why: a client that matches on the refusal sentence (or shows it to an operator) cannot tell a size that violates the absolute @range min from a size that merely undercuts the parent snapshot, so retry logic that would re-request with the parent's size never fires.
Fix: StartSnapshot's parent-size validation in the EBS StartSnapshot handler — the parent-size branch must carry its own sentence rather than falling through to the generic volume-size message.
Traces: ebs.start-snapshot-child-smaller-than-parent-rejected.

Cause 2 of 3: ListChangedBlocks reports the SECOND snapshot's volume size instead of the first's.
AWS: Smithy (com.amazonaws.ebs#ListChangedBlocksResponse.VolumeSize, documented "The size of the volume in GB") carries one VolumeSize for the comparison. The recording shows that when a 2 GiB child is compared against its 1 GiB parent (FirstSnapshotId = parent, SecondSnapshotId = child), AWS reports VolumeSize 1 — the FirstSnapshotId's volume size, not the larger second one's.
Emulator: reports VolumeSize 2, the second snapshot's size.
Why: a client sizing a restore target or bounding its block-index walk from the diff's VolumeSize over-reads the parent extent, and a differential-backup client that treats VolumeSize as the base volume's geometry silently records the wrong base size.
Fix: the ListChangedBlocks handler's response assembly — VolumeSize must be resolved from FirstSnapshotId (falling back to the second only when no first snapshot is given).
Traces: ebs.larger-child-snapshot-serves-block-past-parent-extent.

Cause 3 of 3: ListChangedBlocks with the newer snapshot first drops every block the second snapshot does not hold.
AWS: Smithy (com.amazonaws.ebs#ChangedBlock) documents FirstBlockToken as "absent if the first snapshot does not have the changed block that is on the second snapshot" and SecondBlockToken as the token for SecondSnapshotId — i.e. the listing is the union of blocks that differ, and either token may be absent. The recording shows the forward comparison (base first) listing the rewritten block with both tokens and the newly added block with only a SecondBlockToken, and the reversed comparison (newer first) listing the SAME two blocks with the roles swapped: the rewritten block with both tokens and the added block with only a FirstBlockToken.
Emulator: the reversed comparison lists only [(9, First, Second)] — the block held by both — and omits the block index the FirstSnapshotId alone holds, so the diff is computed as "blocks present in SecondSnapshotId" rather than as a symmetric difference.
Why: a backup client that compares newer-against-older (a legitimate call order, and the only way to enumerate what a rollback would discard) sees an incomplete change list and skips data, and the FirstBlockToken that AWS hands out for such a block — the token that reads the newer snapshot's copy — is never issued.
Fix: the ListChangedBlocks handler's diff computation and token assignment in the EBS ListChangedBlocks state/handler — the walk must union both snapshots' allocated indexes and emit whichever token(s) exist for each index.
Traces: ebs.list-changed-blocks-newer-snapshot-first-reverses-the-comparison.

## Evidence
Cause 1 — ebs.start-snapshot-child-smaller-than-parent-rejected:
  expected (code, message, Reason) == ('ValidationException', 'Volume size 1 is smaller than parent snapshot volume', 'INVALID_VOLUME_SIZE')
  actual   AssertionError: starting a 1 GiB child of a 2 GiB parent answered ('ValidationException', 'Invalid volume size: 1', 'INVALID_VOLUME_SIZE')

Cause 2 — ebs.larger-child-snapshot-serves-block-past-parent-extent:
  assert diff_size == 1  (ListChangedBlocks FirstSnapshotId=<1 GiB parent> SecondSnapshotId=<2 GiB child>)
  actual   AssertionError: the diff reports a volume of 2 GiB, not the parent's 1

Cause 3 — ebs.list-changed-blocks-newer-snapshot-first-reverses-the-comparison:
  forward  ListChangedBlocks(First=base, Second=newer) -> [(9, True, True), (20, False, True)]  (passes)
  expected ListChangedBlocks(First=newer, Second=base) -> [(9, True, True), (20, True, False)]
  actual   AssertionError: newer-then-base listed [(9, True, True)], expected [(9, True, True), (20, True, False)]
  (tuples are (BlockIndex, 'FirstBlockToken' present, 'SecondBlockToken' present))

## Steps to Reproduce
Cause 1: ebs.start_snapshot(VolumeSize=2, Tags=[...]) -> parent; put one block; complete_snapshot; wait until EC2 reports 'completed'. Then ebs.start_snapshot(VolumeSize=1, ParentSnapshotId=<parent>) and read the ClientError's Code, Message and response['Reason'].

Cause 2: seal a 1 GiB parent snapshot with block 0 written, start a 2 GiB child on it, write a block past the parent's extent (index 2047+5), seal it, then call ebs.list_changed_blocks(FirstSnapshotId=<parent>, SecondSnapshotId=<child>) and read VolumeSize from the first page.

Cause 3: seal a base snapshot with two blocks written, start a child on it that rewrites one block (index 9) and adds one (index 20), seal it. Call ebs.list_changed_blocks(FirstSnapshotId=<base>, SecondSnapshotId=<child>) — both blocks are listed. Then call ebs.list_changed_blocks(FirstSnapshotId=<child>, SecondSnapshotId=<base>) — only index 9 comes back; index 20 and its FirstBlockToken are missing.
