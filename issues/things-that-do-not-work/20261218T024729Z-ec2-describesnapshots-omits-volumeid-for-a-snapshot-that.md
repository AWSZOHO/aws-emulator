Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-complete-snapshot-id-and-checksum-length-edges
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-complete-snapshot-id-and-checksum-length-edges ebs-complete-snapshot-id-and-checksum-pattern-edges
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet.item.volumeId
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: ab82895368450699864b313243502a1339d43f2d

# EC2 DescribeSnapshots omits volumeId for a snapshot that has no source volume, instead of the placeholder volume id AWS always reports

> _Note: this issue was identified against the code base at commit `ab82895368450699864b313243502a1339d43f2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSnapshots

## Description
Cause 1 of 1 — DescribeSnapshots leaves `volumeId` unset on a snapshot created through the EBS direct API (StartSnapshot/PutSnapshotBlock/CompleteSnapshot), which has no source volume.

AWS: `Snapshot$VolumeId` is documented as "The ID of the volume that was used to create the snapshot. Snapshots created by a copy snapshot operation have an arbitrary volume ID that you should not use for any purpose." (Smithy: `smithy_query(query="doc", shape="Snapshot", member="VolumeId", model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")`). The member is therefore ALWAYS serialized on a snapshot row, including for snapshots with no real source volume: rather than omitting it, EC2 fills it with a placeholder volume id. The recorded response for a direct-API snapshot read back through ec2 DescribeSnapshots is HTTP 200 with `DescribeSnapshotsResponse/snapshotSet/item/volumeId` present and set to the all-f placeholder `vol-ffffffff` — recorded behavior only as to which placeholder value is used; the model documents only that the id is arbitrary and must not be relied on.

Emulator: the same read answers HTTP 200 but the `volumeId` element is absent from the snapshot item entirely (replay: `$.DescribeSnapshotsResponse.snapshotSet.item.volumeId: missing (expected 'vol-ffffffff', got None)`). Every other asserted member of the row matches; only this member is dropped. The emulator appears to project `volumeId` from a source-volume link and emit nothing when there is none, rather than emitting the placeholder the member is always populated with.

Why: `volumeId` is a non-optional-in-practice field of the snapshot row, and SDK and tooling that reads it gets `None`/missing. Clients that key, group or display snapshots by their volume id — and any deserializer whose model treats the element as reliably present — break or silently skip the snapshot; a caller cannot distinguish "snapshot with no source volume" from "EC2 did not answer the field". The xml shape of a snapshot row also differs from AWS's, so byte-level or schema-level comparisons of the response fail.

Fix: the ec2 DescribeSnapshots projection/serializer for the `snapshotSet` item in the ec2 service crate — the component that renders a stored snapshot into a `Snapshot` row must always emit `volumeId`, filling it with the placeholder volume id for a snapshot that has no source volume (a direct-API or otherwise volume-less snapshot) rather than omitting the member. The same rule applies wherever a snapshot row is rendered (DescribeSnapshots and the other snapshot-returning reads), so it belongs on the shared snapshot projection, not one handler.

Traces: ebs-complete-snapshot-id-and-checksum-length-edges#task#7 (representative), ebs-complete-snapshot-id-and-checksum-pattern-edges#task#7 — same cluster, both read the direct-API snapshot back through ec2 DescribeSnapshots.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 95 steps, 90 passed, 5 mismatched).

Fixture ebs-complete-snapshot-id-and-checksum-length-edges, step task#7, operation DescribeSnapshots, service ec2, verdict mismatch:
  expected_status 200, actual_status 200
  detail: "$.DescribeSnapshotsResponse.snapshotSet.item.volumeId: missing (expected 'vol-ffffffff', got None)"
  affected (same cluster): ebs-complete-snapshot-id-and-checksum-length-edges#task#7, ebs-complete-snapshot-id-and-checksum-pattern-edges#task#7
  divergence_key: service=ec2|DescribeSnapshots|status=200->200|keys=$.DescribeSnapshotsResponse.snapshotSet.item.volumeId

Expected (AWS): the snapshotSet item carries a volumeId element — the placeholder volume id used for a snapshot with no source volume ('vol-ffffffff' in this recording).
Actual (emulator): the snapshotSet item carries no volumeId element at all.

Model: Snapshot$VolumeId — "The ID of the volume that was used to create the snapshot. Snapshots created by a copy snapshot operation have an arbitrary volume ID that you should not use for any purpose."

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the wire corpus simparity-wire-aws-v1 against it.
3. Replay fixture ebs-complete-snapshot-id-and-checksum-length-edges and drive it to step task#7: after a snapshot has been created through the EBS direct API (StartSnapshot -> PutSnapshotBlock -> CompleteSnapshot, i.e. a snapshot with no source volume), read it back with ec2 DescribeSnapshots.
4. Inspect DescribeSnapshotsResponse/snapshotSet/item: the volumeId element is absent, where AWS always serializes it with the placeholder volume id for a volume-less snapshot. The twin fixture ebs-complete-snapshot-id-and-checksum-pattern-edges#task#7 reproduces it identically.

Note: step task#6 of the same fixtures (CompleteSnapshot answering 400 instead of 202) is filed separately as an ebs issue; reaching task#7 in a live replay may require that cause to be fixed first.
