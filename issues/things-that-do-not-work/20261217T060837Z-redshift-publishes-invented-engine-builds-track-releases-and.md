Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-catalog-describe-cluster-tracks
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-catalog-describe-cluster-tracks redshift-cluster-iam-roles-and-snapshots redshift-cluster-audit-logging-and-catalog-registration
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeClusterTracks|2xx->2xx|$.DescribeClusterTracksResponse.DescribeClusterTracksResult.MaintenanceTracks.MaintenanceTrack[*]
Issue-Key: redshift|CreateClusterSnapshot|2xx->2xx|$.CreateClusterSnapshotResponse.CreateClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|DescribeClusterSnapshots|2xx->2xx|$.DescribeClusterSnapshotsResponse.DescribeClusterSnapshotsResult.Snapshots.Snapshot.EngineFullVersion
Issue-Key: redshift|ModifyClusterSnapshot|2xx->2xx|$.ModifyClusterSnapshotResponse.ModifyClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|DeleteClusterSnapshot|2xx->2xx|$.DeleteClusterSnapshotResponse.DeleteClusterSnapshotResult.Snapshot.EngineFullVersion
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareArn
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareId
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.DataShareInternalType
Issue-Key: redshift|DescribeDataSharesForProducer|2xx->2xx|$.DescribeDataSharesForProducerResponse.DescribeDataSharesForProducerResult.DataShares.member.ProducerNamespaceArn
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 4170033812428dc023f4bb1838c9cb103c070f22

# redshift publishes invented engine builds, track releases and an incomplete DataShare projection on successful reads

> _Note: this issue was identified against the code base at commit `4170033812428dc023f4bb1838c9cb103c070f22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterSnapshots

## Description
Six net-new root causes where the emulator answers HTTP 200 — the status AWS answers — with a payload it SYNTHESIZED: release numbers from its own seed tables and a datashare projection missing members AWS publishes. The open issue 20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md describes the same family for Endpoint.Port, the event catalog and the reserved-node offering catalog, and it does NOT carry any of the fixture steps below, so it does not cover or gate them.

=== Cause 1 of 6: DescribeClusterTracks publishes the emulator's own track releases ===
AWS: Smithy (com.amazonaws.redshift): MaintenanceTrack{MaintenanceTrackName 'Possible values are current and trailing', DatabaseVersion 'The version number for the cluster release', UpdateTargets: list<UpdateTarget>}. The model fixes the shape but not the releases, so the release numbers are recorded behavior only: the recording publishes track 'current' at the most recently certified cluster release and track 'trailing' at the previously certified one, with each track's UpdateTarget naming the OTHER track and THAT track's release (the recording shows current=1.0.608249 / trailing=1.0.585772, i.e. current is the strictly newer release and the two tracks' UpdateTargets cross-reference each other's release). SupportedOperations per update target are restore-from-cluster-snapshot and modify-cluster.
Emulator: both entries diverge — MaintenanceTrack[0] and [1] carry releases from the crate's own seed table (PUBLISHED_TRACK_RELEASES in src/state.rs = [(current, '1.0.434008'), (trailing, '1.0.436211')]), which is not only invented but INVERTED: the trailing track's release is numerically NEWER than the current track's, so 'previously certified' is published as a later release than 'most recently certified'. The track names, UpdateTargets structure and SupportedOperations do match.
Why: a client that decides whether to move a cluster onto 'trailing' compares the two releases; with the emulator's table it concludes the trailing track is ahead of current. Release numbers are account-independent catalog data, stable across reads, not per-run values.
Fix: the seeded catalog PUBLISHED_TRACK_RELEASES in src/state.rs (the data read by published_maintenance_tracks / track_database_version), which must publish the real Amazon Redshift track releases with current strictly newer than trailing. The DescribeClusterTracks handler's read of it is correct.

=== Cause 2 of 6: CreateClusterSnapshot reports an invented Snapshot.EngineFullVersion ===
AWS: Smithy: Snapshot$EngineFullVersion — 'The cluster version of the cluster used to create the snapshot. For example, 1.0.15503'. It is the three-part build the SOURCE CLUSTER is running, catalog data for that cluster's ClusterVersion, identical on every read of that snapshot and for every account. The recording's source cluster (ClusterVersion 1.0) reports build 1.0.157587.
Emulator: the create envelope reports the build from the crate's own seed table (PUBLISHED_ENGINE_FULL_VERSION / PUBLISHED_ENGINE_FULL_VERSIONS in src/state.rs), a different invented build (1.0.670567 in this run's recording comparison).
Why: a client that records the engine build a backup was taken on, or that checks a restore target's build against a snapshot's, compares against a number AWS never publishes for that cluster version.
Fix: the seeded build table PUBLISHED_ENGINE_FULL_VERSION / PUBLISHED_ENGINE_FULL_VERSIONS in src/state.rs (resolved through engine_full_version_of / snapshot_engine_full_version) — the published build of the engine version this service offers. The snapshot projections reading it are correct.

=== Cause 3 of 6: DescribeClusterSnapshots reports the same invented EngineFullVersion ===
AWS: as cause 2, on the read path: Snapshots[].EngineFullVersion is the source cluster's published build and must equal what the create envelope reported.
Emulator: the same seeded build, so the read agrees with the create and both diverge from AWS.
Why: as cause 2; this is the read most clients actually consume.
Fix: as cause 2 (one seed table serves all four snapshot paths).

=== Cause 4 of 6: ModifyClusterSnapshot reports the same invented EngineFullVersion ===
AWS: as cause 2, on the modify envelope.
Emulator: the same seeded build.
Why / Fix: as cause 2.

=== Cause 5 of 6: DeleteClusterSnapshot reports the same invented EngineFullVersion ===
AWS: as cause 2, on the delete envelope, which echoes the snapshot as it stood.
Emulator: the same seeded build.
Why / Fix: as cause 2.

=== Cause 6 of 6: DescribeDataSharesForProducer omits DataShareId, ProducerNamespaceArn and DataShareInternalType and derives a different DataShareArn ===
AWS: Smithy: DescribeDataSharesForProducer -> DescribeDataSharesForProducerResult{DataShares: list<DataShare>, Marker}; the checked-in DataShare shape declares DataShareArn, ProducerArn, AllowPubliclyAccessibleConsumers, DataShareAssociations, ManagedBy and DataShareType only — so the three members below are recorded behavior only: for a datashare created by a Glue Data Catalog namespace registration, the recording publishes DataShareId (a numeric identifier the service assigns), ProducerNamespaceArn (the arn:aws:redshift:<region>:<account>:namespace:<namespace-uuid> of the producing namespace) and DataShareInternalType 'SageMakerLakehouse', alongside a DataShareArn the recording does not pin to a literal.
Emulator: all three members are absent (null) and the DataShareArn is derived as arn:aws:redshift:<region>:<account>:datashare:<namespace-uuid>/datacatalog, which the recording's assertion does not accept.
Why: a consumer flow reads DataShareId and ProducerNamespaceArn off this listing to authorize or associate the share; with the members missing, a client built against the emulator has nothing to pass on, and a client built against AWS dereferences null.
Fix: the DataShare projection for catalog-registered datashares in the Redshift crate's state (the registration path that builds the stored datashare, read by DescribeDataSharesForProducer): it must assign and publish a DataShareId, publish the producing namespace's ARN as ProducerNamespaceArn, and set DataShareInternalType for a Data-Catalog-registered share.

Traces: cause 1 redshift-catalog-describe-cluster-tracks#task#1; cause 2 redshift-cluster-iam-roles-and-snapshots#task#14; cause 3 redshift-cluster-iam-roles-and-snapshots#task#15 (cluster also covers task#18 of that fixture); cause 4 redshift-cluster-iam-roles-and-snapshots#task#17; cause 5 redshift-cluster-iam-roles-and-snapshots#task#20; cause 6 redshift-cluster-audit-logging-and-catalog-registration#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 622 steps, 572 passed, 50 mismatched, score 92.0%). Every cause answered HTTP 200 where AWS answers HTTP 200 — status matches, payload does not.

Cause 1 (redshift-catalog-describe-cluster-tracks#task#1, DescribeClusterTracks):
  $...MaintenanceTracks.MaintenanceTrack[0]: expected {'MaintenanceTrackName': 'current', 'DatabaseVersion': '1.0.608249', 'UpdateTargets': {'UpdateTarget': {'MaintenanceTrackName': 'trailing', 'DatabaseVersion': '1.0.585772', 'SupportedOperations': {'SupportedOperation': [{'OperationName': 'restore-from-cluster-snapshot'}, {'OperationName': 'modify-cluster'}]}}}}, got the same structure with DatabaseVersion '1.0.434008' and the trailing target at '1.0.436211'
  $...MaintenanceTrack[1]: expected trailing at '1.0.585772' with a current update target at '1.0.608249', got trailing at '1.0.436211' with a current target at '1.0.434008'
  Source read: PUBLISHED_TRACK_RELEASES in src/state.rs = [(DEFAULT_MAINTENANCE_TRACK, "1.0.434008"), (TRAILING_MAINTENANCE_TRACK, "1.0.436211")], seeded into the store and read by published_maintenance_tracks().

Causes 2-5 (fixture redshift-cluster-iam-roles-and-snapshots), all $...Snapshot.EngineFullVersion: value_mismatch (expected '1.0.157587', got '1.0.670567'):
  task#14 CreateClusterSnapshot; task#15 DescribeClusterSnapshots (cluster also contains task#18); task#17 ModifyClusterSnapshot; task#20 DeleteClusterSnapshot.
  Source read: PUBLISHED_ENGINE_FULL_VERSIONS in src/state.rs pairs the single offered ClusterVersion with the crate's own PUBLISHED_ENGINE_FULL_VERSION constant; its own doc comment calls the digits 'release-dependent catalog data ... the same for every account, stable across reads', i.e. not a per-run value.

Cause 6 (redshift-cluster-audit-logging-and-catalog-registration#task#12, DescribeDataSharesForProducer), expected 200 / actual 200:
  $...DataShares.member.DataShareId: missing (expected '107294', got None)
  $...DataShares.member.ProducerNamespaceArn: missing (expected 'arn:aws:redshift:us-west-2:000000000000:namespace:7582d634-5551-91b2-0580-47f332208b32', got None)
  $...DataShares.member.DataShareInternalType: missing (expected 'SageMakerLakehouse', got None)
  $...DataShares.member.DataShareArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:redshift:us-west-2:000000000000:datashare:7582d634-5551-91b2-0580-47f332208b32/datacatalog')
  The literal '107294' and the namespace UUID are this run's values filling the template: the requirement is that DataShareId is PRESENT and that ProducerNamespaceArn is the producing namespace's ARN, not these digits.

## Steps to Reproduce
1. DescribeClusterTracks() — compare MaintenanceTrack[0]/[1]: the published releases are the emulator's seeded pair and the 'trailing' release is numerically newer than 'current'.
2. CreateCluster, wait for 'available', then CreateClusterSnapshot(SnapshotIdentifier=<id>, ClusterIdentifier=<cluster>) and read Snapshot.EngineFullVersion — it is the crate's seeded build, not the build AWS publishes for the cluster's ClusterVersion.
3. DescribeClusterSnapshots(SnapshotIdentifier=<id>), ModifyClusterSnapshot(SnapshotIdentifier=<id>, ManualSnapshotRetentionPeriod=<n>) and DeleteClusterSnapshot(SnapshotIdentifier=<id>) — each envelope reports the same seeded build.
4. Register a cluster namespace with the Glue Data Catalog (as fixture redshift-cluster-audit-logging-and-catalog-registration does), then DescribeDataSharesForProducer() — the returned DataShare has no DataShareId, no ProducerNamespaceArn and no DataShareInternalType.
5. Re-replay redshift-catalog-describe-cluster-tracks#task#1, redshift-cluster-iam-roles-and-snapshots#task#14/#task#15/#task#17/#task#20 and redshift-cluster-audit-logging-and-catalog-registration#task#12 to confirm.
