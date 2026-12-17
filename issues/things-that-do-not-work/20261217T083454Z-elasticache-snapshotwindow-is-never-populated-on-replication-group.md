Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-modify-replication-group-digit-led-user-group-id-looked-up
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-modify-replication-group-digit-led-user-group-id-looked-up elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key elasticache-test-failover-letter-in-node-group-id-looked-up
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.SnapshotWindow
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.PrimaryEndpoint.Address
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.ReaderEndpoint.Address
Issue-Key: elasticache|CreateReplicationGroup|2xx->2xx|$.CreateReplicationGroupResponse.CreateReplicationGroupResult.ReplicationGroup.SnapshotWindow
Issue-Key: elasticache|DeleteReplicationGroup|2xx->2xx|$.DeleteReplicationGroupResponse.DeleteReplicationGroupResult.ReplicationGroup.SnapshotWindow
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# elasticache: SnapshotWindow is never populated on replication-group responses

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicationGroups

## Description
This bundle carries 4 causes that share ONE root fault: the emulator's ReplicationGroup serializer never emits the `SnapshotWindow` member, on any operation that returns a ReplicationGroup, whether or not the client supplied one and whether or not the engine is redis/valkey. The member is simply absent from the XML the emulator serves.

AWS (all four causes): for a redis/valkey replication group, every response that carries a ReplicationGroup carries `SnapshotWindow` — the daily UTC time range during which ElastiCache begins taking the daily snapshot of the node group, formatted `HH:MM-HH:MM`. Smithy: ReplicationGroup.SnapshotWindow is documented as "The daily time range (in UTC) during which ElastiCache begins taking a daily snapshot of your node group (shard). Example: 05:00-09:00. If you do not specify this parameter, ElastiCache automatically chooses an appropriate time range. [...] only valid if the Engine parameter is redis." So the value is either the window taken from the CreateReplicationGroup/ModifyReplicationGroup request's SnapshotWindow member, or a service-chosen window when the request omitted it — but it is always present on a redis/valkey group.

Cause 1 of 4: DescribeReplicationGroups omits SnapshotWindow after the window was set via ModifyReplicationGroup.
  AWS: $.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.SnapshotWindow is present and equals the window the preceding ModifyReplicationGroup request supplied.
  Emulator: the member is absent (None).
  Why: a client that reads back the snapshot window it just configured — or that renders the backup schedule — sees nothing, and an SDK that models the field as present-after-set gets a null.
  Fix: the ReplicationGroup serializer plus replication-group state (the window set by Create/ModifyReplicationGroup must be stored and emitted).
  Traces: elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#8 (cluster also covers elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#6/#task#7).

Cause 2 of 4: DescribeReplicationGroups omits SnapshotWindow on a group created without an explicit window.
  AWS: SnapshotWindow is present, holding the service-chosen window.
  Emulator: absent (None). The same step also shows the endpoint-host defect filed separately in the replication-group endpoint issue; the SnapshotWindow omission here is this bundle's cause.
  Why: the default snapshot window is unobservable, so a client cannot tell whether snapshots are scheduled at all.
  Fix: replication-group state must assign a default SnapshotWindow at create time; the ReplicationGroup serializer must emit it.
  Traces: elasticache-test-failover-letter-in-node-group-id-looked-up#task#8.

Cause 3 of 4: CreateReplicationGroup's own response omits SnapshotWindow.
  AWS: $.CreateReplicationGroupResponse.CreateReplicationGroupResult.ReplicationGroup.SnapshotWindow is present on the create response.
  Emulator: absent (None).
  Why: a client that configures backups at create time and reads the result back cannot confirm the window was accepted.
  Fix: same serializer/state path, reached from CreateReplicationGroup.
  Traces: elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#4 (cluster also covers #task#5).

Cause 4 of 4: DeleteReplicationGroup's response omits SnapshotWindow.
  AWS: $.DeleteReplicationGroupResponse.DeleteReplicationGroupResult.ReplicationGroup.SnapshotWindow is present on the deleting group's snapshot of state.
  Emulator: absent (None).
  Why: the delete response is not a faithful final view of the group.
  Fix: same serializer, reached from DeleteReplicationGroup.
  Traces: elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#8 (cluster also covers #task#9).

## Evidence
Four mismatch clusters from simparity-wire-aws-v1, all status 200->200:

Cause 1 — elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#8 (DescribeReplicationGroups): $.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.SnapshotWindow: missing (expected '12:00-13:00', got None). affected_count 3.
Cause 2 — elasticache-test-failover-letter-in-node-group-id-looked-up#task#8 (DescribeReplicationGroups): ...ReplicationGroup.SnapshotWindow: missing (expected '<shaped-not-asserted>', got None).
Cause 3 — elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#4 (CreateReplicationGroup): $.CreateReplicationGroupResponse.CreateReplicationGroupResult.ReplicationGroup.SnapshotWindow: missing (expected '<shaped-not-asserted>', got None). affected_count 2.
Cause 4 — elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#8 (DeleteReplicationGroup): $.DeleteReplicationGroupResponse.DeleteReplicationGroupResult.ReplicationGroup.SnapshotWindow: missing (expected '<shaped-not-asserted>', got None). affected_count 2.

'12:00-13:00' is the window this particular recording's ModifyReplicationGroup supplied; the requirement is that the member is present and carries the configured-or-service-chosen window in HH:MM-HH:MM form, not that literal value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture elasticache-modify-replication-group-digit-led-user-group-id-looked-up, step task#8 — after a ModifyReplicationGroup that sets SnapshotWindow, call DescribeReplicationGroups and look for ReplicationGroup.SnapshotWindow in the XML.
3. Cause 2: elasticache-test-failover-letter-in-node-group-id-looked-up#task#8 — DescribeReplicationGroups on a group created without an explicit SnapshotWindow.
4. Cause 3: elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#4 — inspect the CreateReplicationGroup response itself.
5. Cause 4: elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#8 — inspect the DeleteReplicationGroup response.
6. In each, the SnapshotWindow element is absent from the ReplicationGroup.
