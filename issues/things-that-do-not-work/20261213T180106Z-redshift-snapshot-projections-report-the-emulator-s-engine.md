Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-iam-roles-and-snapshots
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-iam-roles-and-snapshots
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.EngineFullVersion
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: c913701858a6afeaf78c9c8a106c2581b09d1978

# redshift snapshot projections report the emulator's engine build instead of the published EngineFullVersion (4 causes)

> _Note: this issue was identified against the code base at commit `c913701858a6afeaf78c9c8a106c2581b09d1978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateClusterSnapshot

## Description
Four net-new causes, all the same fault seen through the four operations that return a `Snapshot`: every snapshot envelope reports `Snapshot.EngineFullVersion` as the engine build the emulator hard-codes for engine version 1.0, which is not the build Amazon Redshift publishes for that version. All four answer HTTP 200.

=== Cause 1 of 4: CreateClusterSnapshot ===
AWS: Smithy (com.amazonaws.redshift): CreateClusterSnapshot -> CreateClusterSnapshotResult{Snapshot}; Snapshot$EngineFullVersion is documented as "The cluster version of the cluster used to create the snapshot. For example, 1.0.15503." The model fixes the member's meaning but not the build string, so for the VALUE this is recorded behavior only: the recording shows Amazon Redshift publishing engine build 1.0.670567 for a cluster running ClusterVersion 1.0 (the only version the service offers, per CreateClusterMessage$ClusterVersion — "Only version 1.0 is currently available"). The build is catalog data: the same for every account, stable across reads, and the same value every member that carries an engine build resolves against.
Emulator: $.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.EngineFullVersion is '1.0.49795' where the recording has '1.0.670567'. The value comes from the single constant crate::state::PUBLISHED_ENGINE_BUILD = "1.0.49795" (services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state.rs:529), which PUBLISHED_ENGINE_BUILDS pairs with engine version 1.0 and which snapshot_engine_full_version reads through engine_build_of.
Why: EngineFullVersion is how a client decides whether a snapshot can be restored into, or is compatible with, a given engine build, and it is the value compliance and inventory tooling records for a backup. A client that pins or compares the published build sees a build Amazon Redshift has never published, so the comparison fails against AWS. Because the same constant also backs ClusterVersion$Description ("PADB <build>") and the DescribeClusterDbRevisions patch revision, the wrong build is reported consistently everywhere rather than only on snapshots.
Fix: the seeded engine-build catalog in the Redshift crate's state — crate::state::PUBLISHED_ENGINE_BUILD / PUBLISHED_ENGINE_BUILDS in src/state.rs (the data, not snapshot_engine_full_version / engine_build_of, which are correct reads of it). It must carry the build Amazon Redshift publishes for engine version 1.0 so that every member resolving against it (Snapshot$EngineFullVersion, ClusterVersion$Description, engine_patch_revision) reports the published value.
Traces: redshift-cluster-iam-roles-and-snapshots#task#14.

=== Cause 2 of 4: DescribeClusterSnapshots ===
AWS: Smithy: DescribeClusterSnapshots -> SnapshotMessage{Marker, Snapshots: list<Snapshot>}; the Snapshot projection, including EngineFullVersion, is the same one the create path publishes, so a read must report the same build as the create envelope.
Emulator: $.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.EngineFullVersion is '1.0.49795' where the recording has '1.0.670567'.
Why: the read is where tooling enumerates snapshots and filters them by engine build; every row carries the wrong build.
Fix: same seeded engine-build catalog as cause 1.
Traces: redshift-cluster-iam-roles-and-snapshots#task#15 (cluster also covers task#18).

=== Cause 3 of 4: ModifyClusterSnapshot ===
AWS: Smithy: ModifyClusterSnapshot -> ModifyClusterSnapshotResult{Snapshot}; changing a snapshot's retention does not change its engine build, so the envelope must report the published build of the cluster the snapshot was taken from.
Emulator: $.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.EngineFullVersion is '1.0.49795' where the recording has '1.0.670567'.
Why: a client that re-reads the snapshot after a retention change stores the wrong build.
Fix: same seeded engine-build catalog as cause 1.
Traces: redshift-cluster-iam-roles-and-snapshots#task#17.

=== Cause 4 of 4: DeleteClusterSnapshot ===
AWS: Smithy: DeleteClusterSnapshot -> DeleteClusterSnapshotResult{Snapshot}; the envelope describes the snapshot as it was when deleted, including its published EngineFullVersion.
Emulator: $.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.EngineFullVersion is '1.0.49795' where the recording has '1.0.670567'.
Why: the deletion envelope is often archived as the snapshot's final record, so the wrong build is what is kept.
Fix: same seeded engine-build catalog as cause 1.
Traces: redshift-cluster-iam-roles-and-snapshots#task#20.

All four causes resolve the same constant; correcting the catalog closes all of them, but each needs its own fixture step re-replayed to confirm. Related, NOT covering: 20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md reports other emulator-synthesized read values (port, event catalog, reserved-node offerings) and carries none of these snapshot steps' replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 62 fixtures, 517 steps, 472 passed, 44 mismatched, score 91.3%). All four steps answered HTTP 200 where AWS answers HTTP 200.

Cause 1 — fixture redshift-cluster-iam-roles-and-snapshots, step task#14 (CreateClusterSnapshot), expected 200 / actual 200:
  $.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.EngineFullVersion: value_mismatch (expected '1.0.670567', got '1.0.49795')

Cause 2 — same fixture, step task#15 (DescribeClusterSnapshots), expected 200 / actual 200:
  $.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.EngineFullVersion: value_mismatch (expected '1.0.670567', got '1.0.49795')
  Cluster members: redshift-cluster-iam-roles-and-snapshots#task#15, redshift-cluster-iam-roles-and-snapshots#task#18 (affected_count 2).

Cause 3 — same fixture, step task#17 (ModifyClusterSnapshot), expected 200 / actual 200:
  $.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.EngineFullVersion: value_mismatch (expected '1.0.670567', got '1.0.49795')

Cause 4 — same fixture, step task#20 (DeleteClusterSnapshot), expected 200 / actual 200:
  $.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.EngineFullVersion: value_mismatch (expected '1.0.670567', got '1.0.49795')

The recorded 1.0.670567 is Amazon Redshift's published catalog build for engine version 1.0 — stable across reads and accounts, not a per-run artifact of the recording. The served 1.0.49795 is the literal in services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state.rs:529 (`pub const PUBLISHED_ENGINE_BUILD: &str = "1.0.49795";`), whose own doc comment states it is "the build it publishes for engine version 1.0" and that it is catalog data, "never a per-run value" — so the divergence is in the seeded datum, not in a derivation.

## Steps to Reproduce
1. CreateCluster with ClusterVersion unset (engine version 1.0) and poll DescribeClusters until ClusterStatus == 'available'.
2. Cause 1: call CreateClusterSnapshot(SnapshotIdentifier=<snap>, ClusterIdentifier=<id>) and read Snapshot.EngineFullVersion — it is '1.0.49795' instead of the build Amazon Redshift publishes for engine version 1.0 ('1.0.670567' in the recording). Re-replay redshift-cluster-iam-roles-and-snapshots#task#14.
3. Cause 2: call DescribeClusterSnapshots(ClusterIdentifier=<id>) and read Snapshots[0].EngineFullVersion. Re-replay redshift-cluster-iam-roles-and-snapshots#task#15 (and task#18).
4. Cause 3: call ModifyClusterSnapshot(SnapshotIdentifier=<snap>, ManualSnapshotRetentionPeriod=10) and read Snapshot.EngineFullVersion. Re-replay redshift-cluster-iam-roles-and-snapshots#task#17.
5. Cause 4: call DeleteClusterSnapshot(SnapshotIdentifier=<snap>) and read Snapshot.EngineFullVersion. Re-replay redshift-cluster-iam-roles-and-snapshots#task#20.
6. Cross-check the same constant's other consumers: DescribeClusterVersions reports ClusterVersion.Description 'PADB 1.0.49795' and DescribeClusterDbRevisions reports the matching patch revision, confirming one seeded build drives all of them.
