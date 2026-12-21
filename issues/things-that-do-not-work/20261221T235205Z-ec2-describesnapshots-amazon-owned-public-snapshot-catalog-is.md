Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-snapshots
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-snapshots
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet.item[*]
Issue-Key: ec2|DescribeSnapshots|2xx->2xx|$.DescribeSnapshotsResponse.snapshotSet
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2 DescribeSnapshots amazon-owned public snapshot catalog is unserved and re-shaped

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSnapshots

## Description
Two net-new causes with one shared fault: DescribeSnapshots over the amazon-owned (public) snapshot catalog does not serve the catalog AWS serves. Both clusters are reported with an empty owned_by.

Cause 1 of 2 — a public-snapshot query returns none of the catalogued snapshots.
AWS: recorded behavior only (a read-only catalog of amazon-owned snapshots; the Smithy model fixes the shape). Each row carries snapshotId, volumeId 'vol-ffffffff' (AWS's placeholder for a snapshot with no source volume), status 'completed', progress '100%', ownerId, ownerAlias 'amazon', volumeSize, description (e.g. the Bottlerocket image names), encrypted 'false', storageTier 'standard', transferType 'standard', startTime/completionTime and fullSnapshotSizeInBytes.
Emulator: the response carries no rows at all at those positions — every item the recording asserts is reported missing (54 positions in this cluster), i.e. the amazon-owned catalog is simply not published.
Why: any client that discovers a public snapshot (to launch from it, copy it or size a volume from it) finds nothing, and a flow that selects a snapshot by description cannot proceed at all.
Fix: the ec2 snapshot read path's handling of amazon-owned snapshots — the public catalog the DescribeSnapshots handler should read when the query is not scoped to the caller's own snapshots.
Traces: ec2-catalog-describe-snapshots#task#1.

Cause 2 of 2 — the snapshotSet member's wire shape diverges on the same catalog.
AWS: snapshotSet is {'item': [ ...rows... ]} — a repeated item list of the catalogued snapshots.
Emulator: snapshotSet is reported as a type_mismatch against that structure, so the member is not the item-list AWS serializes.
Why: a client parsing snapshotSet.item as the repeated row element cannot read the page even when rows exist.
Fix: the same handler plus its ec2-query serializer for snapshotSet (the repeated 'item' wrapper must be emitted even when the row source changes).
Traces: ec2-catalog-describe-snapshots#task#2.

Related but NOT covering: 20261218T024729Z-ec2-describesnapshots-omits-volumeid-for-a-snapshot-that.md covers the 'vol-ffffffff' placeholder on a different path; it does not carry these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1, both steps HTTP 200/200 with body divergences:

1) ec2-catalog-describe-snapshots#task#1 — $.DescribeSnapshotsResponse.snapshotSet.item[0..53]: missing. Example expected row: {'snapshotId': 'snap-001a9a1d8e527da00', 'volumeId': 'vol-ffffffff', 'status': 'completed', 'startTime': '2026-09-05T05:10:11.903Z', 'progress': '100%', 'ownerId': '651937483462', 'volumeSize': '1', 'description': 'bottlerocket-aws-k8s-1.34-nvidia-aarch64-1.65.0-0be31b34-data.img', 'ownerAlias': 'amazon', 'encrypted': 'false', 'storageTier': 'standard', 'transferType': 'standard', 'completionTime': '2026-09-05T05:10:18.367Z', 'fullSnapshotSizeInBytes': '1048576'} — got None.

2) ec2-catalog-describe-snapshots#task#2 — $.DescribeSnapshotsResponse.snapshotSet: type_mismatch against the expected {'item': [ ... ]} list of amazon-owned snapshot rows.

(The snapshot ids, owner id and timestamps above are the catalog's recorded values; the requirement is that the amazon-owned catalog be served with these members, not that any one run reproduce a particular id.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Fixture ec2-catalog-describe-snapshots, step task#1: DescribeSnapshots scoped to amazon-owned snapshots; observe an empty snapshotSet where the recording lists 54 rows.
3. Same fixture, step task#2: observe snapshotSet's shape diverge from the expected {'item': [...]} list.
