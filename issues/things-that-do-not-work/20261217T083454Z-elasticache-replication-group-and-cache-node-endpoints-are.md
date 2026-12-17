Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-replication-group-explicit-port-read-back-tags-and-not-found
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-replication-group-explicit-port-read-back-tags-and-not-found
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheClusters|2xx->2xx|$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address
Issue-Related: 20261217T083454Z-elasticache-snapshotwindow-is-never-populated-on-replication-group.md
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# elasticache: replication-group and cache-node endpoints are published on an unserved host

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicationGroups

## Description
This bundle carries 2 causes that share ONE root fault: the ElastiCache endpoint builder synthesises hostnames in an invented scheme — `master.<group>.<region>.cache.localhost`, `replica.<group>.<region>.cache.localhost`, `<node>-<shard>.<group>.<region>.cache.localhost` — rooted at a `.cache.localhost` suffix the emulator does not serve and that is not the AWS ElastiCache DNS shape. The replay classifies every one of these as `host_not_own`: the emulator announces an address other than the one it is reached on.

AWS (both causes): ElastiCache publishes node-group endpoints under the regional ElastiCache DNS zone `<...>.cache.amazonaws.com`. For a non-cluster-mode redis/valkey replication group the shape is: primary `<replication-group-id>.<4-6-char-cluster-token>.ng.<shard>.<region-short>.cache.amazonaws.com`, reader `<replication-group-id>-ro.<cluster-token>.ng.<shard>.<region-short>.cache.amazonaws.com`, and per-member read endpoint `<cache-cluster-id>.<cluster-token>.<shard>.<region-short>.cache.amazonaws.com`. Smithy: ReplicationGroup.NodeGroups[].PrimaryEndpoint / ReaderEndpoint / NodeGroupMembers[].ReadEndpoint and CacheCluster.CacheNodes[].Endpoint all target the Endpoint shape (Address + Port); the model fixes only the structure, so the DNS shape here is recorded behavior. The requirement an emulator must meet is that the announced Address is a host the emulator actually serves — the generated group token, account and host suffix themselves vary per environment and are not the requirement.

Cause 1 of 2: DescribeReplicationGroups publishes all three node-group endpoint addresses on the unserved `.cache.localhost` zone.
  AWS: PrimaryEndpoint.Address / ReaderEndpoint.Address / NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address are the `*.cache.amazonaws.com` names above, each resolvable and connectable, and the reader name is the primary name with the `-ro` infix.
  Emulator: serves `master.<group>.<region>.cache.localhost`, `replica.<group>.<region>.cache.localhost` and `<group>-001-0001.<group>.<region>.cache.localhost` — a different label scheme AND a suffix outside the host the emulator answers on.
  Why: a cache client takes these addresses straight from DescribeReplicationGroups and connects to them; because the emulator does not serve that host, the connect fails and nothing about the published port or encryption settings can be exercised. The `master.`/`replica.` prefix scheme also breaks any client that derives the reader name from the primary by appending `-ro`.
  Fix: the replication-group endpoint builder / ReplicationGroup serializer — endpoints must be minted on the host the emulator actually serves, in the AWS label scheme.
  Traces: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#5 (the same defect recurs at elasticache-test-failover-letter-in-node-group-id-looked-up#task#8, whose cluster is filed under the SnapshotWindow issue).

Cause 2 of 2: DescribeCacheClusters publishes the per-node Endpoint.Address on the same unserved zone.
  AWS: CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address is the per-node `<cache-cluster-id>.<cluster-token>.<shard>.<region-short>.cache.amazonaws.com` name, matching the ReadEndpoint the replication-group view publishes for the same node.
  Emulator: `<group>-001-0001.<group>.<region>.cache.localhost` — same invented scheme, same unserved suffix.
  Why: a client that enumerates nodes via DescribeCacheClusters cannot reach any of them, and the node address does not agree with the replication-group view of the same node.
  Fix: the cache-cluster node-endpoint builder / CacheCluster serializer (same endpoint component as cause 1).
  Traces: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#6.

Related but not covering: open issue 20261214T184003Z-elasticache-memcached-configurationendpoint-is-published-on-an-unserved.md owns the same class of defect for the memcached ConfigurationEndpoint only; the replication-group node-group endpoints and the cache-node endpoints above are not carried by it (the replay reports these clusters with an empty owned_by).

## Evidence
Two mismatch clusters from simparity-wire-aws-v1, both status 200->200, verdict 'host_not_own':

Cause 1 — elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#5 (DescribeReplicationGroups):
  ...NodeGroups.NodeGroup.PrimaryEndpoint.Address: host_not_own (expected 'sim2real-probe-ec-rg-9f6c02ea.ga7wjm.ng.0001.usw2.cache.amazonaws.com', got 'master.sim2real-probe-ec-rg-9f6c02ea.us-west-2.cache.localhost')
  ...NodeGroups.NodeGroup.ReaderEndpoint.Address: host_not_own (expected 'sim2real-probe-ec-rg-9f6c02ea-ro.ga7wjm.ng.0001.usw2.cache.amazonaws.com', got 'replica.sim2real-probe-ec-rg-9f6c02ea.us-west-2.cache.localhost')
  ...NodeGroups.NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address: host_not_own (expected 'sim2real-probe-ec-rg-9f6c02ea-001.ga7wjm.0001.usw2.cache.amazonaws.com', got 'sim2real-probe-ec-rg-9f6c02ea-001-0001.sim2real-probe-ec-rg-9f6c02ea.us-west-2.cache.localhost')

Cause 2 — elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#6 (DescribeCacheClusters):
  ...CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address: host_not_own (expected 'sim2real-probe-ec-rg-9f6c02ea-001.ga7wjm.0001.usw2.cache.amazonaws.com', got 'sim2real-probe-ec-rg-9f6c02ea-001-0001.sim2real-probe-ec-rg-9f6c02ea.us-west-2.cache.localhost')

The group id 'sim2real-probe-ec-rg-9f6c02ea' and cluster token 'ga7wjm' are this run's generated values and are not requirements; the requirement is the label scheme and that the announced host is one the emulator serves.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#5 — create a non-cluster-mode replication group with an explicit Port, then call DescribeReplicationGroups and read NodeGroups.NodeGroup.PrimaryEndpoint.Address, ReaderEndpoint.Address and NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address. All three are '*.cache.localhost' names the emulator does not serve.
3. Cause 2: same fixture, step task#6 — call DescribeCacheClusters with ShowCacheNodeInfo and read CacheNodes.CacheNode.Endpoint.Address; same unserved host.
4. Attempt to connect to any published Address: it does not resolve to the listener the emulator answers on.
